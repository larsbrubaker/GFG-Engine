//! Tidying polygons and paths: dropping corners that sit on top of their neighbours or on the
//! straight line between them. The path finder cleans the outlines it is given before planning
//! through them (`clean_polygons`), and cleans each route it returns (`clean_closed_polygon`).
//!
//! `clean_polygon` follows the Clipper library's `CleanPolygon` as MatterSlice changed it: a run
//! of nearly-collinear corners is only collapsed while every corner in it stays within the
//! tolerance of the line from the run's start to its end, so a finely tessellated curve is not
//! flattened one small step at a time.

use crate::point::{Point, Polygon};

/// The default tolerance: about the square root of two, so a corner within one unit of its
/// neighbour in both x and y is dropped.
pub const DEFAULT_CLEAN_DISTANCE: f64 = 1.415;

fn distance_from_line_sqrd(point: Point, line1: Point, line2: Point) -> f64 {
    let a = (line1.y - line2.y) as f64;
    let b = (line2.x - line1.x) as f64;
    let c = a * line1.x as f64 + b * line1.y as f64;
    let c = a * point.x as f64 + b * point.y as f64 - c;
    (c * c) / (a * a + b * b)
}

/// Whether three points are within `dist_sqrd` (a squared distance) of lying on one line. The
/// point that is between the other two is the one measured, which is the accurate way round.
pub fn slopes_near_collinear(pt1: Point, pt2: Point, pt3: Point, dist_sqrd: f64) -> bool {
    let delta_x = pt1.x as f64 - pt2.x as f64;
    let delta_y = pt1.y as f64 - pt2.y as f64;
    if delta_x.abs() > delta_y.abs() {
        if (pt1.x > pt2.x) == (pt1.x < pt3.x) {
            distance_from_line_sqrd(pt1, pt2, pt3) < dist_sqrd
        } else if (pt2.x > pt1.x) == (pt2.x < pt3.x) {
            distance_from_line_sqrd(pt2, pt1, pt3) < dist_sqrd
        } else {
            distance_from_line_sqrd(pt3, pt1, pt2) < dist_sqrd
        }
    } else if (pt1.y > pt2.y) == (pt1.y < pt3.y) {
        distance_from_line_sqrd(pt1, pt2, pt3) < dist_sqrd
    } else if (pt2.y > pt1.y) == (pt2.y < pt3.y) {
        distance_from_line_sqrd(pt2, pt1, pt3) < dist_sqrd
    } else {
        distance_from_line_sqrd(pt3, pt1, pt2) < dist_sqrd
    }
}

fn points_are_close(pt1: Point, pt2: Point, dist_sqrd: f64) -> bool {
    let dx = pt1.x as f64 - pt2.x as f64;
    let dy = pt1.y as f64 - pt2.y as f64;
    dx * dx + dy * dy <= dist_sqrd
}

/// The corners of a polygon as a ring that corners can be taken out of.
struct Ring {
    points: Vec<Point>,
    next: Vec<usize>,
    prev: Vec<usize>,
    /// Set once a corner has been looked at and kept by the first pass.
    kept: Vec<bool>,
}

impl Ring {
    fn new(polygon: &[Point]) -> Ring {
        let count = polygon.len();
        Ring {
            points: polygon.to_vec(),
            next: (0..count).map(|i| (i + 1) % count).collect(),
            prev: (0..count).map(|i| (i + count - 1) % count).collect(),
            kept: vec![false; count],
        }
    }

    /// Takes a corner out and returns the one before it, which is looked at again.
    fn exclude(&mut self, corner: usize) -> usize {
        let before = self.prev[corner];
        let after = self.next[corner];
        self.next[before] = after;
        self.prev[after] = before;
        self.kept[before] = false;
        before
    }
}

