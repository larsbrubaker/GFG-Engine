//! The shortest route across a [`NavMesh`]: an any-angle search after Polyanya (Cui, Harabor
//! and Grastien, "Compromise-free Pathfinding on a Navigation Mesh", IJCAI 2017). The route is
//! the truly shortest one through the walkable region, bending only at corners of its outline.
//!
//! A search node is a root (the start, or an outline corner the route bends at) looking through
//! an interval of a polygon edge into the polygon beyond. The interval is kept as two rays from
//! the root, each through a whole-number point (the root is one too): every interval end is
//! where such a ray meets an edge, so every decision (is this corner in view, does this edge
//! show through the interval) is an orientation test on whole numbers, exact in 128 bits, and
//! the same on every machine. Only distances are `f64`, each the square root of an exact whole
//! number, summed in route order; the heuristic (the distance through the interval, with the
//! goal mirrored across it when it lies on the root's side) is `f64` too, computed the same way
//! every time.
//!
//! Expanding a node: the goal, if it is in the polygon and in view, ends a candidate route;
//! every outline corner of the polygon in view where a shortest route could turn becomes a new
//! root; every far edge with a polygon beyond, where it shows through the interval, becomes a
//! node with the same root. A route turns only round an obstacle: at a corner whose walkable
//! side is wider than a straight line, arriving on a line that does not run on into the
//! obstacle, and going on between that line carried past the corner and the outline edge on the
//! obstacle's side (`nav_turn`). A shortest route is taut, bending only so, so no shortest
//! route is lost; the decision is whole-number orientation tests on the corner, its two outline
//! neighbours and the root it came from. A new root looks out from its fan (the polygons round
//! its corner joined by the edges they share there) only within that view, clipped to each
//! polygon's angle at the corner so the polygon's far edges are looked through as from an
//! interval. Where two obstacles touch at a point the corner has a fan on each side, and a
//! route never passes from one to the other (a body cannot pass through a point), which is also
//! how `nav_mesh` divides the region into parts. The start looks out from every
//! polygon of its part it stands in or on the edge of, so a start on an edge or a corner needs
//! nothing special. Each fan keeps the shortest distance it has been reached by, and nodes from
//! a root that has since been reached more cheaply are dropped. That stays safe with views that
//! depend on the way in: were a shortest route to go on from the corner where the cheaper
//! arrival's view does not reach, the cheaper arrival followed by the same going-on would be a
//! route no longer, so shortest too, so taut, so inside that view after all. Rooting at every
//! corner in view, looking every way (`find_route_rooting_everywhere`), finds the same lengths
//! by many more nodes; a test holds the two together. The open list orders by
//! estimated length, then by the order nodes were made: ties are explicit.
//!
//! A goal outside the mesh or in a part the start cannot reach is replaced by the reachable
//! point nearest it, and the result says so. Whether it can be reached is known before any node
//! is made, from the parts the two stand in; `MeshSearch::reaches` answers that alone, with one
//! difference: a mesh whose polygons do not join as their parts say makes the search fail
//! (`SearchError::NoRoute`) where `reaches` still answers that the goal can be reached. A start
//! or goal further out than `nav_triangulate::LARGEST_COORDINATE` is refused, which keeps every
//! product in 128 bits. Points are located by the mesh's grid of its polygons
//! (`NavMesh::polygons_containing`), which answers as walking every polygon in order would.
//!
//! Sheets (`nav_mesh`'s, walk surfaces over one another in plan) change nothing in the search
//! itself: it moves across a seam as across any shared edge, a fan joins the polygons round one
//! plan point across seams as well, and whether a fan's corner is on the outline is the fan's.
//! Distances and the heuristic are in plan, still a lower bound where sheets overlap, and a route's
//! length is its plan length. The start and goal are each a point on a sheet: the start looks out
//! from its sheet's polygons, and the goal ends a route only in a polygon of its own sheet. Each
//! node remembers the node it was made from, so the polygons a leg passed through, and the seams
//! it crossed, are read back once the route is found (`legs`).
//!
//! The fans and turns a search needs (`SearchSetup`) are worked out from the mesh alone and kept
//! by the mesh, made on its first search (`NavMesh::search_setup`): the first route after a mesh
//! is built or re-cut pays for them, later ones do not, and since they depend on nothing but the
//! mesh every route is the same whichever search made them.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::nav_mesh::{cross, NavMesh, Sheet};
use crate::nav_triangulate::LARGEST_COORDINATE;
use crate::nav_turn::{fan_turns, Turn};
use crate::point::Point;

