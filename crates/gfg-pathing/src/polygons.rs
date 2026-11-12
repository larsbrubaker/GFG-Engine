//! A set of outline polygons against a segment or a point: the questions the path finder asks
//! of the whole region it routes through. Each is the single-polygon answer from `segments`
//! gathered over every polygon, in polygon order then edge order, so the same outlines always
//! give their answers in the same order.

use crate::point::{Point, Polygon};
use crate::segments::{self, Intersection};

/// A place on the outlines: which polygon, which of its edges (by the edge's first corner), and
/// the point itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PolyPoint {
    pub poly_index: usize,
    pub point_index: usize,
    pub position: Point,
}

/// What a quick inside test knows about a point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InsideState {
    Inside,
    Outside,
    /// The quick test cannot say; ask the polygons.
    Unknown,
}

/// A quick inside test a caller may have (the path finder's distance map), tried before the
/// polygons are counted.
pub type FastInsideCheck<'a> = &'a dyn Fn(Point) -> InsideState;

/// Every place the segment from `start` to `end` meets an edge of any polygon.
pub fn find_crossing_points(polygons: &[Polygon], start: Point, end: Point) -> Vec<PolyPoint> {
    let mut crossings = Vec::new();
    for (poly_index, polygon) in polygons.iter().enumerate() {
        for (point_index, position) in segments::find_crossing_points(polygon, start, end) {
            crossings.push(PolyPoint {
                poly_index,
                point_index,
                position,
            });
        }
    }
    crossings
}

/// How the segment from `start` to `end` meets the polygons: crossing any, only touching, or
/// not at all.
pub fn find_intersection(polygons: &[Polygon], start: Point, end: Point) -> Intersection {
    let mut best = Intersection::None;
    for polygon in polygons {
        match segments::find_intersection(polygon, start, end) {
            Intersection::Intersect => return Intersection::Intersect,
            Intersection::Colinear => best = Intersection::Colinear,
            Intersection::None => {}
        }
    }
    best
}

/// Whether `test` lies on an edge of any polygon, within one unit.
pub fn touching_edge(polygons: &[Polygon], test: Point) -> bool {
    polygons
        .iter()
        .any(|polygon| segments::touching_edge(polygon, test))
}

/// Whether `position` is inside the region the polygons bound: on any edge, or inside an odd
/// number of them (so a hole's inside is outside). A quick test, when given, answers first for
/// points that are not on an edge.
pub fn point_is_inside(
    polygons: &[Polygon],
    position: Point,
    fast_inside_check: Option<FastInsideCheck<'_>>,
) -> bool {
    if touching_edge(polygons, position) {
        return true;
    }
    let mut inside_count = 0;
    for polygon in polygons {
        match fast_inside_check.map(|check| check(position)) {
            Some(InsideState::Inside) => return true,
            Some(InsideState::Outside) => return false,
            Some(InsideState::Unknown) | None => {
                if segments::point_is_inside(polygon, position) != 0 {
                    inside_count += 1;
                }
            }
        }
    }
    inside_count % 2 == 1
}

/// Where a point that is outside the region lands when moved the shortest way onto the
/// outlines: the nearest corner, or the foot of the perpendicular to the nearest edge. None
/// when the point is already inside.
///
/// With no polygon of three or more corners there is nothing to move onto, and the answer is
/// the point itself on polygon 0, as the original gives it.
pub fn move_point_inside_boundary(
    polygons: &[Polygon],
    start_position: Point,
    fast_inside_check: Option<FastInsideCheck<'_>>,
) -> Option<PolyPoint> {
    if point_is_inside(polygons, start_position, fast_inside_check) {
        return None;
    }
    let mut best = PolyPoint {
        poly_index: 0,
        point_index: 0,
        position: start_position,
    };
    let mut best_dist = i64::MAX;
    for (poly_index, polygon) in polygons.iter().enumerate() {
        let count = polygon.len();
        if count < 3 {
            continue;
        }
        for point_index in 0..count {
            let segment_start = polygon[point_index];
            let from_start = start_position - segment_start;
            let dist_from_start = from_start.length();
            if dist_from_start < best_dist {
                best_dist = dist_from_start;
                best = PolyPoint {
                    poly_index,
                    point_index,
                    position: segment_start,
                };
            }

            let segment_end = polygon[(point_index + 1) % count];
            let delta = segment_end - segment_start;
            let length = delta.length();
            let left = delta.perpendicular_left();
            let left_length = left.length();
            if length != 0 {
                let along = delta.dot(from_start) / length;
                if along >= 0 && along <= length {
                    let aside = left.dot(from_start) / left_length;
                    if aside.abs() < best_dist {
                        let mut on_edge = start_position;
                        if aside != 0 {
                            on_edge = start_position - left * aside / left_length;
                        }
                        best_dist = aside.abs();
                        best = PolyPoint {
                            poly_index,
                            point_index,
                            position: on_edge,
                        };
                    }
                }
            }
        }
    }
    Some(best)
}

/// The crossings with each run of crossings at the same position reduced to its first.
pub fn skip_same(crossings: &[PolyPoint]) -> Vec<PolyPoint> {
    let mut kept: Vec<PolyPoint> = Vec::new();
    let mut last: Option<Point> = None;
    for crossing in crossings {
        if last != Some(crossing.position) {
            kept.push(*crossing);
        }
        last = Some(crossing.position);
    }
    kept
}
