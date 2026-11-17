// The mesh search against a search that shares none of its code: Dijkstra over the visibility
// graph of the mesh's outline vertices, written here. A segment is seen when no outline edge
// properly crosses it and every piece of it between the outline vertices on it lies on the mesh
// (its middle, exactly, in some polygon). On tilted triangles, boxes in rows (whole and in tiles),
// diamonds and triangles meeting point to point, with starts and goals on mesh corners and edge
// middles, every route is as long as the visibility graph's shortest, both ways. Where obstacles
// touch at a point (an outline vertex that starts two outline edges) a walker cannot pass: here
// no segment passes through such a point or ends at it, which is true to the walkable region
// only where each side of the point opens less than half a turn, so no shortest route bends
// there (the triangles meeting point to point); other such levels are left to `turning_tests`.

use super::turning_tests::bowtie_field;
use super::{g, p, square, Lcg};
use xrpg_pathing::{MeshSearch, NavMesh, Point, Polygon, Sheet, Solid, TiledNavMesh};

fn orient(a: Point, b: Point, c: Point) -> i128 {
    (b.x - a.x) as i128 * (c.y - a.y) as i128 - (b.y - a.y) as i128 * (c.x - a.x) as i128
}

fn length(a: Point, b: Point) -> f64 {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    (dx * dx + dy * dy).sqrt()
}

struct Visibility<'m> {
    mesh: &'m NavMesh,
    outline: Vec<(Point, Point)>,
    corners: Vec<Point>,
    pinches: Vec<Point>,
}

impl<'m> Visibility<'m> {
    fn new(mesh: &'m NavMesh) -> Self {
        let mut outline = Vec::new();
        let mut corners = Vec::new();
        for i in 0..mesh.polygons().len() {
            let points = mesh.polygon_points(i);
            let n = points.len();
            for k in 0..n {
                if mesh.polygons()[i].neighbours[k].is_none() {
                    outline.push((points[k], points[(k + 1) % n]));
                    corners.push(points[k]);
                    corners.push(points[(k + 1) % n]);
                }
            }
        }
        let mut starts: Vec<Point> = outline.iter().map(|e| e.0).collect();
        starts.sort_by_key(|q| (q.x, q.y));
        let pinches: Vec<Point> = starts
            .windows(2)
            .filter(|w| w[0] == w[1])
            .map(|w| w[0])
            .collect();
        corners.sort_by_key(|q| (q.x, q.y));
        corners.dedup();
        corners.retain(|q| !pinches.contains(q));
        Visibility {
            mesh,
            outline,
            corners,
            pinches,
        }
    }

    /// Whether the doubled point `(x, y)` is in some polygon or on its edge, exactly.
    fn on_mesh_doubled(&self, x: i64, y: i64) -> bool {
        let m = p(x, y);
        (0..self.mesh.polygons().len()).any(|i| {
            let points = self.mesh.polygon_points(i);
            let n = points.len();
            (0..n).all(|k| {
                let (a, b) = (points[k], points[(k + 1) % n]);
                orient(p(2 * a.x, 2 * a.y), p(2 * b.x, 2 * b.y), m) >= 0
            })
        })
    }

    fn sees(&self, a: Point, b: Point) -> bool {
        if a == b {
            return true;
        }
        if self.pinches.iter().any(|&q| {
            orient(a, b, q) == 0
                && (q.x - a.x) as i128 * (q.x - b.x) as i128
                    + (q.y - a.y) as i128 * (q.y - b.y) as i128
                    <= 0
        }) {
            return false;
        }
        for &(c, d) in &self.outline {
            let (o1, o2) = (orient(a, b, c), orient(a, b, d));
            let (o3, o4) = (orient(c, d, a), orient(c, d, b));
            if o1 * o2 < 0 && o3 * o4 < 0 {
                return false;
            }
        }
        // The outline vertices on the segment, in order along it, cut it into pieces.
        let along = |q: Point| {
            (q.x - a.x) as i128 * (b.x - a.x) as i128 + (q.y - a.y) as i128 * (b.y - a.y) as i128
        };
        let full = along(b);
        let mut stops: Vec<Point> = self
            .corners
            .iter()
            .copied()
            .filter(|&q| orient(a, b, q) == 0 && along(q) > 0 && along(q) < full)
            .collect();
        stops.sort_by_key(|&q| along(q));
        stops.insert(0, a);
        stops.push(b);
        stops
            .windows(2)
            .all(|w| self.on_mesh_doubled(w[0].x + w[1].x, w[0].y + w[1].y))
    }