mod legs;

/// A route across the mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshRoute {
    /// The start, each corner the route bends at, and its end, each with the sheet it stands
    /// on; where a leg crosses a seam, the point where it crosses (the whole-number point nearest
    /// it) with the sheet it goes on onto. Each stretch lies on the sheet of its first point, so
    /// a route that changes sheet at a bend on a seam's end lists that point twice, once for each
    /// sheet.
    pub points: Vec<(Point, Sheet)>,
    /// Its length in plan, in units: the length of the line through its bends, as on one plan
    /// (the points added at seams lie on it, to within the rounding to whole numbers).
    pub length: f64,
    /// Whether it ends at the goal asked for; when not, it ends at the reachable point nearest
    /// the goal.
    pub goal_reached: bool,
    /// How many search nodes were made finding it: a measure of the search's work.
    pub nodes: usize,
    /// How many of those nodes were new roots: corners a route was tried bending at.
    pub roots: usize,
}

/// Why no route could be planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// The start is not inside any polygon of the mesh.
    StartOutsideMesh(Point),
    /// A start or goal further from the origin than any mesh reaches
    /// ([`crate::nav_triangulate::LARGEST_COORDINATE`]).
    OutOfRange(Point),
    /// The search ran out of nodes before reaching an end it had found reachable: a fault in
    /// the mesh (its polygons do not join as their regions say).
    NoRoute(Point, Point),
}

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SearchError::StartOutsideMesh(p) => {
                write!(
                    f,
                    "the start ({}, {}) is not on the walkable region",
                    p.x, p.y
                )
            }
            SearchError::OutOfRange(p) => {
                write!(
                    f,
                    "({}, {}) is further out than any walkable region reaches",
                    p.x, p.y
                )
            }
            SearchError::NoRoute(a, b) => write!(
                f,
                "no route was found from ({}, {}) to ({}, {}) inside one region",
                a.x, a.y, b.x, b.y
            ),
        }
    }
}

impl std::error::Error for SearchError {}

pub(crate) fn distance(a: Point, b: Point) -> f64 {
    let (dx, dy) = ((b.x - a.x) as i128, (b.y - a.y) as i128);
    ((dx * dx + dy * dy) as f64).sqrt()
}

fn distance_f(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dx * dx + dy * dy).sqrt()
}

fn as_f(p: Point) -> (f64, f64) {
    (p.x as f64, p.y as f64)
}

/// Where the ray from `root` through `through` meets the line through `a` and `b`.
fn ray_meets(root: Point, through: Point, a: Point, b: Point) -> (f64, f64) {
    let (ux, uy) = ((through.x - root.x) as i128, (through.y - root.y) as i128);
    let (ex, ey) = ((b.x - a.x) as i128, (b.y - a.y) as i128);
    let (rx, ry) = ((root.x - a.x) as i128, (root.y - a.y) as i128);
    let denominator = ux * ey - uy * ex;
    if denominator == 0 {
        return as_f(through);
    }
    let t = (ux * ry - uy * rx) as f64 / denominator as f64;
    (
        a.x as f64 + (b.x - a.x) as f64 * t,
        a.y as f64 + (b.y - a.y) as f64 * t,
    )
}

