//! The navigation mesh: the walkable region cut into convex polygons that share whole edges, each
//! knowing its neighbour across every edge. Inside one convex polygon any two points see each
//! other, so a route only has to choose which polygons to pass through and where to cross their
//! shared edges; that is the search's work.
//!
//! Building it: `nav_region` gives where a walker's centre may stand, `nav_triangulate` cuts
//! that into triangles, and here neighbouring triangles are merged while the result stays
//! convex. The merge removes one shared edge at a time, in the order of the edges' end points,
//! and keeps it out only if both its ends stay convex corners (a straight corner, where a
//! neighbour's corner meets the edge, counts as convex, so neighbours always share whole
//! edges). The merged polygons are then put in a canonical form: each starts at its lowest
//! corner and the list is sorted. The same outlines, listed in any order, give the same mesh
//! byte for byte. A mesh kept in tiles (`nav_tiles`) joins its tiles' convex polygons through the
//! same canonical form (`NavMesh::from_convex_polygons`), and when some tiles change, patches the
//! mesh it has to the one that form gives (`patch`), so a rebuild pays only round the change.
//!
//! Walk surfaces that lie over one another in plan are sheets (`sheets`): every polygon carries
//! its sheet, a corner is a sheet and a plan point, and sheets meet only along seams the caller
//! states (`NavMesh::from_sheets`). A mesh built from a region or kept in tiles is one plan, every
//! polygon on the ground sheet.
//!
//! Disconnected parts of the region (islands, or rooms with no way between them) are numbered
//! as regions, so a search can tell at once that no route joins two points. Parts are joined
//! only across shared edges: two parts that meet at a single point, where obstacles touch, are
//! separate, as no body passes through a point (`nav_search` keeps to the same rule).
//!
//! The mesh answers where a walker stands with no search: which polygons of a sheet hold a point
//! (`polygons_containing`, exact, testing only the polygons of the point's cell of a grid,
//! `locate`) and the point of the mesh, or of one region or one sheet, nearest another
//! (`nearest_point`, `nearest_point_in_region`, `nearest_point_on_sheet`, and of one polygon `nearest_point_of_polygon`), so a holder can test standing and put a walker back on the mesh
//! without building a `MeshSearch`.
//!
//! A mesh carries its route search's setup (`nav_search::SearchSetup`: its fans and the corners
//! a route can turn at), made on its first search and kept for the next. The setup is worked
//! out from the mesh alone, so keeping it changes no route and no answer is any less
//! deterministic. A mesh is never changed in place: a build, a patch or a tile's re-cut makes a
//! new `NavMesh` whose setup starts unmade, so a setup is never stale; a patch given no squares
//! replaces nothing and returns the same mesh, which keeps its setup. A clone keeps the setup it
//! was made with (the same mesh); equality and the debug form leave it out, so a patched mesh
//! still equals a fresh build. The grid `polygons_containing` asks is kept the same way.

use std::collections::{BTreeMap, VecDeque};
use std::sync::OnceLock;

use crate::nav_region::{walkable_region, walkable_region_of_solids, Solid};
use crate::nav_repair::repair_crossings;
use crate::nav_search::SearchSetup;
use crate::nav_triangulate::{triangulate_region, Triangles, TriangulateError};
use crate::point::{Point, Polygon};

mod locate;
mod patch;
mod seams;
mod sheets;

pub use seams::{SeamJoin, SEAM_DRIFT};
pub use sheets::{MeshInputError, Seam, Sheet};

use locate::PointIndex;

/// One convex polygon of a [`NavMesh`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavPolygon {
    /// Its corners, indices into [`NavMesh::vertices`], counter-clockwise, lowest first.
    pub corners: Vec<usize>,
    /// Across the edge from corner `i` to corner `i + 1`: the neighbouring polygon, or None
    /// where the edge lies on the region's outline.
    pub neighbours: Vec<Option<usize>>,
    /// The walk surface it lies on ([`Sheet::GROUND`] for a mesh of one plan).
    pub sheet: Sheet,
    /// Which connected part of the region this polygon belongs to (see [`NavMesh::region_count`]).
    pub region: usize,
}