    /// The shortest route's length from `start` to `goal` through the outline's corners.
    fn shortest(&self, start: Point, goal: Point) -> Option<f64> {
        let mut points = vec![start, goal];
        points.extend(self.corners.iter().copied());
        let n = points.len();
        let mut best = vec![f64::INFINITY; n];
        let mut done = vec![false; n];
        best[0] = 0.0;
        loop {
            let next = (0..n)
                .filter(|&i| !done[i] && best[i].is_finite())
                .min_by(|&i, &j| best[i].total_cmp(&best[j]).then(i.cmp(&j)))?;
            if next == 1 {
                return Some(best[1]);
            }
            done[next] = true;
            for i in 0..n {
                if !done[i] && self.sees(points[next], points[i]) {
                    let through = best[next] + length(points[next], points[i]);
                    if through < best[i] {
                        best[i] = through;
                    }
                }
            }
        }
    }
}

/// Starts and goals on the mesh's corners and its edges' middles, taken evenly through them.
fn places(mesh: &NavMesh, count: usize) -> Vec<Point> {
    let mut all = Vec::new();
    for i in 0..mesh.polygons().len() {
        let points = mesh.polygon_points(i);
        let n = points.len();
        for k in 0..n {
            let (a, b) = (points[k], points[(k + 1) % n]);
            all.push(a);
            all.push(p((a.x + b.x) / 2, (a.y + b.y) / 2));
        }
    }
    all.sort_by_key(|q| (q.x, q.y));
    all.dedup();
    let pinches = Visibility::new(mesh).pinches;
    all.retain(|&q| {
        !mesh.polygons_containing(q, Sheet::GROUND).is_empty() && !pinches.contains(&q)
    });
    let step = (all.len() / count).max(1);
    all.into_iter().step_by(step).take(count).collect()
}

/// Asks the mesh search and the visibility graph between `count` places, each paired with one
/// further on; panics where their lengths differ.
fn compare(mesh: &NavMesh, count: usize, seed: u64, also: &[(Point, Point)]) {
    let search = MeshSearch::new(mesh);
    let graph = Visibility::new(mesh);
    // The places, and as many whole-number points anywhere on the mesh.
    let mut at = places(mesh, count);
    let mut random = Lcg(seed);
    let (lo, hi) = (at[0].x, at[at.len() - 1].x);
    while at.len() < count * 2 {
        let q = p(lo + random.below(hi - lo), lo + random.below(hi - lo));
        if !mesh.polygons_containing(q, Sheet::GROUND).is_empty() && !graph.pinches.contains(&q) {
            at.push(q);
        }
    }
    let mut compared = 0;
    let mut pairs: Vec<(Point, Point)> = (0..count * 2)
        .map(|k| (at[k], at[random.below(at.len() as i64) as usize]))
        .collect();
    pairs.extend_from_slice(also);
    for (start, goal) in pairs {
        let route = search.find_route(g(start), g(goal)).unwrap();
        let Some(shortest) = graph.shortest(start, goal) else {
            assert!(
                !route.goal_reached,
                "{start:?} to {goal:?}: reached, not seen"
            );
            continue;
        };
        assert!(
            route.goal_reached,
            "{start:?} to {goal:?}: seen, not reached"
        );
        assert!(
            (route.length - shortest).abs() <= 1e-9 * shortest.max(1.0),
            "{start:?} to {goal:?}: the search's {} by {:?}, the visibility graph's {shortest}",
            route.length,
            route.points
        );
        compared += 1;
    }
    assert!(
        compared > count,
        "only {compared} of {} compared",
        count * 2
    );
}

