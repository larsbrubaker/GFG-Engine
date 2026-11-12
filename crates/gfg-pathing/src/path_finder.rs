//! The path finder: given the outlines of a region (outer boundaries and the holes in them), it
//! answers "how do I get from here to there without leaving the region?". A straight line is
//! the answer when one fits; otherwise the route runs along the outlines, found by a search of
//! the waypoint `network` in `pathing_data`, and is then straightened, eased away from the
//! outlines and tidied.
//!
//! This is the `PathFinder` Lars Brubaker wrote for MatterSlice, where the region is the inside
//! of a printed part and the route is a nozzle's travel move. The steps and their order are
//! his; `network`'s header notes the one place the search differs.

use crate::clean::{clean_closed_polygon, clean_polygons};
use crate::network::{NodeId, PathStatus};
use crate::pathing_data::PathingData;
use crate::point::{Point, Polygon, Rect};
use crate::polygons::{self, InsideState, PolyPoint};
use crate::segments::Intersection;
use crate::winding::fix_winding;

/// The distance map is drawn at this fraction of the inset to the pixel.
const DISTANCE_MAP_DIVISOR: i64 = 4;

/// A point this close to the outlines (in units) still counts as on the route's side of them
/// when a finished route is checked.
const VALID_POINT_SLACK: i64 = 200;

/// A route segment longer than this is refused when a route is checked: it can only be a mistake.
const LONGEST_SEGMENT: i64 = 1_000_000;

/// Routes through one set of outlines.
#[derive(Clone, Debug)]
pub struct PathFinder {
    is_simple_convex: bool,
    inset_amount: i64,
    outline_data: Option<PathingData>,
}

/// Which way the outline turns at `current`: positive for left, negative for right, zero for
/// straight on. Whole-number arithmetic, so the answer is the same on every machine; a corner
/// that doubles straight back counts as a turn.
fn turn_direction(prev: Point, current: Point, next: Point) -> i32 {
    if prev == current || current == next || next == prev {
        return 0;
    }
    let (ax, ay) = ((current.x - prev.x) as i128, (current.y - prev.y) as i128);
    let (bx, by) = ((next.x - current.x) as i128, (next.y - current.y) as i128);
    let cross = ax * by - ay * bx;
    if cross != 0 {
        return if cross > 0 { 1 } else { -1 };
    }
    if ax * bx + ay * by < 0 {
        1
    } else {
        0
    }
}

/// Whether a single outline turns the same way at every corner: a convex shape with no holes,
/// inside which every straight line is a route.
fn is_convex(polygon: &[Point]) -> bool {
    let count = polygon.len();
    let (mut left, mut right) = (false, false);
    for i in 0..count {
        let prev = polygon[(i + count - 1) % count];
        let next = polygon[(i + 1) % count];
        match turn_direction(prev, polygon[i], next) {
            d if d > 0 => left = true,
            d if d < 0 => right = true,
            _ => {}
        }
    }
    !(left && right)
}

impl PathFinder {
    /// A path finder for the region `outline_polygons` bound.
    ///
    /// - `avoid_inset`: how far routes should keep from the outlines where there is room, in
    ///   units; 0 lets them run along the outlines.
    /// - `stay_inside_bounds`: a rectangle added to the outlines, for routing around shapes
    ///   inside an area rather than inside a shape.
    /// - `use_distance_map`: build the picture of the region that speeds up inside tests and
    ///   is what lets routes be eased away from the outlines.
    pub fn new(
        outline_polygons: &[Polygon],
        avoid_inset: i64,
        stay_inside_bounds: Option<Rect>,
        use_distance_map: bool,
    ) -> PathFinder {
        let mut finder = PathFinder {
            is_simple_convex: false,
            inset_amount: avoid_inset,
            outline_data: None,
        };
        if outline_polygons.is_empty() {
            return finder;
        }
        // One convex outline and nothing else: every straight line inside it is a route. With
        // bounds added the outline is a thing to walk around, not a region to stay in, and has
        // to be planned around however simple it is. (The original took this shortcut with
        // bounds too, and so walked straight through a lone convex obstacle.)
        if outline_polygons.len() == 1 && stay_inside_bounds.is_none() {
            finder.is_simple_convex = is_convex(&outline_polygons[0]);
        }

        let mut outside = fix_winding(outline_polygons);
        outside = clean_polygons(&outside, (avoid_inset / 60) as f64);
        if let Some(bounds) = stay_inside_bounds {
            outside.push(bounds.to_polygon());
            outside = fix_winding(&outside);
        }
        // Outlines that cleaned away to nothing are no part of the region.
        outside.retain(|polygon| !polygon.is_empty());

        let units_per_pixel = (avoid_inset / DISTANCE_MAP_DIVISOR).abs() as f64;
        finder.outline_data = Some(PathingData::new(outside, units_per_pixel, use_distance_map));
        finder
    }

