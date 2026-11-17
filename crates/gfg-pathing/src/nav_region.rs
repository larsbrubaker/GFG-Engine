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
//! Every loop is taken as solid whatever its winding: each is made counter-clockwise before it is
//! joined, so a mirrored prop's outline, which comes out clockwise, blocks as any other. Open
//! ground an obstacle encloses (a yard inside a ring of walls, as one outline) is stated as a hole
//! of that obstacle (`Solid::holes`), never inferred from winding: a clockwise outline wholly
//! inside another may as well be a mirrored crate on a pond. Each solid's holes are cut from it
//! alone before the solids are joined, so a hole opens only its own obstacle, and what another
//! obstacle covers there stays blocked.
//!
//! Cut-outs (`walkable_region_cut`) are taken away after the growing, exactly as given: where
//! another surface takes over (a sheet's cut from the ground beneath), the region ends on the
//! edge the two are joined along, not a walker's radius before it.
//!
//! A raised surface's region (`region_within`) keeps its own outline exactly, unshrunk, a corner
//! lying straight along an edge included, and takes away only what stands in the way on it grown
//! by the radius: a sheet runs right up to its lips, where it meets the ground.

use clipper2_rust::{
    difference_64, inflate_paths_64, intersect_64, union_subjects_64, EndType, FillRule, JoinType,
    Path64, Paths64, Point64,
};

use crate::nav_repair::repair_crossings;
use crate::point::{Point, Polygon, Polygons};

/// The mitre limit clipper2-rust asks for; a squared corner does not use it.
const MITER_LIMIT: f64 = 2.0;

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

/// One obstacle: all of `outer` blocks but its `holes`, open ground it encloses. The winding of
/// any loop does not matter. A plain outline is a solid with no holes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Solid {
    pub outer: Polygon,
    pub holes: Vec<Polygon>,
}

impl From<Polygon> for Solid {
    fn from(outer: Polygon) -> Solid {
        Solid {
            outer,
            holes: Vec::new(),
        }
    }
}

/// `polygon` counter-clockwise, as clipper2-rust takes it.
fn counter_clockwise(polygon: &Polygon) -> Path64 {
    let path: Path64 = polygon.iter().map(|p| Point64::new(p.x, p.y)).collect();
    if twice_signed_area(polygon) < 0 {
        path.into_iter().rev().collect()
    } else {
        path
    }
}

/// What `solids` cover together under the non-zero rule: each solid's own holes cut from it, then
/// the pieces joined. Outer loops come back counter-clockwise, holes clockwise.
fn covered(solids: &[Solid]) -> Paths64 {
    let mut pieces = Paths64::new();
    for solid in solids {
        let outer = vec![counter_clockwise(&solid.outer)];
        if solid.holes.is_empty() {
            pieces.extend(outer);
            continue;
        }
        let holes: Paths64 = solid.holes.iter().map(counter_clockwise).collect();
        pieces.extend(difference_64(&outer, &holes, FillRule::NonZero));
    }
    union_subjects_64(&pieces, FillRule::NonZero)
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
/// radius). Every outline is solid whatever its winding (see the header), and a boundary's holes
/// are obstacles; [`walkable_region_of_solids`] takes obstacles that state their holes. Outer
/// loops come back counter-clockwise and holes clockwise.
pub fn walkable_region(
    boundaries: &[Polygon],
    obstacles: &[Polygon],
    agent_radius: i64,
) -> Polygons {
    let solids: Vec<Solid> = obstacles.iter().cloned().map(Solid::from).collect();
    walkable_region_of_solids(boundaries, &solids, agent_radius)
}

/// [`walkable_region`] for obstacles that may enclose open ground: each [`Solid`] blocks its
/// outer loop less its holes. A radius of zero or less leaves the outlines as they are. Edges
/// clipper2-rust's rounding left crossing are bent to meet instead (`nav_repair`).
pub fn walkable_region_of_solids(
    boundaries: &[Polygon],
    obstacles: &[Solid],
    agent_radius: i64,
) -> Polygons {
    walkable_region_cut(boundaries, obstacles, &[], agent_radius)
}

/// [`walkable_region_of_solids`] with `cut_outs` taken away as well, exactly where they lie and
/// ungrown, after the obstacles are grown: where another surface takes over from this one (a
/// sheet's cut from the ground beneath), so the region's edge there is the cut-out's own edge,
/// not a radius short of it, and a seam can join the two along it. Every loop is solid whatever
/// its winding. With none it is [`walkable_region_of_solids`] exactly.
pub fn walkable_region_cut(
    boundaries: &[Polygon],
    obstacles: &[Solid],
    cut_outs: &[Polygon],
    agent_radius: i64,
) -> Polygons {
    let radius = agent_radius.max(0) as f64;
    let boundary = union_subjects_64(
        &boundaries.iter().map(counter_clockwise).collect(),
        FillRule::NonZero,
    );
    let blocked = covered(obstacles);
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
    let blocked = if cut_outs.is_empty() {
        blocked
    } else {
        let mut taken = blocked;
        taken.extend(cut_outs.iter().map(counter_clockwise));
        union_subjects_64(&taken, FillRule::NonZero)
    };
    repair_crossings(&from_paths(&difference_64(
        &boundary,
        &blocked,
        FillRule::NonZero,
    )))
}

/// What `obstacles` cover together, each solid less its own holes, grown by `radius` units with
/// squared corners (see the header) and kept within `limit`: outer loops counter-clockwise,
/// holes clockwise, as `path_finder` takes the things to walk around. A radius of zero or less
/// grows nothing.
pub fn grown_cover(obstacles: &[Solid], radius: i64, limit: &Polygon) -> Polygons {
    let blocked = covered(obstacles);
    let grown = if radius > 0 {
        inflate_paths_64(
            &blocked,
            radius as f64,
            JoinType::Square,
            EndType::Polygon,
            MITER_LIMIT,
            0.0,
        )
    } else {
        blocked
    };
    from_paths(&intersect_64(
        &grown,
        &vec![counter_clockwise(limit)],
        FillRule::NonZero,
    ))
}

/// What of `areas` (each solid less its own holes, joined, winding as `covered` takes it) is left
/// once `obstacles` grown by `radius` units with squared corners are taken away, the areas' own
/// edges kept exactly where they are (not shrunk, unlike a boundary): a raised surface's region,
/// its outline less what stands in the way on it. Outer loops come back counter-clockwise and
/// holes clockwise, crossings repaired, as [`walkable_region_of_solids`] gives them.
pub fn region_within(areas: &[Solid], obstacles: &[Solid], radius: i64) -> Polygons {
    let within = covered(areas);
    let blocked = covered(obstacles);
    let blocked = if radius > 0 {
        inflate_paths_64(
            &blocked,
            radius as f64,
            JoinType::Square,
            EndType::Polygon,
            MITER_LIMIT,
            0.0,
        )
    } else {
        blocked
    };
    repair_crossings(&from_paths(&difference_64(
        &within,
        &blocked,
        FillRule::NonZero,
    )))
}
