//! A found route read back from the search into points on sheets. The route's bends come from
//! the roots, as on one plan; its sheets come from the polygons each leg passed through, read
//! back along the nodes that made one another (`Node::from`): an interval node entered its
//! polygon across one edge from the polygon beyond it, and where those two lie on different
//! sheets the leg crossed a seam there. The crossing is put in the route, with the sheet it goes
//! on onto, as the whole-number point nearest where the leg meets the seam that the polygon on
//! that sheet holds (on a slanting seam the nearest whole numbers may lie on the other side of
//! it, off that sheet); a leg that leaves
//! a bend on a sheet other than the one it reached the bend on (a bend at a seam's end) lists the
//! bend again with the sheet it leaves on.
//!
//! The bends are tidied as a route on one plan always was: a repeated point is dropped, and so
//! is a bend the route passes straight through (a corner of the mesh on a straight outline, such
//! as where a tile line cuts it), so a route is the same whatever cuts the mesh was built in. The
//! length is measured over those bends alone, in plan; the points added at seams lie on that
//! line but for their rounding, and change no length. On one sheet no point is added, so the
//! route is exactly the one-plan route.

use super::{cross, distance, NodeKind, Search};
use crate::nav_mesh::{NavMesh, Sheet};
use crate::point::Point;

/// Where the leg from `a` to `b` crosses the edge from `e0` to `e1` into `polygon`, as a
/// whole-number point `polygon` holds, so the point is on the sheet it is listed with: of the
/// four whole-number points round the exact crossing, the nearest the polygon holds, else the
/// nearer end of the edge (a corner of the polygon). Ties go to the lower point. A leg running
/// along the edge's line crosses it where it starts, at `a`.
fn crossing(
    mesh: &NavMesh,
    polygon: usize,
    (a, b): (Point, Point),
    (e0, e1): (Point, Point),
) -> Point {
    let (s0, s1) = (cross(a, b, e0), cross(a, b, e1));
    let (mut num, mut den) = (s0, s0 - s1);
    // The crossing as whole numbers over a common positive denominator.
    let (x, y, den) = if den == 0 {
        (a.x as i128, a.y as i128, 1)
    } else {
        if den < 0 {
            (num, den) = (-num, -den);
        }
        let at = |from: i64, to: i64| from as i128 * den + (to as i128 - from as i128) * num;
        (at(e0.x, e1.x), at(e0.y, e1.y), den)
    };
    // How far a whole number lies from the crossing on one axis, in units: an exact remainder
    // divided once, so the same on every machine.
    let off = |whole: i64, exact: i128| (whole as i128 * den - exact) as f64 / den as f64;
    let distance2 = |p: Point| {
        let (dx, dy) = (off(p.x, x), off(p.y, y));
        dx * dx + dy * dy
    };
    let nearer = |p: &Point, q: &Point| distance2(*p).total_cmp(&distance2(*q)).then(p.cmp(q));
    let (fx, fy) = (x.div_euclid(den) as i64, y.div_euclid(den) as i64);
    [(0, 0), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .map(|(i, j)| Point::new(fx + i, fy + j))
        .filter(|&p| mesh.contains(polygon, p))
        .min_by(nearer)
        .unwrap_or_else(|| if nearer(&e1, &e0).is_lt() { e1 } else { e0 })
}

/// One stretch of a route between two bends: the sheet it leaves its first bend on, the seams it
/// crosses on the way (each crossing with the sheet beyond), and the bend it ends at.
struct Leg {
    first_sheet: Sheet,
    crossings: Vec<(Point, Sheet)>,
    end: (Point, Sheet),
}

impl Search<'_, '_> {
    /// The route ending at goal node `goal_node`, as points on sheets, and its length in plan
    /// (see the header).
    pub(super) fn route_points(&self, goal_node: usize) -> (Vec<(Point, Sheet)>, f64) {
        let mesh = self.search.mesh;
        let sheet_of = |polygon: usize| mesh.polygons()[polygon].sheet;
        let NodeKind::Goal { polygon } = self.nodes[goal_node].kind else {
            return (Vec::new(), 0.0);
        };
        // The legs from the goal back to the start.
        let mut legs = Vec::new();
        let mut end = (self.goal, self.goal_sheet);
        let mut root = self.nodes[goal_node].root;
        let (mut last_polygon, mut from) = (polygon, self.nodes[goal_node].from);
        loop {
            let start = self.roots[root].point;
            let mut crossings = Vec::new();
            let mut current = last_polygon;
            while let Some(node) = from {
                let NodeKind::Interval { polygon, edge, .. } = self.nodes[node].kind else {
                    break;
                };
                let Some(previous) = mesh.polygons()[polygon].neighbours[edge] else {
                    break;
                };
                if sheet_of(previous) != sheet_of(polygon) {
                    let (e0, e1) = (
                        self.search.corner(polygon, edge),
                        self.search.corner(polygon, edge + 1),
                    );
                    let at = crossing(mesh, polygon, (start, end.0), (e0, e1));
                    crossings.push((at, sheet_of(polygon)));
                }
                current = previous;
                from = self.nodes[node].from;
            }
            crossings.reverse();
            legs.push(Leg {
                first_sheet: sheet_of(current),
                crossings,
                end,
            });
            let record = self.roots[root];
            let (Some((polygon, found_by)), Some(parent)) = (record.found, record.parent) else {
                break;
            };
            end = (record.point, record.sheet);
            (last_polygon, from, root) = (polygon, found_by, parent);
        }
        legs.reverse();

        // Every point in order, with whether it is a bend.
        let mut events = vec![(self.roots[0].point, self.roots[0].sheet, true)];
        for leg in legs {
            let (at, sheet, _) = events[events.len() - 1];
            if leg.first_sheet != sheet {
                events.push((at, leg.first_sheet, false));
            }
            events.extend(leg.crossings.into_iter().map(|(p, s)| (p, s, false)));
            events.push((leg.end.0, leg.end.1, true));
        }

        // The bends kept: repeats dropped, then those passed straight through.
        let mut kept: Vec<usize> = Vec::new();
        for (i, &(point, _, bend)) in events.iter().enumerate() {
            if bend && kept.last().is_none_or(|&k| events[k].0 != point) {
                kept.push(i);
            }
        }
        let mut k = 1;
        while k + 1 < kept.len() {
            let (a, b, c) = (
                events[kept[k - 1]].0,
                events[kept[k]].0,
                events[kept[k + 1]].0,
            );
            let ahead = (b.x as i128 - a.x as i128) * (c.x as i128 - b.x as i128)
                + (b.y as i128 - a.y as i128) * (c.y as i128 - b.y as i128);
            if cross(a, b, c) == 0 && ahead > 0 {
                kept.remove(k);
            } else {
                k += 1;
            }
        }
        let length = kept
            .windows(2)
            .map(|w| distance(events[w[0]].0, events[w[1]].0))
            .sum();

        // The points: kept bends and seam points, and a dropped bend only where the sheet
        // changes at it.
        let mut points: Vec<(Point, Sheet)> = Vec::new();
        let mut next_kept = kept.iter().peekable();
        for (i, &(point, sheet, bend)) in events.iter().enumerate() {
            let is_kept = next_kept.next_if(|&&k| k == i).is_some();
            let changes_sheet = points.last().is_some_and(|&(_, s)| s != sheet);
            if (!bend || is_kept || changes_sheet) && points.last() != Some(&(point, sheet)) {
                points.push((point, sheet));
            }
        }
        (points, length)
    }
}
