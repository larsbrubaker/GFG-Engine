//! The navigation mesh built in square tiles that meet edge to edge, so a change to the
//! obstacles rebuilds only the tiles it reaches and the result is the mesh a full build gives,
//! polygon for polygon (`nav_mesh` holds the mesh; this file decides what each tile is cut from).
//!
//! A tile's polygons are a pure function of what goes into it: the level's boundary, the walker's
//! reach, the tile's square and the obstacles it is cut from. A rebuild works out every tile's
//! inputs again (cheap: boxes only) and cuts again exactly the tiles whose inputs differ from the
//! ones they were cut from, so a rebuild after any change equals a full build by construction,
//! whatever the change was: a prop placed, moved, turned or removed, or the ground's water and
//! steps edited. Told where the change lies (`TiledNavMesh::rebuild_area`: the boxes of the
//! obstacles added or removed, a doorway's areas when its door opens or shuts), only the tiles
//! those boxes reach gather and compare their inputs; the rest are kept by index (a debug build
//! checks their inputs did not change, so a caller who leaves out a box is caught). Each tile keeps
//! the cut before its last with what it was cut from, so a change undone (a door shut again)
//! takes that back instead of cutting: one cut a tile, so the cache is bounded and its contents
//! follow from the order of the rebuilds alone.
//!
//! The tiled region is the untiled one (`nav_region::walkable_region_of_solids` over every
//! obstacle at once) to within a unit, not exactly: a tile's outline is clipper2-rust's union of
//! only the obstacles that reach it, which rounds the crossings among them on its own, and the
//! cut at a tile line bends an edge by under a unit. Either can move a corner by a unit, near a
//! tile line or away from one.
//!
//! What goes into a tile is every obstacle whose box, grown as far as its grown outline can reach,
//! meets the tile's square. Each tile's walkable region is that of its obstacles (`nav_region`),
//! its edges cut at the tile's four lines at points rounded from the edge taken lowest end first
//! (so both sides round the same edge's crossing the same way), then clipped to the square,
//! triangulated and merged into convex polygons there.
//!
//! The tiles are then joined into one mesh (`join`). Where one side of a tile line has a corner the other
//! has not (a collinear point clipper2-rust dropped on one side, an obstacle's corner touching the
//! line, or a crossing a unit apart because an obstacle the other side leaves out split the edge
//! where clipper2-rust rounds), the other side's edge along the line is split at it, so polygons on
//! the two sides share whole edges and the search crosses tile lines as it crosses any shared
//! edge. A crossing a unit apart leaves a sliver of the line a unit long that neither side shares,
//! so a route on the tiles is the untiled mesh's to within about a millimetre.
//!
//! A rebuild joins again only the tiles whose polygons changed and the four beside each, keeping
//! every tile's joined polygons, and patches the mesh where they lie (`NavMesh::patched`), which
//! gives the mesh numbering every joined polygon afresh gives, id for id and link for link, so a
//! running game's mesh and a loaded one's never differ.
//!
//! Tile lines lie at whole multiples of the tile size from the origin, so a tile's square does not
//! move when the level is edited elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use clipper2_rust::{intersect_64, FillRule, Path64, Paths64, Point64};

use crate::nav_mesh::NavMesh;
use crate::nav_region::{walkable_region_of_solids, Solid};
use crate::nav_repair::repair_crossings;
use crate::nav_triangulate::TriangulateError;
use crate::point::{Point, Polygon, Rect};

mod join;

/// What a tile was cut from and the polygons the cut gave.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cut {
    inputs: Vec<Solid>,
    polygons: Vec<Polygon>,
}

/// One tile: its square, what it was last cut from, its polygons joined to its neighbours'
/// (`join`), and the cut before that, kept so a change undone (a door shut again) costs no cut.
#[derive(Clone, Debug)]
struct Tile {
    square: Rect,
    cut: Cut,
    joined: Vec<Polygon>,
    earlier: Option<Box<Cut>>,
}

