// Test area: the navigation mesh built from outlines and the shortest-route search across it,
// measured against the path finder on the same outlines.

#[path = "navmesh/compare_tests.rs"]
mod compare_tests;
#[path = "navmesh/cut_out_tests.rs"]
mod cut_out_tests;
#[path = "navmesh/locate_tests.rs"]
mod locate_tests;
#[path = "navmesh/mesh_tests.rs"]
mod mesh_tests;
#[path = "navmesh/outline_tests.rs"]
mod outline_tests;
#[path = "navmesh/reach_tests.rs"]
mod reach_tests;
#[path = "navmesh/region_within_tests.rs"]
mod region_within_tests;
#[path = "navmesh/seam_join_tests.rs"]
mod seam_join_tests;
#[path = "navmesh/search_tests.rs"]
mod search_tests;
#[path = "navmesh/sheets_tests.rs"]
mod sheets_tests;
#[path = "navmesh/tiles_tests.rs"]
mod tiles_tests;
#[path = "navmesh/turning_tests.rs"]
mod turning_tests;
#[path = "navmesh/visibility_tests.rs"]
mod visibility_tests;

use xrpg_pathing::{MeshRoute, NavMesh, Point, Polygon, Sheet};

pub fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

/// A point on the ground sheet, where every mesh of one plan lies.
pub fn g(point: Point) -> (Point, Sheet) {
    (point, Sheet::GROUND)
}

/// A route's points in plan, its sheets left out.
pub fn plan(route: &MeshRoute) -> Vec<Point> {
    route.points.iter().map(|&(point, _)| point).collect()
}

pub fn square(min_x: i64, min_y: i64, max_x: i64, max_y: i64) -> Polygon {
    vec![
        p(min_x, min_y),
        p(max_x, min_y),
        p(max_x, max_y),
        p(min_x, max_y),
    ]
}

/// Twice a polygon's signed area, exactly.
pub fn twice_area(polygon: &[Point]) -> i128 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128
        })
        .sum()
}

/// Twice the area the mesh's polygons cover.
pub fn mesh_twice_area(mesh: &NavMesh) -> i128 {
    (0..mesh.polygons().len())
        .map(|i| twice_area(&mesh.polygon_points(i)))
        .sum()
}

/// A small generator of whole numbers, so random fields are the same every run.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn below(&mut self, bound: i64) -> i64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % bound as u64) as i64
    }
}

/// Non-overlapping boxes, one in each cell of a grid over `size` square, some cells left empty.
pub fn box_field(seed: u64, size: i64, cells: i64) -> Vec<Polygon> {
    let mut random = Lcg(seed);
    let cell = size / cells;
    let mut boxes = Vec::new();
    for row in 0..cells {
        for column in 0..cells {
            if random.below(4) == 0 {
                continue;
            }
            let (x0, y0) = (column * cell, row * cell);
            let w = cell / 5 + random.below(cell / 2);
            let h = cell / 5 + random.below(cell / 2);
            let x = x0 + cell / 10 + random.below(cell - w - cell / 5);
            let y = y0 + cell / 10 + random.below(cell - h - cell / 5);
            boxes.push(square(x, y, x + w, y + h));
        }
    }
    boxes
}