/// A polygon without the corners that are within `distance` of a neighbour or of the line
/// through their neighbours. A polygon left with fewer than three corners is empty.
pub fn clean_polygon(polygon: &[Point], distance: f64) -> Polygon {
    let mut count = polygon.len();
    if count == 0 {
        return Polygon::new();
    }
    let mut ring = Ring::new(polygon);
    let dist_sqrd = distance * distance;

    // First pass: corners on top of a neighbour.
    let mut current = 0;
    while !ring.kept[current] && ring.next[current] != ring.prev[current] {
        let (before, after) = (ring.prev[current], ring.next[current]);
        if points_are_close(ring.points[current], ring.points[before], dist_sqrd) {
            current = ring.exclude(current);
            count -= 1;
        } else if points_are_close(ring.points[before], ring.points[after], dist_sqrd) {
            ring.exclude(after);
            current = ring.exclude(current);
            count -= 2;
        } else {
            ring.kept[current] = true;
            current = after;
        }
    }

    // Second pass: runs of corners in line. A run grows only while every corner in it is in
    // line with the run's two ends, and the corners to drop are collected first and dropped
    // together, so one drop cannot make the next corner look in line when it was not.
    let mut remove: Vec<usize> = Vec::new();
    let loop_start = current;
    let mut first = true;
    while (first || current != loop_start) && ring.next[current] != ring.prev[current] {
        let (before, after) = (ring.prev[current], ring.next[current]);
        if slopes_near_collinear(
            ring.points[before],
            ring.points[current],
            ring.points[after],
            dist_sqrd,
        ) {
            let start = before;
            let first_check = current;
            let mut current_check = first_check;
            let mut end_check = after;
            let mut found_end = false;
            while !found_end && end_check != start {
                while current_check != end_check && (first || current_check != loop_start) {
                    let collinear = slopes_near_collinear(
                        ring.points[start],
                        ring.points[current_check],
                        ring.points[end_check],
                        dist_sqrd,
                    );
                    if collinear && end_check != loop_start {
                        if !remove.contains(&current_check) {
                            remove.push(current_check);
                        }
                        current_check = ring.next[current_check];
                    } else {
                        found_end = true;
                        break;
                    }
                }
                if !found_end {
                    current_check = first_check;
                    end_check = ring.next[end_check];
                }
            }
            current = end_check;
        } else {
            current = after;
        }
        first = false;
    }

    for corner in remove {
        current = ring.exclude(corner);
        count -= 1;
    }

    if count < 3 {
        return Polygon::new();
    }
    let mut result = Polygon::with_capacity(count);
    for _ in 0..count {
        result.push(ring.points[current]);
        current = ring.next[current];
    }
    result
}

/// [`clean_polygon`] over each polygon. Polygons that clean away to nothing stay in the list,
/// empty, so indices still match the input.
pub fn clean_polygons(polygons: &[Polygon], distance: f64) -> Vec<Polygon> {
    polygons
        .iter()
        .map(|polygon| clean_polygon(polygon, distance))
        .collect()
}

/// A route without the points that lie within `distance` of the straight line between the
/// points either side of them. Unlike [`clean_polygon`] the ends are never dropped: this is for
/// a route from one place to another, not a closed outline, despite the name it kept.
pub fn clean_closed_polygon(path: &[Point], distance: f64) -> Polygon {
    if path.is_empty() {
        return Polygon::new();
    }
    let dist_sqrd = distance * distance;
    let mut remove = vec![false; path.len()];

    let mut start_index = 0;
    while start_index + 2 < path.len() {
        let start = path[start_index];
        // Gather every point after this one that is in line with it.
        for end_index in start_index + 2..path.len() {
            let end = path[end_index];
            let all_between_collinear = (start_index + 1..end_index)
                .all(|test_index| slopes_near_collinear(start, path[test_index], end, dist_sqrd));
            if all_between_collinear {
                for flag in &mut remove[start_index + 1..end_index] {
                    *flag = true;
                }
            } else {
                // Carry on from the point before the one that broke the line.
                start_index = end_index - 2;
                break;
            }
        }
        start_index += 1;
    }

    path.iter()
        .zip(&remove)
        .filter(|(_, removed)| !**removed)
        .map(|(point, _)| *point)
        .collect()
}