/// Two tiles are the same when they hold the same square, cut and joined polygons: the earlier
/// cut kept is a saving, not part of the mesh.
impl PartialEq for Tile {
    fn eq(&self, other: &Tile) -> bool {
        self.square == other.square && self.cut == other.cut && self.joined == other.joined
    }
}

impl Eq for Tile {}

/// What a rebuild did: the squares of the tiles whose polygons changed, in order, and how many of
/// those were cut afresh (the rest were their earlier cut, taken back).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rebuilt {
    pub squares: Vec<Rect>,
    pub cut: usize,
}

impl Rebuilt {
    /// How many tiles' polygons changed.
    pub fn changed(&self) -> usize {
        self.squares.len()
    }
}

/// A navigation mesh kept as tiles, rebuilt tile by tile ([`TiledNavMesh::rebuild`]).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TiledNavMesh {
    boundary: Polygon,
    reach: i64,
    tile_size: i64,
    tiles: Vec<Tile>,
    mesh: NavMesh,
}

fn bounds_of(points: &[Point]) -> Option<Rect> {
    let first = points.first()?;
    let mut rect = Rect::new(first.x, first.y, first.x, first.y);
    for p in points {
        rect = Rect::new(
            rect.min_x.min(p.x),
            rect.min_y.min(p.y),
            rect.max_x.max(p.x),
            rect.max_y.max(p.y),
        );
    }
    Some(rect)
}

fn grown(rect: Rect, by: i64) -> Rect {
    Rect::new(
        rect.min_x - by,
        rect.min_y - by,
        rect.max_x + by,
        rect.max_y + by,
    )
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.min_x <= b.max_x && b.min_x <= a.max_x && a.min_y <= b.max_y && b.min_y <= a.max_y
}

/// Each obstacle's box grown by twice `reach` and two units: a squared corner reaches up to 1.41
/// times the reach from the corner it cuts across (`nav_region`), so the grown box never falls
/// short of the grown obstacle.
fn reach_boxes(obstacles: &[Solid], reach: i64) -> Vec<Option<Rect>> {
    obstacles
        .iter()
        .map(|s| bounds_of(&s.outer).map(|r| grown(r, 2 * reach + 2)))
        .collect()
}

/// `numerator / denominator` rounded to the nearest whole number, halves away from zero.
fn round_div(numerator: i128, denominator: i128) -> i64 {
    let (n, d) = if denominator < 0 {
        (-numerator, -denominator)
    } else {
        (numerator, denominator)
    };
    (if n >= 0 {
        (2 * n + d) / (2 * d)
    } else {
        -((-2 * n + d) / (2 * d))
    }) as i64
}

/// Where the edge `a`-`b` strictly crosses the vertical line `x` (or, `vertical` false, the
/// horizontal line `y = at`), rounded from the edge taken lowest end first, so the edge gives the
/// same point whichever way it runs.
fn crossing(a: Point, b: Point, at: i64, vertical: bool) -> Option<Point> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let (ua, va, ub, vb) = if vertical {
        (a.x, a.y, b.x, b.y)
    } else {
        (a.y, a.x, b.y, b.x)
    };
    if !((ua < at && at < ub) || (ub < at && at < ua)) {
        return None;
    }
    let v = va
        + round_div(
            (vb as i128 - va as i128) * (at as i128 - ua as i128),
            ub as i128 - ua as i128,
        );
    Some(if vertical {
        Point::new(at, v)
    } else {
        Point::new(v, at)
    })
}

