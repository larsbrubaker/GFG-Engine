//! Where a shortest route across the mesh can turn (`nav_search`'s rooting rule): a corner of
//! the outline whose walkable side is wider than a straight line, reached on a line that does not
//! run on into the obstacle, going on between that line carried past the corner and the outline
//! edge on the obstacle's side. Found once per fan when the search is set up, and asked of every
//! corner the search sees; every decision is a whole-number orientation test, exact in 128 bits.

use crate::nav_mesh::NavMesh;
use crate::point::Point;

/// A corner a route can bend round: the walkable side runs counter-clockwise from the outline
/// edge towards `after` to the outline edge towards `before`, more than half a turn, and the
/// obstacle fills the rest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Turn {
    corner: Point,
    after: Point,
    before: Point,
}

impl Turn {
    /// Where a shortest route arriving straight from `from` can go on from here, as the rays
    /// `(left, right)` from the corner (the counter-clockwise one first): between the line it
    /// arrived on, carried on past the corner, and the outline edge on the obstacle's side, so the
    /// route bends round the obstacle. None when that line runs on into the obstacle: the route
    /// came only to stop at the corner. Both rays pass through whole-number points (the line on
    /// through `2 corner - from`), so the view is an interval like any other.
    pub(crate) fn view(&self, from: Point) -> Option<(Point, Point)> {
        let v = self.corner;
        let d = ((v.x - from.x) as i128, (v.y - from.y) as i128);
        let b = ((self.before.x - v.x) as i128, (self.before.y - v.y) as i128);
        let a = ((self.after.x - v.x) as i128, (self.after.y - v.y) as i128);
        if b.0 * d.1 - b.1 * d.0 > 0 && d.0 * a.1 - d.1 * a.0 > 0 {
            return None;
        }
        let on = Point::new(2 * v.x - from.x, 2 * v.y - from.y);
        // Counter-clockwise from the edge out, the line on comes within half a turn (before the
        // line back): the route turns right, between the edge out and the line on. Otherwise it
        // turns left, between the line on and the edge in.
        let (turn, ahead) = (a.0 * d.1 - a.1 * d.0, a.0 * d.0 + a.1 * d.1);
        if turn > 0 || (turn == 0 && ahead > 0) {
            Some((on, self.after))
        } else {
            Some((self.before, on))
        }
    }
}

/// For each fan, its [`Turn`]: found from the fan's two outline edges at its corner, the one
/// leaving it (with the walkable side on its left) and the one arriving at it. A fan with no
/// outline edge (the middle of the region) or whose walkable side is no wider than a straight
/// line (a room's inside corner, a vertex along a straight wall) has none.
pub(crate) fn fan_turns(
    mesh: &NavMesh,
    fans: &[Vec<usize>],
    fan_of: &[Vec<usize>],
) -> Vec<Option<Turn>> {
    let mut after: Vec<Option<(Point, Point)>> = vec![None; fans.len()];
    let mut before: Vec<Option<Point>> = vec![None; fans.len()];
    for (polygon, corner_fans) in mesh.polygons().iter().zip(fan_of) {
        let n = polygon.corners.len();
        for (k, &fan) in corner_fans.iter().enumerate() {
            let at = |i: usize| mesh.vertices()[polygon.corners[i % n]];
            if polygon.neighbours[k].is_none() {
                after[fan] = Some((at(k), at(k + 1)));
            }
            if polygon.neighbours[(k + n - 1) % n].is_none() {
                before[fan] = Some(at(k + n - 1));
            }
        }
    }
    after
        .iter()
        .zip(&before)
        .map(|(&after, &before)| {
            let ((corner, after), before) = (after?, before?);
            let a = ((after.x - corner.x) as i128, (after.y - corner.y) as i128);
            let b = ((before.x - corner.x) as i128, (before.y - corner.y) as i128);
            let (turn, ahead) = (a.0 * b.1 - a.1 * b.0, a.0 * b.0 + a.1 * b.1);
            // Counter-clockwise from `after` to `before` is more than half a turn: `before` is
            // to the right of the edge out, or straight along it (an obstacle as thin as a line).
            let wide = turn < 0 || (turn == 0 && ahead > 0);
            wide.then_some(Turn {
                corner,
                after,
                before,
            })
        })
        .collect()
}
