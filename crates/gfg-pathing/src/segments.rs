//! Two line segments, and one polygon's edges against a segment or a point: where they cross,
//! whether they touch, whether a point lies on an edge or inside the polygon. Everything the
//! path finder asks of a single outline; `polygons` asks the same of a whole set of them.
//!
//! The tests are in whole numbers and deliberately tolerant by one unit: a point within one
//! unit of an edge counts as on it. The path finder relies on that tolerance to treat a point
//! it has just moved onto an outline as being on the outline.

use crate::point::{polygon_bounds, Point};

/// How two segments, or a segment and a polygon, meet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Intersection {
    /// They do not meet.
    None,
    /// They touch along a shared line or at an end.
    Colinear,
    /// They cross.
    Intersect,
}

/// Which way the turn from `start`-`end` to `test` goes: 0 for none (the three are in line), 1
/// for clockwise, 2 for counter-clockwise.
pub fn orientation(start: Point, end: Point, test: Point) -> i32 {
    let value = (end.y - start.y) as i128 * (test.x - end.x) as i128
        - (end.x - start.x) as i128 * (test.y - end.y) as i128;
    match value {
        0 => 0,
        v if v > 0 => 1,
        _ => 2,
    }
}

/// Whether `test` lies on the segment from `start` to `end`, within one unit.
pub fn on_segment(start: Point, test: Point, end: Point) -> bool {
    if start == end {
        return test == start;
    }
    let delta = end - start;
    let length = delta.length();
    let from_start = test - start;
    let along = delta.dot(from_start) / length;
    if along >= 0 && along <= length {
        let aside = delta.perpendicular_left().dot(from_start) / length;
        if aside == 0 {
            return true;
        }
    }
    false
}

/// How segment A meets segment B.
pub fn get_intersection(
    start_a: Point,
    end_a: Point,
    start_b: Point,
    end_b: Point,
) -> Intersection {
    let o1 = orientation(start_a, end_a, start_b);
    let o2 = orientation(start_a, end_a, end_b);
    let o3 = orientation(start_b, end_b, start_a);
    let o4 = orientation(start_b, end_b, end_a);

    // An end of one lying on the other.
    if o1 == 0 && on_segment(start_a, start_b, end_a) {
        return Intersection::Colinear;
    }
    if o2 == 0 && on_segment(start_a, end_b, end_a) {
        return Intersection::Colinear;
    }
    if o3 == 0 && on_segment(start_b, start_a, end_b) {
        return Intersection::Colinear;
    }
    if o4 == 0 && on_segment(start_b, end_a, end_b) {
        return Intersection::Colinear;
    }

    if o1 != o2 && o3 != o4 {
        return Intersection::Intersect;
    }
    Intersection::None
}

/// Whether two segments meet at all.
pub fn do_intersect(start_a: Point, end_a: Point, start_b: Point, end_b: Point) -> bool {
    get_intersection(start_a, end_a, start_b, end_b) != Intersection::None
}

/// Where the lines through two segments cross, truncated to whole numbers; None when they are
/// parallel.
pub fn calc_intersection(a1: Point, a2: Point, b1: Point, b2: Point) -> Option<Point> {
    let num = (a1.y - b1.y) as i128 * (b2.x - b1.x) as i128
        - (a1.x - b1.x) as i128 * (b2.y - b1.y) as i128;
    let den = (a2.x - a1.x) as i128 * (b2.y - b1.y) as i128
        - (a2.y - a1.y) as i128 * (b2.x - b1.x) as i128;
    if den.abs() < 1 {
        return None;
    }
    // `as` cannot overflow here: the crossing lies between coordinates that fit in an i64.
    Some(Point::new(
        a1.x + ((a2.x - a1.x) as i128 * num / den) as i64,
        a1.y + ((a2.y - a1.y) as i128 * num / den) as i64,
    ))
}

/// Whether the rectangle around an edge, grown by one unit, touches the rectangle around a
/// segment. Only a quick refusal before the exact tests: it never changes their answer.
fn edge_may_touch(edge_start: Point, edge_end: Point, start: Point, end: Point) -> bool {
    edge_start.x.min(edge_end.x) - 1 <= start.x.max(end.x)
        && edge_start.x.max(edge_end.x) + 1 >= start.x.min(end.x)
        && edge_start.y.min(edge_end.y) - 1 <= start.y.max(end.y)
        && edge_start.y.max(edge_end.y) + 1 >= start.y.min(end.y)
}