/// `region` with every edge split where it crosses one of `square`'s four lines.
fn split_at_lines(region: &[Polygon], square: Rect) -> Vec<Polygon> {
    let lines = [
        (square.min_x, true),
        (square.max_x, true),
        (square.min_y, false),
        (square.max_y, false),
    ];
    region
        .iter()
        .map(|polygon| {
            let mut out = Vec::with_capacity(polygon.len());
            for i in 0..polygon.len() {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                out.push(a);
                let mut cuts: Vec<Point> = lines
                    .iter()
                    .filter_map(|&(at, vertical)| crossing(a, b, at, vertical))
                    .collect();
                let along = |p: &Point| {
                    (p.x as i128 - a.x as i128) * (b.x as i128 - a.x as i128)
                        + (p.y as i128 - a.y as i128) * (b.y as i128 - a.y as i128)
                };
                cuts.sort_by_key(|p| (along(p), *p));
                cuts.dedup();
                out.extend(cuts.into_iter().filter(|p| *p != a && *p != b));
            }
            out.dedup();
            while out.len() > 1 && out.first() == out.last() {
                out.pop();
            }
            out
        })
        .filter(|p| p.len() >= 3)
        .collect()
}

fn to_path(polygon: &Polygon) -> Path64 {
    polygon.iter().map(|p| Point64::new(p.x, p.y)).collect()
}

/// The convex polygons of one tile.
fn cut_tile(
    boundary: &Polygon,
    inputs: &[Solid],
    reach: i64,
    square: Rect,
) -> Result<Vec<Polygon>, TriangulateError> {
    let region = walkable_region_of_solids(std::slice::from_ref(boundary), inputs, reach);
    let split: Paths64 = split_at_lines(&region, square)
        .iter()
        .map(to_path)
        .collect();
    let clipped = intersect_64(
        &split,
        &vec![to_path(&square.to_polygon())],
        FillRule::NonZero,
    );
    let clipped: Vec<Polygon> = clipped
        .iter()
        .map(|path| {
            path.iter()
                .map(|p| Point::new(p.x, p.y))
                .collect::<Polygon>()
        })
        .filter(|p| p.len() >= 3)
        .collect();
    NavMesh::convex_pieces(&repair_crossings(&clipped))
}

impl TiledNavMesh {
    /// The mesh inside `boundary` (whose union is shrunk by `reach`, as `nav_region` shrinks
    /// it) less `obstacles` grown by `reach`, in tiles `tile_size` units square (at least one).
    pub fn build(
        boundary: &Polygon,
        obstacles: &[Solid],
        reach: i64,
        tile_size: i64,
    ) -> Result<TiledNavMesh, TriangulateError> {
        let mut tiled = TiledNavMesh {
            boundary: boundary.clone(),
            reach,
            tile_size: tile_size.max(1),
            tiles: Vec::new(),
            mesh: NavMesh::default(),
        };
        tiled.rebuild(obstacles)?;
        Ok(tiled)
    }

    /// The mesh as it stands.
    pub fn mesh(&self) -> &NavMesh {
        &self.mesh
    }

    /// How many tiles the mesh is kept in.
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Each tile's square, in order (row by row from the south-west).
    pub fn tile_squares(&self) -> Vec<Rect> {
        self.tiles.iter().map(|t| t.square).collect()
    }

    /// The mesh for `obstacles` now, cutting again only the tiles whose inputs changed (see the
    /// header). On a fault the mesh is left as it was.
    pub fn rebuild(&mut self, obstacles: &[Solid]) -> Result<Rebuilt, TriangulateError> {
        self.rebuild_where(obstacles, None)
    }

    /// [`TiledNavMesh::rebuild`] when only obstacles within `changed` changed: every obstacle
    /// added, removed or moved since the last rebuild has its box (where it was and where it is)
    /// inside one of these rectangles, and the rest are listed in the same order as before. Only
    /// the tiles such a box reaches gather and compare their inputs; the rest are kept as they
    /// are. Gives what [`TiledNavMesh::rebuild`] gives.
    pub fn rebuild_area(
        &mut self,
        obstacles: &[Solid],
        changed: &[Rect],
    ) -> Result<Rebuilt, TriangulateError> {
        self.rebuild_where(obstacles, Some(changed))
    }