    /// Whether the region is one convex outline with no holes, so every route is a straight
    /// line and nothing is planned.
    pub fn is_simple_convex(&self) -> bool {
        self.is_simple_convex
    }

    pub fn inset_amount(&self) -> i64 {
        self.inset_amount
    }

    /// The outlines as the finder routes through them, and what it built on them. None when it
    /// was given no outlines.
    pub fn outline_data(&self) -> Option<&PathingData> {
        self.outline_data.as_ref()
    }

    fn find_node_dist(&self) -> i64 {
        self.inset_amount / 100
    }

    /// Whether a point is inside the region.
    pub fn point_is_inside_boundary(&self, point: Point) -> bool {
        self.outline_data
            .as_ref()
            .is_some_and(|data| data.point_is_inside(point) == InsideState::Inside)
    }

    /// Where a point outside the region lands when moved the shortest way onto its outlines;
    /// None when it is inside already (or there are no outlines).
    pub fn move_point_inside_boundary(&self, test_position: Point) -> Option<Point> {
        let data = self.outline_data.as_ref()?;
        if self.point_is_inside_boundary(test_position) {
            return None;
        }
        data.move_point_inside_boundary(test_position)
            .map(|found| found.position)
    }

    /// Finds a route from `start` to `end` that stays inside the region.
    ///
    /// `Some(route)` is a usable answer: the points to travel through, `start` and `end`
    /// included, or an empty route when the straight line from `start` to `end` already stays
    /// inside (or the two are too close for a detour to matter). `None` means there are no
    /// outlines to route through.
    ///
    /// With `optimize_path`, corners of the route that can be cut straight across are removed.
    pub fn create_path_inside_boundary(
        &mut self,
        start: Point,
        end: Point,
        optimize_path: bool,
    ) -> Option<Polygon> {
        self.create_path_and_reach(start, end, optimize_path)
            .map(|(path, _)| path)
    }

    /// As [`PathFinder::create_path_inside_boundary`], and whether the route reaches `end`
    /// without leaving the region. It is false when the two points are in parts of the region
    /// that do not connect; the route is then the straight line between them, as the original
    /// gives it, for a caller that would rather cross than not arrive. A caller that must stay
    /// inside reads the flag.
    pub fn create_path_and_reach(
        &mut self,
        start: Point,
        end: Point,
        optimize_path: bool,
    ) -> Option<(Polygon, bool)> {
        if self.is_simple_convex {
            return Some((Polygon::new(), true));
        }
        let (path, reached) = self.calculate_path(start, end)?;
        Some((self.finish_path(start, end, optimize_path, path), reached))
    }

    /// Makes the next request's answer independent of the requests before it: the straight
    /// links earlier requests proved between corners are forgotten (`network`'s
    /// `forget_requests`). A caller that needs the same answer to the same question whenever
    /// it is asked, as a simulation that can be saved and replayed does, calls this first.
    pub fn forget_requests(&mut self) {
        if let Some(data) = &mut self.outline_data {
            data.waypoints.forget_requests();
        }
    }