/// The edges of `polygon` as `(index of the edge's first corner, its first corner, its second)`.
fn edges(polygon: &[Point]) -> impl Iterator<Item = (usize, Point, Point)> + '_ {
    let count = polygon.len();
    (0..count).map(move |i| (i, polygon[i], polygon[(i + 1) % count]))
}

/// Every place the segment from `start` to `end` meets an edge of `polygon`, as the index of
/// the edge's first corner and the meeting point, in edge order. An end of the segment that
/// lies on an edge is reported as that end.
pub fn find_crossing_points(polygon: &[Point], start: Point, end: Point) -> Vec<(usize, Point)> {
    let mut crossings = Vec::new();
    for (i, edge_start, edge_end) in edges(polygon) {
        if !edge_may_touch(edge_start, edge_end, start, end) {
            continue;
        }
        if on_segment(edge_start, start, edge_end) {
            crossings.push((i, start));
        } else if on_segment(edge_start, end, edge_end) {
            crossings.push((i, end));
        } else if do_intersect(start, end, edge_start, edge_end) {
            if let Some(position) = calc_intersection(start, end, edge_start, edge_end) {
                crossings.push((i, position));
            }
        }
    }
    crossings
}

/// How the segment from `start` to `end` meets `polygon`: crossing an edge, only touching
/// (sharing a corner or running along an edge), or not at all.
pub fn find_intersection(polygon: &[Point], start: Point, end: Point) -> Intersection {
    let mut best = Intersection::None;
    for (_, edge_start, edge_end) in edges(polygon) {
        if !edge_may_touch(edge_start, edge_end, start, end) {
            continue;
        }
        // A segment that shares a corner with an edge cannot be crossing that edge.
        if start == edge_start || start == edge_end || end == edge_start || end == edge_end {
            best = Intersection::Colinear;
        } else {
            match get_intersection(start, end, edge_start, edge_end) {
                Intersection::Intersect => return Intersection::Intersect,
                Intersection::Colinear => best = Intersection::Colinear,
                Intersection::None => {}
            }
        }
    }
    best
}

/// Whether `test` lies on an edge of `polygon`, within one unit.
pub fn touching_edge(polygon: &[Point], test: Point) -> bool {
    edges(polygon).any(|(_, edge_start, edge_end)| {
        edge_may_touch(edge_start, edge_end, test, test) && on_segment(edge_start, test, edge_end)
    })
}

/// Whether a point is inside a polygon: 0 outside, 1 inside, -1 exactly on its boundary. The
/// crossing-number test of Hormann and Agathos, as the Clipper library applies it.
pub fn point_in_polygon(point: Point, polygon: &[Point]) -> i32 {
    let count = polygon.len();
    if count < 3 {
        return 0;
    }
    let mut result = 0;
    let mut ip = polygon[0];
    for i in 1..=count {
        let next = if i == count { polygon[0] } else { polygon[i] };
        if next.y == point.y
            && (next.x == point.x || (ip.y == point.y && ((next.x > point.x) == (ip.x < point.x))))
        {
            return -1;
        }
        if (ip.y < point.y) != (next.y < point.y) {
            let crosses = |ip: Point, next: Point| -> Option<bool> {
                let d = (ip.x - point.x) as f64 * (next.y - point.y) as f64
                    - (next.x - point.x) as f64 * (ip.y - point.y) as f64;
                if d == 0.0 {
                    None
                } else {
                    Some((d > 0.0) == (next.y > ip.y))
                }
            };
            if ip.x >= point.x {
                if next.x > point.x {
                    result = 1 - result;
                } else {
                    match crosses(ip, next) {
                        None => return -1,
                        Some(true) => result = 1 - result,
                        Some(false) => {}
                    }
                }
            } else if next.x > point.x {
                match crosses(ip, next) {
                    None => return -1,
                    Some(true) => result = 1 - result,
                    Some(false) => {}
                }
            }
        }
        ip = next;
    }
    result
}

/// As [`point_in_polygon`], and a point that is one of the polygon's corners is on its boundary.
pub fn point_is_inside(polygon: &[Point], test: Point) -> i32 {
    if polygon.contains(&test) {
        return -1;
    }
    // Far outside the polygon's rectangle there is nothing to count.
    let bounds = polygon_bounds(polygon);
    if test.x < bounds.min_x
        || test.x > bounds.max_x
        || test.y < bounds.min_y
        || test.y > bounds.max_y
    {
        return 0;
    }
    point_in_polygon(test, polygon)
}