    fn rebuild_where(
        &mut self,
        obstacles: &[Solid],
        changed: Option<&[Rect]>,
    ) -> Result<Rebuilt, TriangulateError> {
        let size = self.tile_size;
        // Tiles cover only where a walker may stand: the boundary's box shrunk by the reach.
        let Some(bounds) = bounds_of(&self.boundary)
            .map(|b| grown(b, -self.reach))
            .filter(|b| b.min_x < b.max_x && b.min_y < b.max_y)
        else {
            self.tiles.clear();
            self.mesh = NavMesh::default();
            return Ok(Rebuilt::default());
        };
        let (c0, c1) = (
            bounds.min_x.div_euclid(size),
            (bounds.max_x - 1).div_euclid(size),
        );
        let (r0, r1) = (
            bounds.min_y.div_euclid(size),
            (bounds.max_y - 1).div_euclid(size),
        );
        let columns = (c1 - c0 + 1) as usize;
        let square_at = |row: i64, column: i64| {
            Rect::new(
                column * size,
                row * size,
                (column + 1) * size,
                (row + 1) * size,
            )
        };
        let count = columns * (r1 - r0 + 1) as usize;
        // The same tiles as before, square for square: then a tile is found by its index and only
        // the tiles round the change are joined again.
        let same_layout = self.tiles.len() == count
            && self.tiles.first().map(|t| t.square) == Some(square_at(r0, c0))
            && self.tiles.last().map(|t| t.square) == Some(square_at(r1, c1));
        let reaches_change: Option<Vec<Rect>> = changed.filter(|_| same_layout).map(|rects| {
            rects
                .iter()
                .map(|r| grown(*r, 2 * self.reach + 2))
                .collect()
        });
        let boxes = reach_boxes(obstacles, self.reach);
        // Each old tile by its south-west corner; nothing of `self` changes until every new
        // tile is cut, so a fault leaves the mesh and its tiles as they were.
        // With the same layout a tile is found by its place in the grid.
        let old: BTreeMap<(i64, i64), usize> = if same_layout {
            BTreeMap::new()
        } else {
            self.tiles
                .iter()
                .enumerate()
                .map(|(i, t)| ((t.square.min_x, t.square.min_y), i))
                .collect()
        };
        // Each tile in order: an old one kept, its earlier cut taken back, or one cut afresh.
        let mut plan: Vec<Planned> = Vec::with_capacity(count);
        let mut cut = 0;
        for row in r0..=r1 {
            for column in c0..=c1 {
                let square = square_at(row, column);
                let reaches = grown(square, 1);
                let found = if same_layout {
                    Some(plan.len())
                } else {
                    old.get(&(square.min_x, square.min_y)).copied()
                }
                .filter(|&i| self.tiles[i].square == square);
                if let (Some(kept), Some(change)) = (found, &reaches_change) {
                    if !change.iter().any(|&g| overlap(g, reaches)) {
                        // The caller's promise (`rebuild_area`), checked in a debug build.
                        #[cfg(debug_assertions)]
                        {
                            let inputs: Vec<&Solid> = obstacles
                                .iter()
                                .zip(&boxes)
                                .filter(|(_, g)| g.is_some_and(|g| overlap(g, reaches)))
                                .map(|(s, _)| s)
                                .collect();
                            let had: Vec<&Solid> = self.tiles[kept].cut.inputs.iter().collect();
                            debug_assert_eq!(
                                inputs, had,
                                "rebuild_area: an obstacle changed outside the area given"
                            );
                        }
                        plan.push(Planned::Kept(kept));
                        continue;
                    }
                }
                let inputs: Vec<Solid> = obstacles
                    .iter()
                    .zip(&boxes)
                    .filter(|(_, g)| g.is_some_and(|g| overlap(g, reaches)))
                    .map(|(s, _)| s.clone())
                    .collect();
                if let Some(i) = found {
                    let tile = &self.tiles[i];
                    if tile.cut.inputs == inputs {
                        plan.push(Planned::Kept(i));
                        continue;
                    }
                    if tile.earlier.as_ref().is_some_and(|e| e.inputs == inputs) {
                        plan.push(Planned::TakenBack(i));
                        continue;
                    }
                }
                let polygons = cut_tile(&self.boundary, &inputs, self.reach, square)?;
                cut += 1;
                plan.push(Planned::Cut {
                    square,
                    cut: Cut { inputs, polygons },
                    old: found,
                });
            }
        }
        let mut old_tiles: Vec<Option<Tile>> = self.tiles.drain(..).map(Some).collect();
        let mut changed_tiles = Vec::new();
        for (index, step) in plan.into_iter().enumerate() {
            let tile = match step {
                Planned::Kept(kept) => old_tiles[kept].take(),
                Planned::TakenBack(kept) => old_tiles[kept].take().map(|mut tile| {
                    if let Some(earlier) = tile.earlier.as_mut() {
                        std::mem::swap(&mut tile.cut, earlier);
                    }
                    changed_tiles.push(index);
                    tile
                }),
                Planned::Cut { square, cut, old } => {
                    changed_tiles.push(index);
                    let earlier = old
                        .and_then(|i| old_tiles[i].take())
                        .map(|tile| Box::new(tile.cut));
                    Some(Tile {
                        square,
                        cut,
                        joined: Vec::new(),
                        earlier,
                    })
                }
            };
            if let Some(tile) = tile {
                self.tiles.push(tile);
            }
        }
        let rebuilt = Rebuilt {
            squares: changed_tiles
                .iter()
                .map(|&i| self.tiles[i].square)
                .collect(),
            cut,
        };
        if !same_layout || self.tiles.len() != count {
            for index in 0..self.tiles.len() {
                self.tiles[index].joined = self.joined(index, columns);
            }
            self.mesh = NavMesh::from_convex_polygons(
                self.tiles
                    .iter()
                    .flat_map(|t| t.joined.iter().cloned())
                    .collect(),
            );
            return Ok(rebuilt);
        }
        if changed_tiles.is_empty() {
            return Ok(rebuilt);
        }
        // Join again the tiles cut and the four beside each, and patch the mesh there.
        let mut rejoin = BTreeSet::new();
        for &index in &changed_tiles {
            rejoin.insert(index);
            rejoin.extend(neighbours(index, columns, count));
        }
        let mut squares = Vec::with_capacity(rejoin.len());
        for &index in &rejoin {
            self.tiles[index].joined = self.joined(index, columns);
            squares.push(self.tiles[index].square);
        }
        let added: Vec<&[Polygon]> = rejoin
            .iter()
            .map(|&i| self.tiles[i].joined.as_slice())
            .collect();
        let mesh = std::mem::take(&mut self.mesh).patched(&squares, &added);
        self.mesh = mesh;
        Ok(rebuilt)
    }