    /// The steps after the search: straighten, ease away from the outlines, tidy.
    fn finish_path(
        &self,
        start: Point,
        end: Point,
        optimize_path: bool,
        mut path: Polygon,
    ) -> Polygon {
        if optimize_path {
            self.optimize_path_points(&mut path);
        }
        if path.is_empty() {
            if (start - end).length() > self.inset_amount * 3 {
                path.push(start);
                path.push(end);
            } else {
                return path;
            }
        }
        self.cut_into_small_segments(&mut path);
        self.move_points_inside_if_possible(&mut path);
        let mut path = clean_closed_polygon(&path, (self.inset_amount / 2) as f64);
        remove_u_turn_segments(start, end, &mut path);
        path
    }

    /// Whether every segment of a route stays inside the region, give or take the slack a
    /// route is allowed at the outlines. The segments that touch `start` or `end` are not
    /// checked: those two points may themselves be outside.
    pub fn all_path_segments_are_inside_outlines(
        &self,
        path: &[Point],
        start_point: Point,
        end_point: Point,
    ) -> bool {
        let Some(data) = &self.outline_data else {
            return true;
        };
        for pair in path.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if start != start_point
                && start != end_point
                && end != end_point
                && end != start_point
                && (end - start).length() > 0
            {
                let along = end - start;
                let valid = self.valid_point(data, start + along / 4)
                    && self.valid_point(data, start + along / 2)
                    && self.valid_point(data, start + along * 3 / 4)
                    && self.valid_point(data, start + along / 10)
                    && self.valid_point(data, start + along * 9 / 10)
                    && (start - end).length() <= LONGEST_SEGMENT;
                if !valid {
                    return false;
                }
            }
        }
        true
    }

    fn valid_point(&self, data: &PathingData, position: Point) -> bool {
        let moved_dist = data
            .move_point_inside_boundary(position)
            .map_or(0, |moved| (position - moved.position).length());
        polygons::touching_edge(data.polygons(), position)
            || data.point_is_inside(position) != InsideState::Outside
            || moved_dist <= VALID_POINT_SLACK
    }

    /// The route along the waypoint network, before any tidying, and whether it reaches the
    /// end inside the region. The route is empty when the straight line will do, and also
    /// when the search found no way (the flag tells the two apart). None when there are no
    /// outlines.
    fn calculate_path(&mut self, start: Point, end: Point) -> Option<(Polygon, bool)> {
        let find_node_dist = self.find_node_dist();
        let data = self.outline_data.as_mut()?;
        if data.polygons().is_empty() {
            return None;
        }
        let mut path = Polygon::new();

        // Neither end needs moving and nothing is in the way.
        if polygons::find_intersection(data.polygons(), start, end) == Intersection::None
            && data.point_is_inside((start + end) / 2) == InsideState::Inside
        {
            return Some((path, true));
        }

        data.waypoints.clear_temporary();

        // A node for each end, moved onto the outlines when it is outside them.
        let (mut last_added, start_plan) = way_point_inside(data, start, find_node_dist);
        let (last_to_add, end_plan) = way_point_inside(data, end, find_node_dist);

        let start_to_end_sqrd = (end - start).length_squared();
        let move_start_sqrd = (data.waypoints.position(start_plan)
            - data.waypoints.position(last_added))
        .length_squared();
        let move_end_sqrd = (data.waypoints.position(end_plan)
            - data.waypoints.position(last_to_add))
        .length_squared();
        // Both ends had to move further than the whole trip is long: go straight.
        if start_to_end_sqrd < move_start_sqrd && start_to_end_sqrd < move_end_sqrd {
            return Some((path, true));
        }

        let from = data.waypoints.position(last_added);
        let to = data.waypoints.position(last_to_add);
        let mut crossings = polygons::find_crossing_points(data.polygons(), from, to);
        if crossings.is_empty() {
            return Some((path, true));
        }
        sort_along(&mut crossings, from, to);

        // Join the crossings up in the order the straight line meets them.
        for crossing in polygons::skip_same(&crossings) {
            let crossing_node = match data.waypoints.find_node(crossing.position, find_node_dist) {
                Some(node) => node,
                None => {
                    let node = data.waypoints.add_temporary_node(crossing.position);
                    hook_up_to_edge(data, node, crossing.poly_index, crossing.point_index);
                    node
                }
            };
            if last_added != crossing_node
                && (segment_is_all_inside(data, last_added, crossing_node)
                    || data.waypoints.link_count(last_added) == 0)
            {
                data.waypoints.add_link(last_added, crossing_node);
            } else if data.waypoints.link_count(crossing_node) == 0 {
                hook_up_to_edge(
                    data,
                    crossing_node,
                    crossing.poly_index,
                    crossing.point_index,
                );
            }
            last_added = crossing_node;
        }

        if last_added != last_to_add {
            let middle =
                (data.waypoints.position(last_added) + data.waypoints.position(last_to_add)) / 2;
            if data.point_is_inside(middle) == InsideState::Inside
                || data.waypoints.link_count(last_to_add) == 0
            {
                data.waypoints.add_link(last_added, last_to_add);
            }
        }

        let found = data.waypoints.find_path(start_plan, end_plan);
        let reached = found.status != PathStatus::DestinationUnreachable;
        let mut last_position: Option<Point> = None;
        for node in found.nodes {
            let position = data.waypoints.position(node);
            if last_position != Some(position) {
                path.push(position);
            }
            last_position = Some(position);
        }
        Some((path, reached))
    }

    /// Makes every segment of the route at most the inset long, so each piece can be eased
    /// away from the outlines on its own. Only when there is a distance map to ease by.
    fn cut_into_small_segments(&self, path: &mut Polygon) {
        let cut_length = self.inset_amount;
        let has_map = self
            .outline_data
            .as_ref()
            .is_some_and(|data| data.distance_map().is_some());
        if !has_map || path.len() < 2 || cut_length <= 0 {
            return;
        }
        let start_index = if self.point_is_inside_boundary(path[0]) {
            0
        } else {
            1
        };
        let cut_length_squared = cut_length * cut_length;
        let mut i = start_index;
        while i + 2 <= path.len() {
            let (segment_start, segment_end) = (path[i], path[i + 1]);
            let along = segment_end - segment_start;
            if along.length_squared() > cut_length_squared {
                let steps = along.length() / cut_length;
                for cut in 1..steps {
                    path.insert(i + 1, segment_start + along * cut / steps);
                    i += 1;
                }
            }
            i += 1;
        }
    }

    /// Eases each point of the route away from the outlines by the inset, where the distance
    /// map shows there is room. The last point is left where it is.
    fn move_points_inside_if_possible(&self, path: &mut Polygon) {
        let Some(data) = &self.outline_data else {
            return;
        };
        if data.distance_map().is_none() || path.len() <= 1 || self.inset_amount <= 0 {
            return;
        }
        for i in 0..path.len() - 1 {
            let (moved, position) = data.move_point_away_from_edge(path[i], self.inset_amount);
            if moved {
                path[i] = position;
            }
        }
    }

    /// Removes every point of the route whose neighbours can see one another: the straight
    /// line between them crosses no outline and its middle is inside. Repeats until nothing
    /// more can go.
    fn optimize_path_points(&self, path: &mut Polygon) {
        let Some(data) = &self.outline_data else {
            return;
        };
        loop {
            let mut removed_something = false;
            // The indices to try are fixed before the pass, from the far end back, so a
            // removal does not shift the ones still to be tried.
            let test_points: Vec<usize> = (1..path.len().saturating_sub(1)).rev().collect();
            for test_index in test_points {
                if test_index + 1 >= path.len() {
                    continue;
                }
                let start_position = path[test_index - 1];
                let end_position = path[test_index + 1];
                let crossing_an_edge =
                    polygons::find_crossing_points(data.polygons(), start_position, end_position)
                        .iter()
                        .any(|c| c.position != start_position && c.position != end_position);
                if !crossing_an_edge
                    && data.point_is_inside((start_position + end_position) / 2)
                        == InsideState::Inside
                {
                    path.remove(test_index);
                    removed_something = true;
                }
            }
            if !removed_something {
                break;
            }
        }
    }
}