/// A walkable region as convex polygons.
#[derive(Clone, Default)]
pub struct NavMesh {
    vertices: Vec<Point>,
    polygons: Vec<NavPolygon>,
    region_count: usize,
    /// What a route search across this mesh is set up with, made on its first search (see the
    /// header). Left out of equality and of the debug form.
    search: OnceLock<SearchSetup>,
    /// Its polygons by grid cell, made on the first question of where a point is
    /// (`locate`). Left out of equality and of the debug form, as `search` is.
    locate: OnceLock<PointIndex>,
}

impl PartialEq for NavMesh {
    fn eq(&self, other: &Self) -> bool {
        self.vertices == other.vertices
            && self.polygons == other.polygons
            && self.region_count == other.region_count
    }
}

impl Eq for NavMesh {}

impl std::fmt::Debug for NavMesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavMesh")
            .field("vertices", &self.vertices)
            .field("polygons", &self.polygons)
            .field("region_count", &self.region_count)
            .finish()
    }
}

/// Twice the signed area of the triangle `a`, `b`, `c`: positive when it turns left.
pub(crate) fn cross(a: Point, b: Point, c: Point) -> i128 {
    // Widened before subtracting, so no pair of `i64` points overflows.
    let (abx, aby) = (b.x as i128 - a.x as i128, b.y as i128 - a.y as i128);
    let (acx, acy) = (c.x as i128 - a.x as i128, c.y as i128 - a.y as i128);
    abx * acy - aby * acx
}

impl NavMesh {
    /// The route search's setup for this mesh, made on the first call.
    pub(crate) fn search_setup(&self) -> &SearchSetup {
        self.search.get_or_init(|| SearchSetup::new(self))
    }

    /// The mesh for a walker of `agent_radius` units: inside `boundaries`, outside
    /// `obstacles`, each solid whatever its winding, keeping the radius from both
    /// (`nav_region::walkable_region`).
    pub fn build(
        boundaries: &[Polygon],
        obstacles: &[Polygon],
        agent_radius: i64,
    ) -> Result<NavMesh, TriangulateError> {
        NavMesh::from_region(&walkable_region(boundaries, obstacles, agent_radius))
    }

    /// [`NavMesh::build`] for obstacles that state the open ground they enclose
    /// (`nav_region::walkable_region_of_solids`).
    pub fn build_of_solids(
        boundaries: &[Polygon],
        obstacles: &[Solid],
        agent_radius: i64,
    ) -> Result<NavMesh, TriangulateError> {
        NavMesh::from_region(&walkable_region_of_solids(
            boundaries,
            obstacles,
            agent_radius,
        ))
    }

    /// The mesh over a region as clipper2-rust gives one: outer loops counter-clockwise, holes
    /// clockwise, inside where the winding number is not zero. Edges that cross after
    /// clipper2-rust rounded them are bent to meet first (`nav_repair`).
    pub fn from_region(region: &[Polygon]) -> Result<NavMesh, TriangulateError> {
        let region = repair_crossings(region);
        Ok(NavMesh::from_triangles(triangulate_region(&region)?))
    }

    fn from_triangles(triangles: Triangles) -> NavMesh {
        NavMesh::from_convex_polygons(NavMesh::merged_points(&triangles))
    }

    fn merged_points(triangles: &Triangles) -> Vec<Polygon> {
        merge_convex(triangles)
            .into_iter()
            .map(|corners| corners.iter().map(|&c| triangles.points[c]).collect())
            .collect()
    }