#[derive(Clone, Copy, Debug)]
enum NodeKind {
    /// Look out from `root` into every polygon around it.
    Root,
    /// Look from `root` into `polygon` through its edge `edge`, between the rays through
    /// `left` and `right`.
    Interval {
        polygon: usize,
        edge: usize,
        left: Point,
        right: Point,
    },
    /// The route reaches the goal from `root`, seen in `polygon`.
    Goal { polygon: usize },
}

#[derive(Clone, Copy, Debug)]
struct Node {
    root: usize,
    kind: NodeKind,
    /// The node whose expansion made this one (None for those the start's made): the polygons a
    /// leg passed through are read back along it (`legs`).
    from: Option<usize>,
}

/// One root a route can bend at: its point, how far the route to it is, which root it came
/// from, the fan of polygons round a corner it looks out from and the rays `(left, right)` it
/// looks between ([`Turn::view`]; None for the start, which looks every way).
#[derive(Clone, Copy, Debug)]
struct RootRecord {
    point: Point,
    /// The sheet of the polygon it was found in (the start's own sheet for the start).
    sheet: Sheet,
    g: f64,
    parent: Option<usize>,
    fan: Option<usize>,
    view: Option<(Point, Point)>,
    /// The polygon it was found in and the node whose expansion found it (None for the start).
    found: Option<(usize, Option<usize>)>,
}

struct Open {
    f: f64,
    sequence: u64,
    node: usize,
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    // The heap pops the greatest: the smallest estimate, then the earliest made.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .total_cmp(&self.f)
            .then(other.sequence.cmp(&self.sequence))
    }
}

/// Plans shortest routes across one mesh.
#[derive(Clone, Debug)]
pub struct MeshSearch<'a> {
    mesh: &'a NavMesh,
    setup: &'a SearchSetup,
}

/// What a search across one mesh is set up with, worked out from the mesh alone: the mesh keeps
/// it, made on its first search (`NavMesh::search_setup`), so later routes do not work it out
/// again. Being a function of the mesh alone, keeping it changes no route.
#[derive(Clone, Debug)]
pub(crate) struct SearchSetup {
    /// The fans: each a run of polygons round one vertex joined by the edges they share there,
    /// in order. Where obstacles touch at a point, the vertex has a fan on each side.
    fans: Vec<Vec<usize>>,
    /// For each polygon, the fan each of its corners belongs to.
    fan_of: Vec<Vec<usize>>,
    /// For each fan, whether its corner lies on the region's outline, where a route may bend.
    is_corner: Vec<bool>,
    /// For each fan, where a route can bend round its corner: the corner and the outline's two
    /// neighbouring vertices, the one after it and the one before it, when the walkable side
    /// between them is wider than a straight line. None where no shortest route turns.
    turns: Vec<Option<Turn>>,
}