    /// Tile `index`'s polygons joined to its edge neighbours' (`join`).
    fn joined(&self, index: usize, columns: usize) -> Vec<Polygon> {
        let beside: Vec<&[Polygon]> = neighbours(index, columns, self.tiles.len())
            .map(|i| self.tiles[i].cut.polygons.as_slice())
            .collect();
        let tile = &self.tiles[index];
        join::join_tile(tile.square, &tile.cut.polygons, &beside)
    }
}

/// The tiles beside tile `index` across an edge, in a grid `columns` wide of `count` tiles.
fn neighbours(index: usize, columns: usize, count: usize) -> impl Iterator<Item = usize> {
    let column = index % columns;
    [
        (column > 0).then(|| index - 1),
        (column + 1 < columns).then(|| index + 1),
        index.checked_sub(columns),
        Some(index + columns).filter(|&i| i < count),
    ]
    .into_iter()
    .flatten()
}

/// One tile of a re-cut mesh, in order: an old tile kept as it was (its index among the old
/// tiles), an old tile whose earlier cut is taken back, or one cut afresh because its square or
/// its obstacles changed (the old tile at its square, whose cut it keeps as the earlier one).
enum Planned {
    Kept(usize),
    TakenBack(usize),
    Cut {
        square: Rect,
        cut: Cut,
        old: Option<usize>,
    },
}