    /// A region (as [`NavMesh::from_region`] takes one: counter-clockwise outer loops, clockwise
    /// holes, crossings already repaired, as `nav_region` gives it) cut into convex polygons,
    /// counter-clockwise, in no particular order, sharing whole edges where they meet. Every
    /// corner is a corner of the region (`nav_triangulate` adds none), so an outline edge is
    /// split only where another of its corners lies on it. What one tile of a
    /// `nav_tiles::TiledNavMesh` holds, and what a sheet's own region is cut into before
    /// [`NavMesh::from_sheets`] joins it to the others.
    pub fn convex_pieces(region: &[Polygon]) -> Result<Vec<Polygon>, TriangulateError> {
        Ok(NavMesh::merged_points(&triangulate_region(region)?))
    }

    /// The mesh of convex polygons on the ground sheet, each counter-clockwise, that share whole
    /// edges where they meet: each put to start at its lowest corner, the list sorted, the corners
    /// numbered in sorted order and each polygon told its neighbours and its region. The same
    /// polygons in any order give the same mesh.
    pub(crate) fn from_convex_polygons(polygons: Vec<Polygon>) -> NavMesh {
        let on_ground = polygons.into_iter().map(|p| (Sheet::GROUND, p)).collect();
        // With no seams nothing can be refused.
        sheets::assemble(on_ground, &[]).unwrap_or_default()
    }

    /// Every polygon corner, sorted by sheet, then by position: a plan point appears once for
    /// each sheet with a corner there.
    pub fn vertices(&self) -> &[Point] {
        &self.vertices
    }

    pub fn polygons(&self) -> &[NavPolygon] {
        &self.polygons
    }

    /// How many separate parts the walkable region has: no route joins two of them.
    pub fn region_count(&self) -> usize {
        self.region_count
    }

    /// A polygon's corners as points, counter-clockwise.
    pub fn polygon_points(&self, polygon: usize) -> Polygon {
        self.polygons
            .get(polygon)
            .map(|p| p.corners.iter().map(|&c| self.vertices[c]).collect())
            .unwrap_or_default()
    }
    /// A polygon's corner `i`, counting round from its first.
    fn corner(&self, polygon: usize, i: usize) -> Point {
        let corners = &self.polygons[polygon].corners;
        self.vertices[corners[i % corners.len()]]
    }

    /// Whether `point` is inside `polygon` or on its edge: exact, on whole numbers.
    pub fn contains(&self, polygon: usize, point: Point) -> bool {
        let n = self.polygons[polygon].corners.len();
        (0..n).all(|i| cross(self.corner(polygon, i), self.corner(polygon, i + 1), point) >= 0)
    }

    /// Every polygon of `sheet` that `point` is inside or on the edge of, in order. Empty when
    /// it is off that sheet's part of the mesh: where no walker of the mesh's size stands on it.
    /// Only the polygons whose grid cell the point is in are tested (`locate`), which gives the
    /// answer testing every polygon gives.
    pub fn polygons_containing(&self, point: Point, sheet: Sheet) -> Vec<usize> {
        self.locate
            .get_or_init(|| PointIndex::new(self))
            .candidates(point)
            .iter()
            .copied()
            .filter(|&p| self.polygons[p].sheet == sheet && self.contains(p, point))
            .collect()
    }

    /// The point of `region`'s polygons nearest `target` in plan, with the sheet it lies on, on
    /// whole numbers: `target` itself when it is inside a polygon of its sheet, else the nearest
    /// point of an edge rounded to a whole-number point that is inside (or the edge's nearer end
    /// when no rounding is). Ties go to `target`'s own sheet, then to the lower point, then to the
    /// lower sheet.
    pub fn nearest_point_in_region(
        &self,
        region: usize,
        target: (Point, Sheet),
    ) -> Option<(Point, Sheet)> {
        self.nearest_point_among(|polygon| polygon.region == region, target)
    }

    /// The point of the whole mesh nearest `target`, whatever its region, found as
    /// [`NavMesh::nearest_point_in_region`] finds one: where a walker pushed off the mesh is put
    /// back on it. None when the mesh is empty.
    pub fn nearest_point(&self, target: (Point, Sheet)) -> Option<(Point, Sheet)> {
        self.nearest_point_among(|_| true, target)
    }