/// Orders crossings by how far along the line from `start` to `end` they lie. Crossings the
/// same whole distance along keep the order they were found in.
fn sort_along(crossings: &mut [PolyPoint], start: Point, end: Point) {
    let direction = end - start;
    let length = direction.length();
    if length > 0 {
        crossings.sort_by_key(|crossing| direction.dot(crossing.position - start) / length);
    }
}

/// Links a node that lies on an outline's edge to the nodes at the two ends of that edge.
fn hook_up_to_edge(data: &mut PathingData, node: NodeId, poly_index: usize, point_index: usize) {
    let polygon = &data.polygons()[poly_index];
    let count = polygon.len();
    if count == 0 {
        return;
    }
    let (first, second) = (
        polygon[point_index % count],
        polygon[(point_index + 1) % count],
    );
    for corner in [first, second] {
        if let Some(corner_node) = data.waypoints.find_node(corner, 0) {
            data.waypoints.add_link(node, corner_node);
        }
    }
}

/// The node a route should set out from (or arrive at) for a position, and the node at the
/// position itself. They are the same node when the position is inside the region. When it is
/// outside, the first is the node where the position lands on the outlines and the second is a
/// node at the position, linked to the first so the route begins (or ends) by crossing over.
fn way_point_inside(
    data: &mut PathingData,
    position: Point,
    find_node_dist: i64,
) -> (NodeId, NodeId) {
    let Some(found) = data.move_point_inside_boundary(position) else {
        // Already inside.
        let node = match data.waypoints.find_node(position, find_node_dist) {
            Some(existing) => existing,
            None => data.waypoints.add_temporary_node(position),
        };
        return (node, node);
    };

    if position == found.position {
        // On the outline exactly.
        let node = match data.waypoints.find_node(position, find_node_dist) {
            Some(existing) => existing,
            None => {
                let node = data.waypoints.add_temporary_node(position);
                hook_up_to_edge(data, node, found.poly_index, found.point_index);
                node
            }
        };
        return (node, node);
    }

    // Outside: join the position to where it lands on the nearest edge.
    let landing = data.waypoints.find_node(found.position, find_node_dist);
    let at_position = data.waypoints.add_temporary_node(position);
    let landing = match landing {
        Some(existing) => existing,
        None => {
            let node = data.waypoints.add_temporary_node(found.position);
            hook_up_to_edge(data, node, found.poly_index, found.point_index);
            node
        }
    };
    data.waypoints.add_link(landing, at_position);
    (landing, at_position)
}

