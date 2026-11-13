//! The walkable region a navigation mesh is built over: where the centre of a walker of a given
//! radius may stand. The outer boundaries are shrunk by the radius and every obstacle grown by
//! it, so a route for the walker's centre is a route its whole body fits along; the region is
//! the boundaries less the union of the grown obstacles. `nav_triangulate` cuts what comes back
//! into triangles and `nav_mesh` merges those into the mesh.
//!
//! The growing squares corners off rather than rounding them. A round corner matches a walker's
//! circular body, but its arc is made with sines and cosines from the platform's maths library,
//! which may differ in the last bit between machines; a squared corner takes only additions,
//! multiplications, divisions and square roots, which IEEE 754 rounds the same everywhere, so
//! the same outlines give the same region on every machine. The square is cut across the corner
//! at exactly the radius from it, so it reaches past the round body only at the cut's ends: by
//! 0.082 of the radius at a right angle (25 mm for a 300 mm walker), at most 0.41 of it at the
//! sharpest spike. (A mitre would reach 0.41 of the radius past a right angle and close gaps a
//! walker fits through.) Every operation is a clipper2-rust call on whole numbers.
//!
//! Outlines are made counter-clockwise before they are joined: the union takes the non-zero
//! rule, under which a clockwise outline counts minus one and would cancel what it overlaps,
//! and a mirrored prop's outline comes out clockwise. A clockwise outline wholly inside a
//! counter-clockwise one is the exception: it is a hole (an open yard inside a ring of walls,
//! as a union of obstacles gives) and stays as it is.

use clipper2_rust::{
    difference_64, inflate_paths_64, union_subjects_64, EndType, FillRule, JoinType, Path64,
    Paths64, Point64,
};

use crate::nav_repair::repair_crossings;
use crate::point::{Point, Polygon, Polygons};

/// The mitre limit clipper2-rust asks for; a squared corner does not use it.
const MITER_LIMIT: f64 = 2.0;

pub(crate) fn to_paths(polygons: &[Polygon]) -> Paths64 {
    polygons
        .iter()
        .map(|polygon| -> Path64 { polygon.iter().map(|p| Point64::new(p.x, p.y)).collect() })
        .collect()
}

/// Twice the signed area, exactly: positive for a counter-clockwise outline.
fn twice_signed_area(polygon: &[Point]) -> i128 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128
        })
        .sum()
}

/// Whether `point` is inside `polygon` or on its edge, by winding number.
fn inside_or_on(polygon: &[Point], point: Point) -> bool {
    let n = polygon.len();
    let mut winding = 0;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        let turn = (b.x as i128 - a.x as i128) * (point.y as i128 - a.y as i128)
            - (b.y as i128 - a.y as i128) * (point.x as i128 - a.x as i128);
        let between = |p: i64, q: i64, v: i64| p.min(q) <= v && v <= p.max(q);
        if turn == 0 && between(a.x, b.x, point.x) && between(a.y, b.y, point.y) {
            return true;
        }
        if a.y <= point.y && b.y > point.y && turn > 0 {
            winding += 1;
        } else if a.y > point.y && b.y <= point.y && turn < 0 {
            winding -= 1;
        }
    }
    winding != 0
}

/// The outlines with every clockwise one that is not a hole turned counter-clockwise, so that
/// under the non-zero rule each solid adds. A clockwise outline lying wholly inside a
/// counter-clockwise one is a hole in it (a union's output has those: a yard inside walls) and
/// is kept; any other was given the other way round (a mirrored prop's outline) and is turned.
fn counter_clockwise(polygons: &[Polygon]) -> Paths64 {
    let solids: Vec<&Polygon> = polygons
        .iter()
        .filter(|p| twice_signed_area(p) > 0)
        .collect();
    let wound: Vec<Polygon> = polygons
        .iter()
        .map(|polygon| {
            let mut polygon = polygon.clone();
            let is_hole = || {
                solids
                    .iter()
                    .any(|solid| polygon.iter().all(|&point| inside_or_on(solid, point)))
            };
            if twice_signed_area(&polygon) < 0 && !is_hole() {
                polygon.reverse();
            }
            polygon
        })
        .collect();
    to_paths(&wound)
}

fn from_paths(paths: &Paths64) -> Polygons {
    paths
        .iter()
        .map(|path| {
            path.iter()
                .map(|p| Point::new(p.x, p.y))
                .collect::<Polygon>()
        })
        .filter(|polygon| polygon.len() >= 3)
        .collect()
}

/// Where the centre of a walker of `agent_radius` units may stand: inside `boundaries` (their
/// union shrunk by the radius) and outside every one of `obstacles` (their union grown by the
/// radius). Orientation matters under the non-zero rule, where a clockwise outline cancels what
/// it overlaps: so each clockwise outline is turned counter-clockwise first, unless it lies
/// wholly inside a counter-clockwise one, where it is a hole, and every obstacle blocks what it
/// covers. Outer loops come back counter-clockwise and holes clockwise.
/// A radius of zero or less leaves the outlines as they are. Edges clipper2-rust's rounding
/// left crossing are bent to meet instead (`nav_repair`).
pub fn walkable_region(
    boundaries: &[Polygon],
    obstacles: &[Polygon],
    agent_radius: i64,
) -> Polygons {
    let radius = agent_radius.max(0) as f64;
    let boundary = union_subjects_64(&counter_clockwise(boundaries), FillRule::NonZero);
    let blocked = union_subjects_64(&counter_clockwise(obstacles), FillRule::NonZero);
    let (boundary, blocked) = if radius > 0.0 {
        (
            inflate_paths_64(
                &boundary,
                -radius,
                JoinType::Square,
                EndType::Polygon,
                MITER_LIMIT,
                0.0,
            ),
            inflate_paths_64(
                &blocked,
                radius,
                JoinType::Square,
                EndType::Polygon,
                MITER_LIMIT,
                0.0,
            ),
        )
    } else {
        (boundary, blocked)
    };
    repair_crossings(&from_paths(&difference_64(
        &boundary,
        &blocked,
        FillRule::NonZero,
    )))
}