    /// The point of `target`'s own sheet nearest it, found as [`NavMesh::nearest_point`] finds
    /// one but on that sheet alone: where a walker nudged off its sheet's edge is put back on it.
    /// None when the sheet has no polygon.
    pub fn nearest_point_on_sheet(&self, target: (Point, Sheet)) -> Option<Point> {
        self.nearest_point_among(|polygon| polygon.sheet == target.1, target)
            .map(|(point, _)| point)
    }

    fn nearest_point_among(
        &self,
        keep: impl Fn(&NavPolygon) -> bool,
        (target, sheet): (Point, Sheet),
    ) -> Option<(Point, Sheet)> {
        let mut best: Option<(i128, bool, Point, Sheet)> = None;
        let mut offer = |candidate: Point, on: Sheet| {
            let (dx, dy) = (
                candidate.x as i128 - target.x as i128,
                candidate.y as i128 - target.y as i128,
            );
            let key = (dx * dx + dy * dy, on != sheet, candidate, on);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        };
        for (index, polygon) in self.polygons.iter().enumerate() {
            if !keep(polygon) {
                continue;
            }
            let on = polygon.sheet;
            if self.contains(index, target) {
                if on == sheet {
                    return Some((target, sheet));
                }
                offer(target, on);
                continue;
            }
            self.offer_edge_points(index, target, &mut |candidate| offer(candidate, on));
        }
        best.map(|(_, _, point, on)| (point, on))
    }

    /// The point of `polygon` nearest `target` in plan, on whole numbers, found as
    /// [`NavMesh::nearest_point_in_region`] finds one but in that polygon alone, the lower point
    /// of equals: `target` itself when the polygon holds it. What a holder that weighs each
    /// polygon's nearest point by more than plan distance (a height) asks. None for a polygon the
    /// mesh does not have.
    pub fn nearest_point_of_polygon(&self, polygon: usize, target: Point) -> Option<Point> {
        if polygon >= self.polygons.len() {
            return None;
        }
        if self.contains(polygon, target) {
            return Some(target);
        }
        let mut best: Option<(i128, Point)> = None;
        self.offer_edge_points(polygon, target, &mut |candidate| {
            let (dx, dy) = (
                candidate.x as i128 - target.x as i128,
                candidate.y as i128 - target.y as i128,
            );
            let key = (dx * dx + dy * dy, candidate);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        });
        best.map(|(_, point)| point)
    }

    /// Offers every point of `index`'s outline that may be nearest `target` (which it does not
    /// hold): each corner, and the foot of `target` on each edge rounded to the whole-number
    /// points round it that the polygon holds.
    fn offer_edge_points(&self, index: usize, target: Point, offer: &mut impl FnMut(Point)) {
        for i in 0..self.polygons[index].corners.len() {
            let (a, b) = (self.corner(index, i), self.corner(index, i + 1));
            offer(a);
            // Coordinates below 2^31 (`nav_triangulate::LARGEST_COORDINATE`) keep these in 128 bits.
            let (ex, ey) = (b.x as i128 - a.x as i128, b.y as i128 - a.y as i128);
            let length2 = ex * ex + ey * ey;
            let along =
                (target.x as i128 - a.x as i128) * ex + (target.y as i128 - a.y as i128) * ey;
            if length2 == 0 || along <= 0 || along >= length2 {
                continue;
            }
            let (fx, fy) = (
                a.x as i128 + (ex * along).div_euclid(length2),
                a.y as i128 + (ey * along).div_euclid(length2),
            );
            for (x, y) in [(fx, fy), (fx + 1, fy), (fx, fy + 1), (fx + 1, fy + 1)] {
                let candidate = Point::new(x as i64, y as i64);
                if self.contains(index, candidate) {
                    offer(candidate);
                }
            }
        }
    }
}