fn triangles(seed: u64, size: i64, cells: i64) -> Vec<Polygon> {
    let mut random = Lcg(seed);
    let cell = size / cells;
    let mut field = Vec::new();
    for row in 0..cells {
        for column in 0..cells {
            let (x0, y0) = (column * cell + cell / 8, row * cell + cell / 8);
            let span = cell * 3 / 4;
            let mut corner = || p(x0 + random.below(span), y0 + random.below(span));
            let (a, b, c) = (corner(), corner(), corner());
            match orient(a, b, c).cmp(&0) {
                std::cmp::Ordering::Greater => field.push(vec![a, b, c]),
                std::cmp::Ordering::Less => field.push(vec![a, c, b]),
                std::cmp::Ordering::Equal => {}
            }
        }
    }
    field
}

/// Boxes on 4 m positions, 4 m across and 4 or 8 m long, so their sides line up with one
/// another and with the tile lines, and some meet side to side or corner to corner.
fn rows_of_boxes(seed: u64, size: i64) -> Vec<Polygon> {
    let mut random = Lcg(seed);
    let mut field = Vec::new();
    for row in 0..size / 4_000 - 2 {
        for column in 0..size / 4_000 - 2 {
            if random.below(3) != 0 {
                continue;
            }
            let (x, y) = (column * 4_000 + 4_000, row * 4_000 + 4_000);
            let long = 4_000 * (1 + random.below(2));
            field.push(square(x, y, x + 4_000, y + long.min(size - 4_000 - y)));
        }
    }
    field
}

fn diamonds(size: i64, cells: i64) -> Vec<Polygon> {
    let cell = size / cells;
    let r = cell * 3 / 10;
    (0..cells * cells)
        .filter(|k| k % 4 != 1)
        .map(|k| {
            let (cx, cy) = ((k % cells) * cell + cell / 2, (k / cells) * cell + cell / 2);
            vec![p(cx, cy - r), p(cx + r, cy), p(cx, cy + r), p(cx - r, cy)]
        })
        .collect()
}

#[test]
fn on_tilted_triangles_the_route_is_the_visibility_graphs_shortest() {
    let mesh = NavMesh::build(
        &[square(0, 0, 60_000, 60_000)],
        &triangles(23, 60_000, 6),
        0,
    );
    compare(&mesh.unwrap(), 160, 29, &[]);
}

#[test]
fn on_boxes_in_rows_whole_and_in_tiles_the_route_is_the_visibility_graphs_shortest() {
    let field = rows_of_boxes(31, 64_000);
    let boundary = square(0, 0, 64_000, 64_000);
    compare(
        &NavMesh::build(std::slice::from_ref(&boundary), &field, 0).unwrap(),
        160,
        37,
        &[],
    );
    let solids: Vec<Solid> = field.into_iter().map(Solid::from).collect();
    let tiled = TiledNavMesh::build(&boundary, &solids, 0, 8_000).unwrap();
    compare(tiled.mesh(), 160, 41, &[]);
}

#[test]
fn on_diamonds_the_route_is_the_visibility_graphs_shortest() {
    let mesh = NavMesh::build(&[square(0, 0, 60_000, 60_000)], &diamonds(60_000, 6), 0);
    compare(&mesh.unwrap(), 160, 43, &[]);
}

#[test]
fn on_triangles_meeting_point_to_point_the_route_is_the_visibility_graphs_shortest() {
    let mesh = NavMesh::build(&[square(0, 0, 80_000, 80_000)], &bowtie_field(), 0);
    compare(
        &mesh.unwrap(),
        160,
        47,
        &[(p(76_000, 16_000), p(73_828, 1_420))],
    );
}
