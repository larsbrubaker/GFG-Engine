// Test area: the whole-number geometry under the path finder: segments, polygons, cleaning and
// winding.

#[path = "geometry/clean_tests.rs"]
mod clean_tests;
#[path = "geometry/polygon_tests.rs"]
mod polygon_tests;
#[path = "geometry/segment_tests.rs"]
mod segment_tests;
#[path = "geometry/winding_tests.rs"]
mod winding_tests;

use xrpg_pathing::Point;

/// A polygon's signed area: positive when it is wound counter-clockwise.
pub fn signed_area(polygon: &[Point]) -> f64 {
    let count = polygon.len();
    let mut twice = 0i128;
    for i in 0..count {
        let (a, b) = (polygon[i], polygon[(i + 1) % count]);
        twice += a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128;
    }
    twice as f64 / 2.0
}