/// A polygon's corners turned to start at its lowest (the first of equals): the canonical form.
pub(crate) fn lowest_first(mut corners: Vec<usize>) -> Vec<usize> {
    let lowest = (0..corners.len()).min_by_key(|&i| corners[i]).unwrap_or(0);
    corners.rotate_left(lowest);
    corners
}

/// Numbers each polygon's region, in the polygons' order (each region by the first polygon of
/// it), across shared edges; answers how many there are.
pub(crate) fn number_regions(polygons: &mut [NavPolygon]) -> usize {
    for polygon in polygons.iter_mut() {
        polygon.region = usize::MAX;
    }
    let mut region_count = 0;
    let mut queue = VecDeque::new();
    for start in 0..polygons.len() {
        if polygons[start].region != usize::MAX {
            continue;
        }
        polygons[start].region = region_count;
        queue.push_back(start);
        while let Some(index) = queue.pop_front() {
            for i in 0..polygons[index].neighbours.len() {
                if let Some(next) = polygons[index].neighbours[i] {
                    if polygons[next].region == usize::MAX {
                        polygons[next].region = region_count;
                        queue.push_back(next);
                    }
                }
            }
        }
        region_count += 1;
    }
    region_count
}

/// The triangles merged into convex polygons: each shared edge, in the order of its end points,
/// is removed when both its ends stay convex. The polygons come back in no particular order.
fn merge_convex(triangles: &Triangles) -> Vec<Vec<usize>> {
    let points = &triangles.points;
    let mut polygons: Vec<Option<Vec<usize>>> = triangles
        .triangles
        .iter()
        .map(|t| Some(t.to_vec()))
        .collect();
    let mut owner: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut shared = Vec::new();
    for (index, (corners, outline)) in triangles
        .triangles
        .iter()
        .zip(&triangles.on_outline)
        .enumerate()
    {
        for i in 0..3 {
            let (a, b) = (corners[i], corners[(i + 1) % 3]);
            owner.insert((a, b), index);
            if !outline[i] && a < b {
                shared.push((a, b));
            }
        }
    }
    shared.sort();

    for (a, b) in shared {
        let (Some(&p), Some(&q)) = (owner.get(&(a, b)), owner.get(&(b, a))) else {
            continue;
        };
        if p == q {
            continue;
        }
        let (Some(first), Some(second)) = (polygons[p].as_ref(), polygons[q].as_ref()) else {
            continue;
        };
        let Some(merged) = merge_pair(points, first, second, a, b) else {
            continue;
        };
        owner.remove(&(a, b));
        owner.remove(&(b, a));
        for i in 0..merged.len() {
            owner.insert((merged[i], merged[(i + 1) % merged.len()]), p);
        }
        polygons[p] = Some(merged);
        polygons[q] = None;
    }
    polygons.into_iter().flatten().collect()
}

/// `first` (which runs `a` to `b`) and `second` (which runs `b` to `a`) joined across that edge,
/// when the result is convex at `a` and at `b`.
fn merge_pair(
    points: &[Point],
    first: &[usize],
    second: &[usize],
    a: usize,
    b: usize,
) -> Option<Vec<usize>> {
    let i = first.iter().position(|&c| c == a)?;
    let j = second.iter().position(|&c| c == b)?;
    // `first` from `b` round to `a`, then `second` from after `a` round to before `b`.
    let mut merged: Vec<usize> = (1..=first.len())
        .map(|k| first[(i + k) % first.len()])
        .collect();
    merged.extend((2..second.len()).map(|k| second[(j + k) % second.len()]));
    let count = merged.len();
    let at_a = first.len() - 1;
    let convex_at = |k: usize| {
        let prev = points[merged[(k + count - 1) % count]];
        let next = points[merged[(k + 1) % count]];
        cross(prev, points[merged[k]], next) >= 0
    };
    (convex_at(0) && convex_at(at_a)).then_some(merged)
}