/// Whether the straight line between two nodes stays inside the region: its middle, and with a
/// distance map (where the test is cheap) its quarter points as well.
fn segment_is_all_inside(data: &PathingData, a: NodeId, b: NodeId) -> bool {
    let (from, to) = (data.waypoints.position(a), data.waypoints.position(b));
    let inside = |point: Point| data.point_is_inside(point) == InsideState::Inside;
    if data.distance_map().is_none() {
        inside((from + to) / 2)
    } else {
        inside((from + to) / 2)
            && inside(from + (to - from) / 4)
            && inside(from + (to - from) * 3 / 4)
    }
}

/// Removes every out-and-back from a route: a point from which the route returns to where it
/// just was.
fn remove_u_turn_segments(start_in: Point, end_in: Point, path: &mut Polygon) {
    if path.len() <= 1 {
        return;
    }
    let mut start_point = start_in;
    let mut i: usize = 0;
    while i + 1 < path.len() {
        let test_point = path[i];
        let end_point = if i + 2 < path.len() {
            path[i + 1]
        } else {
            end_in
        };
        if end_point == start_point {
            // The point, and the return to where the route already was.
            path.remove(i);
            path.remove(i);
            // Look again from the same place, without stepping back past the start.
            if i == 0 {
                continue;
            }
            i -= 1;
        } else {
            start_point = test_point;
        }
        i += 1;
    }
}
