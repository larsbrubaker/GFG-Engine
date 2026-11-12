//! Putting outlines into the form the path finder plans through: outer boundaries wound
//! counter-clockwise, the holes in them clockwise, and no outline crossing itself or another.
//! Callers hand in outlines however they were made; `path_finder` runs them through here first.
//!
//! The work is one polygon clipping operation, done by clipper2-rust: the outlines intersected,
//! by the even-odd rule, with a rectangle a little larger than all of them. What comes back is
//! the same region with every overlap resolved and every loop wound the right way.

use clipper2_rust::{intersect_64, union_subjects_64, FillRule, Path64, Paths64, Point64};

use crate::clean::{clean_polygons, DEFAULT_CLEAN_DISTANCE};
use crate::point::{Point, Polygon, Rect};

/// How far the clipping rectangle stands outside the outlines, so it never trims them.
const BOUNDS_MARGIN: i64 = 10;

fn to_paths(polygons: &[Polygon]) -> Paths64 {
    polygons
        .iter()
        .map(|polygon| -> Path64 { polygon.iter().map(|p| Point64::new(p.x, p.y)).collect() })
        .collect()
}

fn from_paths(paths: &Paths64) -> Vec<Polygon> {
    paths
        .iter()
        .map(|path| path.iter().map(|p| Point::new(p.x, p.y)).collect())
        .collect()
}

/// The rectangle around every point of the polygons; all zero when there are no points.
fn clipper_bounds(polygons: &[Polygon]) -> Rect {
    let mut points = polygons.iter().flatten();
    let Some(first) = points.next() else {
        return Rect::default();
    };
    let mut bounds = Rect::new(first.x, first.y, first.x, first.y);
    for point in points {
        bounds.min_x = bounds.min_x.min(point.x);
        bounds.max_x = bounds.max_x.max(point.x);
        bounds.min_y = bounds.min_y.min(point.y);
        bounds.max_y = bounds.max_y.max(point.y);
    }
    bounds
}

/// Shapes that may overlap or touch, merged into outlines that do not: what to hand the path
/// finder when the things to walk around are given one by one (a wall as a row of blocks, two
/// crates side by side). Each shape must be wound counter-clockwise; where shapes enclose a
/// space between them it comes back as a clockwise hole.
pub fn union(shapes: &[Polygon]) -> Vec<Polygon> {
    from_paths(&union_subjects_64(&to_paths(shapes), FillRule::NonZero))
}

/// The outlines cleaned, with overlaps resolved and windings set: outer boundaries
/// counter-clockwise, holes clockwise.
pub fn fix_winding(polygons: &[Polygon]) -> Vec<Polygon> {
    let cleaned = clean_polygons(polygons, DEFAULT_CLEAN_DISTANCE);
    let mut bounds = clipper_bounds(&cleaned);
    bounds.min_x -= BOUNDS_MARGIN;
    bounds.min_y -= BOUNDS_MARGIN;
    bounds.max_x += BOUNDS_MARGIN;
    bounds.max_y += BOUNDS_MARGIN;

    let subjects = to_paths(&cleaned);
    let clips = to_paths(&[bounds.to_polygon()]);
    from_paths(&intersect_64(&subjects, &clips, FillRule::EvenOdd))
}