fn find_set(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

struct Search<'s, 'a> {
    search: &'s MeshSearch<'a>,
    goal: Point,
    goal_sheet: Sheet,
    /// The node being expanded, which every node pushed now is made from.
    expanding: Option<usize>,
    roots: Vec<RootRecord>,
    nodes: Vec<Node>,
    open: BinaryHeap<Open>,
    sequence: u64,
    best_at_fan: Vec<f64>,
    /// Root at every outline corner in view, each looking out over its whole fan: the search
    /// before roots were narrowed to where a route turns, kept to check that narrowing against.
    every_corner: bool,
}

impl SearchSetup {
    /// What a search across `mesh` needs: its fans and the corners a route can turn at.
    pub(crate) fn new(mesh: &NavMesh) -> SearchSetup {
        // One slot per corner of each polygon; slots for the same plan point on either side of
        // an edge the polygons share (on one sheet or across a seam) are joined into one fan.
        let mut first_slot = Vec::with_capacity(mesh.polygons().len());
        let mut slots = 0;
        for polygon in mesh.polygons() {
            first_slot.push(slots);
            slots += polygon.corners.len();
        }
        let mut parent: Vec<usize> = (0..slots).collect();
        let mut on_outline = vec![false; slots];
        let vertices = mesh.vertices();
        for (index, polygon) in mesh.polygons().iter().enumerate() {
            let n = polygon.corners.len();
            for i in 0..n {
                let Some(other) = polygon.neighbours[i] else {
                    on_outline[first_slot[index] + i] = true;
                    on_outline[first_slot[index] + (i + 1) % n] = true;
                    continue;
                };
                let theirs = &mesh.polygons()[other].corners;
                for k in [i, (i + 1) % n] {
                    let at = vertices[polygon.corners[k]];
                    if let Some(j) = theirs.iter().position(|&c| vertices[c] == at) {
                        let (a, b) = (
                            find_set(&mut parent, first_slot[index] + k),
                            find_set(&mut parent, first_slot[other] + j),
                        );
                        parent[a.max(b)] = a.min(b);
                    }
                }
            }
        }
        let mut fan_of_set = vec![usize::MAX; slots];
        let mut fans: Vec<Vec<usize>> = Vec::new();
        let mut is_corner: Vec<bool> = Vec::new();
        let mut fan_of = Vec::with_capacity(mesh.polygons().len());
        for (index, polygon) in mesh.polygons().iter().enumerate() {
            let mut corners = Vec::with_capacity(polygon.corners.len());
            for k in 0..polygon.corners.len() {
                let set = find_set(&mut parent, first_slot[index] + k);
                if fan_of_set[set] == usize::MAX {
                    fan_of_set[set] = fans.len();
                    fans.push(Vec::new());
                    is_corner.push(false);
                }
                is_corner[fan_of_set[set]] |= on_outline[first_slot[index] + k];
                fans[fan_of_set[set]].push(index);
                corners.push(fan_of_set[set]);
            }
            fan_of.push(corners);
        }
        let turns = fan_turns(mesh, &fans, &fan_of);
        SearchSetup {
            fans,
            fan_of,
            is_corner,
            turns,
        }
    }
}

impl<'a> MeshSearch<'a> {
    /// A search across `mesh`, with the setup the mesh keeps: made on the mesh's first search
    /// (about half a millisecond on a large level), then kept for every later one.
    pub fn new(mesh: &'a NavMesh) -> MeshSearch<'a> {
        MeshSearch {
            mesh,
            setup: mesh.search_setup(),
        }
    }

    pub fn mesh(&self) -> &NavMesh {
        self.mesh
    }

    fn corner(&self, polygon: usize, i: usize) -> Point {
        let corners = &self.mesh.polygons()[polygon].corners;
        self.mesh.vertices()[corners[i % corners.len()]]
    }

    /// The part of a corner's view `(left, right)` inside `polygon`, one of the polygons of the
    /// corner's fan `fan`: the rays bounding both the view and the polygon's angle at the corner,
    /// or None where they do not meet. Each is at most half a turn (the polygon's exactly half
    /// where the corner lies on a straight side of it), so their overlap is one angle, and inside
    /// it the polygon's far edges are looked through as from an interval: `look` counts a far
    /// edge's end exactly behind the corner on a ray's line as half a turn round, inside an angle
    /// of half a turn.
    fn clip(
        &self,
        polygon: usize,
        fan: usize,
        (left, right): (Point, Point),
    ) -> Option<(Point, Point)> {
        let k = self.setup.fan_of[polygon].iter().position(|&f| f == fan)?;
        let (at, after, before) = (
            self.corner(polygon, k),
            self.corner(polygon, k + 1),
            self.corner(polygon, k + self.mesh.polygons()[polygon].corners.len() - 1),
        );
        // Whether the ray through `x` lies in the angle counter-clockwise from the ray through
        // `r` to the ray through `l`, at most half a turn, edges included. An angle of one ray
        // (a route carried straight on along a wall) holds only that ray, not its opposite.
        let ahead = |p: Point, q: Point| {
            (p.x - at.x) as i128 * (q.x - at.x) as i128
                + (p.y - at.y) as i128 * (q.y - at.y) as i128
                > 0
        };
        let within = |x: Point, r: Point, l: Point| {
            cross(at, r, x) >= 0
                && cross(at, x, l) >= 0
                && (cross(at, r, l) != 0 || !ahead(r, l) || ahead(r, x))
        };
        let clipped_right = if within(after, right, left) {
            after
        } else if within(right, after, before) {
            right
        } else {
            return None;
        };
        let clipped_left = if within(before, right, left) {
            before
        } else if within(left, after, before) {
            left
        } else {
            return None;
        };
        Some((clipped_left, clipped_right))
    }

    /// Whether `point` is inside `polygon` or on its edge.
    fn contains(&self, polygon: usize, point: Point) -> bool {
        self.mesh.contains(polygon, point)
    }

    /// Every polygon of `sheet` that `point` is inside or on the edge of, in order
    /// ([`NavMesh::polygons_containing`]).
    pub fn polygons_containing(&self, point: Point, sheet: Sheet) -> Vec<usize> {
        self.mesh.polygons_containing(point, sheet)
    }

    /// The point of `region`'s polygons nearest `target` ([`NavMesh::nearest_point_in_region`]).
    pub fn nearest_point_in_region(
        &self,
        region: usize,
        target: (Point, Sheet),
    ) -> Option<(Point, Sheet)> {
        self.mesh.nearest_point_in_region(region, target)
    }

    /// Whether a route from `start` reaches `goal` on `mesh`: `find_route(start, goal)`'s
    /// `goal_reached`, answered from the parts of the region the two stand in (`region` of
    /// `NavPolygon`) without searching, refused as `find_route` refuses. The one answer it does
    /// not reproduce is a faulty mesh's: where the search runs out of nodes on a goal its part
    /// holds (`SearchError::NoRoute`), this says the goal can be reached. What asks only whether
    /// a place can be reached (the level checks) asks this: a search across a large mesh makes
    /// many thousands of nodes.
    pub fn reaches(
        mesh: &NavMesh,
        start: (Point, Sheet),
        goal: (Point, Sheet),
    ) -> Result<bool, SearchError> {
        Ok(start_part(mesh, start, goal)?.2)
    }

    /// The shortest route in plan from `start` to `goal`, each a point on a sheet, or to the
    /// reachable point nearest `goal` when `goal` cannot be reached.
    pub fn find_route(
        &self,
        start: (Point, Sheet),
        goal: (Point, Sheet),
    ) -> Result<MeshRoute, SearchError> {
        self.route(start, goal, false)
    }

    /// [`MeshSearch::find_route`] rooting at every outline corner in view, each root looking out
    /// over its whole fan: the same length of route by many more nodes. Not for play: a test
    /// holds `find_route`'s narrower rooting to it.
    #[doc(hidden)]
    pub fn find_route_rooting_everywhere(
        &self,
        start: (Point, Sheet),
        goal: (Point, Sheet),
    ) -> Result<MeshRoute, SearchError> {
        self.route(start, goal, true)
    }

    fn route(
        &self,
        start: (Point, Sheet),
        goal: (Point, Sheet),
        every_corner: bool,
    ) -> Result<MeshRoute, SearchError> {
        let (start_polygons, region, reachable) = start_part(self.mesh, start, goal)?;
        let end = if reachable {
            goal
        } else {
            self.nearest_point_in_region(region, goal).unwrap_or(start)
        };
        let mut search = Search {
            search: self,
            goal: end.0,
            goal_sheet: end.1,
            expanding: None,
            roots: vec![RootRecord {
                point: start.0,
                sheet: start.1,
                g: 0.0,
                parent: None,
                fan: None,
                view: None,
                found: None,
            }],
            nodes: Vec::new(),
            open: BinaryHeap::new(),
            sequence: 0,
            best_at_fan: vec![f64::INFINITY; self.setup.fans.len()],
            every_corner,
        };
        let goal_node = search
            .run(&start_polygons)
            .ok_or(SearchError::NoRoute(start.0, end.0))?;
        let (points, length) = search.route_points(goal_node);
        Ok(MeshRoute {
            points,
            length,
            goal_reached: reachable,
            nodes: search.nodes.len(),
            roots: search.roots.len() - 1,
        })
    }
}

/// The polygons `start` stands in, the part of the region they belong to, and whether `goal`
/// stands in that part too: where `find_route` begins, and all `reaches` asks. Refused for a
/// point out of range or a start outside the mesh.
fn start_part(
    mesh: &NavMesh,
    start: (Point, Sheet),
    goal: (Point, Sheet),
) -> Result<(Vec<usize>, usize, bool), SearchError> {
    for (point, _) in [start, goal] {
        if point.x.unsigned_abs() >= LARGEST_COORDINATE as u64
            || point.y.unsigned_abs() >= LARGEST_COORDINATE as u64
        {
            return Err(SearchError::OutOfRange(point));
        }
    }
    let mut start_polygons = mesh.polygons_containing(start.0, start.1);
    let Some(&first) = start_polygons.first() else {
        return Err(SearchError::StartOutsideMesh(start.0));
    };
    let region = mesh.polygons()[first].region;
    // A start exactly where two parts touch at a point stands in the first part only.
    start_polygons.retain(|&p| mesh.polygons()[p].region == region);
    // A start on a seam (a ramp's foot) stands on the far side too: rooted only on its own
    // sheet, the seam it lies on would be an edge seen end on, and nothing across it seen.
    let across: Vec<usize> = start_polygons
        .iter()
        .flat_map(|&p| mesh.polygons()[p].neighbours.iter().flatten().copied())
        .filter(|&q| mesh.polygons()[q].sheet != start.1 && mesh.contains(q, start.0))
        .collect();
    start_polygons.extend(across);
    start_polygons.sort_unstable();
    start_polygons.dedup();
    let reachable = mesh
        .polygons_containing(goal.0, goal.1)
        .iter()
        .any(|&p| mesh.polygons()[p].region == region);
    Ok((start_polygons, region, reachable))
}

impl Search<'_, '_> {
    fn push(&mut self, root: usize, kind: NodeKind, f: f64) {
        self.nodes.push(Node {
            root,
            kind,
            from: self.expanding,
        });
        self.open.push(Open {
            f,
            sequence: self.sequence,
            node: self.nodes.len() - 1,
        });
        self.sequence += 1;
    }

    /// The goal, seen from `root` in `polygon`, when `polygon` lies on the goal's sheet.
    fn push_goal(&mut self, root: usize, polygon: usize) {
        if self.search.mesh.polygons()[polygon].sheet != self.goal_sheet {
            return;
        }
        let g = self.roots[root].g + distance(self.roots[root].point, self.goal);
        self.push(root, NodeKind::Goal { polygon }, g);
    }

    /// A new root at corner `corner` of `polygon`, reached from `parent`, when no route has
    /// reached that corner's fan as cheaply.
    fn push_root(&mut self, parent: usize, polygon: usize, corner: usize) {
        let point = self.search.corner(polygon, corner);
        let fan = self.search.setup.fan_of[polygon][corner];
        let view = if self.every_corner {
            None
        } else {
            let from = self.roots[parent].point;
            let Some(view) = self.search.setup.turns[fan].and_then(|t| t.view(from)) else {
                return;
            };
            Some(view)
        };
        let g = self.roots[parent].g + distance(self.roots[parent].point, point);
        if g >= self.best_at_fan[fan] {
            return;
        }
        self.best_at_fan[fan] = g;
        self.roots.push(RootRecord {
            point,
            sheet: self.search.mesh.polygons()[polygon].sheet,
            g,
            parent: Some(parent),
            fan: Some(fan),
            view,
            found: Some((polygon, self.expanding)),
        });
        let root = self.roots.len() - 1;
        self.push(root, NodeKind::Root, g + distance(point, self.goal));
    }

    fn stale(&self, root: usize) -> bool {
        let record = self.roots[root];
        record.fan.is_some_and(|f| self.best_at_fan[f] < record.g)
    }

    /// Searches from the start, standing in `start_polygons`: the goal node that ends the
    /// shortest route, or None when none does.
    fn run(&mut self, start_polygons: &[usize]) -> Option<usize> {
        self.expand_root(0, start_polygons);
        while let Some(open) = self.open.pop() {
            let node = self.nodes[open.node];
            if self.stale(node.root) {
                continue;
            }
            self.expanding = Some(open.node);
            match node.kind {
                NodeKind::Goal { .. } => return Some(open.node),
                NodeKind::Root => {
                    // Only the fan the route arrived in (a walker cannot pass through the point
                    // where two obstacles touch), and only where the route turns round its
                    // obstacle.
                    let record = self.roots[node.root];
                    let search = self.search;
                    let Some(fan) = record.fan else {
                        continue;
                    };
                    match record.view {
                        Some(view) => {
                            for &polygon in &search.setup.fans[fan] {
                                if let Some((left, right)) = search.clip(polygon, fan, view) {
                                    self.look(node.root, polygon, None, left, right);
                                }
                            }
                        }
                        None => self.expand_root(node.root, &search.setup.fans[fan]),
                    }
                }
                NodeKind::Interval {
                    polygon,
                    edge,
                    left,
                    right,
                } => {
                    self.look(node.root, polygon, Some(edge), left, right);
                }
            }
        }
        None
    }

    /// Looking out from a root standing in (or on the edge of) each of `polygons`.
    fn expand_root(&mut self, root: usize, polygons: &[usize]) {
        let point = self.roots[root].point;
        for &polygon in polygons {
            if self.search.contains(polygon, self.goal) {
                self.push_goal(root, polygon);
            }
            let n = self.search.mesh.polygons()[polygon].corners.len();
            for i in 0..n {
                let vertex = self.search.mesh.polygons()[polygon].corners[i];
                let fan = self.search.setup.fan_of[polygon][i];
                if self.search.setup.is_corner[fan] && self.search.mesh.vertices()[vertex] != point
                {
                    self.push_root(root, polygon, i);
                }
            }
            for i in 0..n {
                let (right, left) = (
                    self.search.corner(polygon, i),
                    self.search.corner(polygon, i + 1),
                );
                if cross(right, left, point) > 0 {
                    self.push_through(root, polygon, i, left, right);
                }
            }
        }
    }

    /// The node looking from `root` across edge `i` of `polygon` into the polygon beyond,
    /// between the rays through `left` and `right`, if there is a polygon beyond.
    fn push_through(&mut self, root: usize, polygon: usize, i: usize, left: Point, right: Point) {
        let mesh = self.search.mesh;
        let Some(beyond) = mesh.polygons()[polygon].neighbours[i] else {
            return;
        };
        let (edge_right, edge_left) = (
            self.search.corner(polygon, i),
            self.search.corner(polygon, i + 1),
        );
        let corners = &mesh.polygons()[beyond].corners;
        let n = corners.len();
        let Some(edge) = (0..n).find(|&k| {
            mesh.vertices()[corners[k]] == edge_left
                && mesh.vertices()[corners[(k + 1) % n]] == edge_right
        }) else {
            return;
        };
        let point = self.roots[root].point;
        let f =
            self.roots[root].g + self.through_estimate(point, edge_left, edge_right, left, right);
        self.push(
            root,
            NodeKind::Interval {
                polygon: beyond,
                edge,
                left,
                right,
            },
            f,
        );
    }

    /// The length of the shortest line from `root` to the goal through the interval of the
    /// edge `a`-`b` between the rays through `left` and `right`: never more than any route's.
    fn through_estimate(&self, root: Point, a: Point, b: Point, left: Point, right: Point) -> f64 {
        let l = ray_meets(root, left, a, b);
        let r = ray_meets(root, right, a, b);
        let (rootf, mut goal) = (as_f(root), as_f(self.goal));
        // A goal on the root's side of the edge is mirrored across it.
        let side = |p: (f64, f64)| {
            (b.x - a.x) as f64 * (p.1 - a.y as f64) - (b.y - a.y) as f64 * (p.0 - a.x as f64)
        };
        if side(goal) * side(rootf) > 0.0 {
            let (ex, ey) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
            let t = ((goal.0 - a.x as f64) * ex + (goal.1 - a.y as f64) * ey) / (ex * ex + ey * ey);
            let foot = (a.x as f64 + ex * t, a.y as f64 + ey * t);
            goal = (2.0 * foot.0 - goal.0, 2.0 * foot.1 - goal.1);
        }
        let turn = |o: (f64, f64), p: (f64, f64), q: (f64, f64)| {
            (p.0 - o.0) * (q.1 - o.1) - (p.1 - o.1) * (q.0 - o.0)
        };
        // Left of the left ray, right of the right ray, or between them.
        if turn(rootf, l, goal) > 0.0 {
            distance_f(rootf, l) + distance_f(l, goal)
        } else if turn(rootf, r, goal) < 0.0 {
            distance_f(rootf, r) + distance_f(r, goal)
        } else {
            distance_f(rootf, goal)
        }
    }

    /// Looking from `root` into `polygon` between the rays through `left` and `right`: through
    /// its edge `edge` from an interval, or from a corner of it when `edge` is None.
    fn look(
        &mut self,
        root: usize,
        polygon: usize,
        edge: Option<usize>,
        left: Point,
        right: Point,
    ) {
        let point = self.roots[root].point;
        // Along a ray, ahead of the root (not exactly behind it).
        let ahead = |ray: Point, p: Point| {
            (ray.x - point.x) as i128 * (p.x - point.x) as i128
                + (ray.y - point.y) as i128 * (p.y - point.y) as i128
                >= 0
        };
        // A view of one ray (a route carried straight on along a wall) sees only ahead.
        let one_ray = cross(point, right, left) == 0 && ahead(right, left);
        let in_view = |p: Point| {
            cross(point, left, p) <= 0
                && cross(point, right, p) >= 0
                && (!one_ray || ahead(right, p))
        };
        // Strictly counter-clockwise of the right ray, within half a turn, and strictly
        // clockwise of the left: a point exactly behind the root on a ray's line is half a turn
        // round, which a view of half a turn (from a corner where a polygon runs straight on)
        // reaches.
        let past_right = |p: Point| {
            let side = cross(point, right, p);
            side > 0 || (side == 0 && !ahead(right, p))
        };
        let before_left = |p: Point| {
            let side = cross(point, left, p);
            side < 0 || (side == 0 && !ahead(left, p))
        };
        if self.search.contains(polygon, self.goal) && in_view(self.goal) {
            self.push_goal(root, polygon);
        }
        let n = self.search.mesh.polygons()[polygon].corners.len();
        for i in 0..n {
            let vertex = self.search.mesh.polygons()[polygon].corners[i];
            let at = self.search.mesh.vertices()[vertex];
            let fan = self.search.setup.fan_of[polygon][i];
            if self.search.setup.is_corner[fan] && at != point && in_view(at) {
                self.push_root(root, polygon, i);
            }
        }
        for i in 0..n {
            // The edge looked through, and (from a corner) the two edges meeting there, which
            // face neither way.
            if Some(i) == edge {
                continue;
            }
            let (edge_right, edge_left) = (
                self.search.corner(polygon, i),
                self.search.corner(polygon, i + 1),
            );
            if cross(edge_right, edge_left, point) <= 0
                || !past_right(edge_left)
                || !before_left(edge_right)
            {
                continue;
            }
            let new_left = if cross(point, left, edge_left) <= 0 {
                edge_left
            } else {
                left
            };
            let new_right = if cross(point, right, edge_right) >= 0 {
                edge_right
            } else {
                right
            };
            self.push_through(root, polygon, i, new_left, new_right);
        }
    }
}
