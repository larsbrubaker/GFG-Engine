//! The waypoint network a route is searched through: a node at every corner of the outlines,
//! linked along the outlines' edges, plus the temporary nodes and links a single route request
//! adds (its start, its end, and where the straight line between them crosses the outlines).
//! `pathing_data` owns one; `path_finder` adds the temporary parts, searches, and clears them.
//!
//! The search is A* with the straight-line distance to the goal counted double, which favours
//! heading for the goal over exploring and so finds a good route quickly rather than always
//! the shortest. Costs are single precision, as the original's are, so the same choices are
//! made. Among nodes that look equally good the one that has waited longest in the open set is
//! taken first.
//!
//! One thing differs from the original on purpose. There the open set was keyed by `x XOR y`
//! of a node's position, so two waiting nodes whose coordinates happened to XOR alike (mirror
//! images such as (100, 900) and (900, 100)) replaced one another and one was forgotten. Here
//! every node is its own entry.

use crate::point::{Point, Polygon};

/// A node's number in its network.
pub type NodeId = usize;

/// A link's number in its network.
type LinkId = usize;

#[derive(Clone, Debug)]
struct Node {
    position: Point,
    /// The links at this node, in the order they were made.
    links: Vec<LinkId>,
    cost_multiplier: f32,
    // The search's notes, reset before each search.
    distance_to_goal: f32,
    path_cost_here: f32,
    visited: bool,
    link_leading_here: Option<LinkId>,
}

#[derive(Clone, Debug)]
struct Link {
    a: NodeId,
    b: NodeId,
    distance: f32,
}

impl Link {
    fn other(&self, node: NodeId) -> NodeId {
        if self.a == node {
            self.b
        } else {
            self.a
        }
    }
}

/// How a search ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathStatus {
    DestinationUnreachable,
    FoundGoal,
    AlreadyThere,
}

/// A search's result: the nodes from start to goal when one was found.
#[derive(Clone, PartialEq, Debug)]
pub struct FoundPath {
    pub nodes: Vec<NodeId>,
    pub length: f32,
    pub status: PathStatus,
}

/// The nodes waiting to be visited. It hands back the one with the lowest estimated total, and
/// among equals the one in the earliest slot; a freed slot is reused by the next node added, most
/// recently freed first. That is the order the original's dictionary gave, so ties fall the
/// same way.
#[derive(Default)]
struct OpenSet {
    slots: Vec<Option<NodeId>>,
    free: Vec<usize>,
}

impl OpenSet {
    fn push(&mut self, node: NodeId) {
        if self.slots.contains(&Some(node)) {
            return;
        }
        match self.free.pop() {
            Some(slot) => self.slots[slot] = Some(node),
            None => self.slots.push(Some(node)),
        }
    }

    fn pop(&mut self, nodes: &[Node]) -> Option<NodeId> {
        let total = |id: NodeId| nodes[id].path_cost_here + nodes[id].distance_to_goal;
        let mut best: Option<(usize, NodeId)> = None;
        for (slot, entry) in self.slots.iter().enumerate() {
            let Some(id) = *entry else {
                continue;
            };
            if best.is_none_or(|(_, best_id)| total(best_id) > total(id)) {
                best = Some((slot, id));
            }
        }
        let (slot, id) = best?;
        self.slots[slot] = None;
        self.free.push(slot);
        Some(id)
    }
}

/// Nodes at points, joined by links, with a search between any two.
#[derive(Clone, Debug, Default)]
pub struct PathNetwork {
    nodes: Vec<Node>,
    links: Vec<Option<Link>>,
    /// Nodes from this index on are temporary: added for one route request.
    permanent_nodes: usize,
    /// Links from this index on were made by route requests, not by the outlines.
    permanent_links: usize,
}

impl PathNetwork {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn position(&self, node: NodeId) -> Point {
        self.nodes[node].position
    }

    /// How many links a node has.
    pub fn link_count(&self, node: NodeId) -> usize {
        self.nodes[node].links.len()
    }

    /// The nodes a node is linked to, in the order the links were made.
    pub fn neighbours(&self, node: NodeId) -> Vec<NodeId> {
        self.nodes[node]
            .links
            .iter()
            .filter_map(|link| self.links[*link].as_ref())
            .map(|link| link.other(node))
            .collect()
    }

    fn push_node(&mut self, position: Point) -> NodeId {
        self.nodes.push(Node {
            position,
            links: Vec::new(),
            cost_multiplier: 1.0,
            distance_to_goal: 0.0,
            path_cost_here: 0.0,
            visited: false,
            link_leading_here: None,
        });
        self.nodes.len() - 1
    }

    /// Adds a node for every corner of a polygon and links them around it. These are the
    /// network's permanent nodes: add polygons before any temporary node.
    pub fn add_polygon(&mut self, polygon: &Polygon) {
        let first = self.nodes.len();
        for point in polygon {
            self.push_node(*point);
        }
        let count = polygon.len();
        if count > 0 {
            let mut last = first + count - 1;
            for node in first..first + count {
                if self.nodes[last].position != self.nodes[node].position {
                    self.add_link(last, node);
                }
                last = node;
            }
        }
        self.permanent_nodes = self.nodes.len();
        self.permanent_links = self.links.len();
    }

    /// Adds a node for one route request. It lasts until [`PathNetwork::clear_temporary`].
    pub fn add_temporary_node(&mut self, position: Point) -> NodeId {
        self.push_node(position)
    }

    /// Links two nodes, unless they are the same node, at the same position, or linked already.
    pub fn add_link(&mut self, a: NodeId, b: NodeId) {
        if a == b || self.nodes[a].position == self.nodes[b].position {
            return;
        }
        let linked = self.nodes[b]
            .links
            .iter()
            .filter_map(|link| self.links[*link].as_ref())
            .any(|link| link.other(b) == a);
        if linked {
            return;
        }
        let distance = (self.nodes[a].position - self.nodes[b].position).length() as f32;
        let id = self.links.len();
        self.links.push(Some(Link { a, b, distance }));
        self.nodes[a].links.push(id);
        self.nodes[b].links.push(id);
    }

    /// The first node within `min_dist` of a position (exactly at it when `min_dist` is 0).
    pub fn find_node(&self, position: Point, min_dist: i64) -> Option<NodeId> {
        let limit = min_dist * min_dist;
        self.nodes
            .iter()
            .position(|node| (node.position - position).length_squared() <= limit)
    }

    /// Removes every temporary node and the links to it. Links that a route request made
    /// between two permanent nodes stay, as they do in the original: each joined two corners
    /// with a straight line that was found to lie wholly inside the outlines, which remains
    /// true and is of use to later requests.
    pub fn clear_temporary(&mut self) {
        let permanent = self.permanent_nodes;
        for id in 0..self.links.len() {
            let temporary = self.links[id]
                .as_ref()
                .is_some_and(|link| link.a >= permanent || link.b >= permanent);
            if temporary {
                if let Some(link) = self.links[id].take() {
                    for end in [link.a, link.b] {
                        self.nodes[end].links.retain(|l| *l != id);
                    }
                }
            }
        }
        self.nodes.truncate(permanent);
        // Forget the trailing emptied link slots so the list does not grow with every request.
        while self.links.last().is_some_and(Option::is_none) {
            self.links.pop();
        }
    }

    /// Removes everything route requests have added: the temporary nodes, and also the links
    /// requests made between permanent nodes, which [`PathNetwork::clear_temporary`] keeps. The
    /// network is then exactly as the outlines made it, so the next request's answer does not
    /// depend on what was asked before.
    pub fn forget_requests(&mut self) {
        self.clear_temporary();
        let permanent = self.permanent_links;
        for node in &mut self.nodes {
            node.links.retain(|link| *link < permanent);
        }
        self.links.truncate(permanent);
    }

    /// Searches for a route from `start` to `goal` along the links.
    pub fn find_path(&mut self, start: NodeId, goal: NodeId) -> FoundPath {
        if start == goal {
            return FoundPath {
                nodes: Vec::new(),
                length: 0.0,
                status: PathStatus::AlreadyThere,
            };
        }
        for node in &mut self.nodes {
            node.distance_to_goal = 0.0;
            node.path_cost_here = 0.0;
            node.visited = false;
            node.link_leading_here = None;
        }

        let goal_position = self.nodes[goal].position;
        let mut open = OpenSet::default();
        let mut current = start;
        self.nodes[current].visited = true;
        let found = loop {
            for index in 0..self.nodes[current].links.len() {
                let link_id = self.nodes[current].links[index];
                let Some(link) = self.links[link_id].as_ref() else {
                    continue;
                };
                let other = link.other(current);
                if self.nodes[other].visited {
                    continue;
                }
                let new_cost = self.nodes[current].path_cost_here
                    + self.nodes[other].cost_multiplier * link.distance;
                let node = &mut self.nodes[other];
                if node.link_leading_here.is_none() || node.path_cost_here > new_cost {
                    node.distance_to_goal = (node.position - goal_position).length() as f32 * 2.0;
                    node.path_cost_here = new_cost;
                    node.link_leading_here = Some(link_id);
                    open.push(other);
                }
            }
            match open.pop(&self.nodes) {
                None => break false,
                Some(next) => {
                    current = next;
                    self.nodes[current].visited = true;
                    if current == goal {
                        break true;
                    }
                }
            }
        };

        if !found {
            return FoundPath {
                nodes: Vec::new(),
                length: 0.0,
                status: PathStatus::DestinationUnreachable,
            };
        }
        let length = self.nodes[current].path_cost_here;
        let mut route = Vec::new();
        while current != start {
            route.push(current);
            // Every node on the way was reached through a link, so both lookups succeed; the
            // fallback ends the walk rather than panicking in library code.
            let Some(link) = self.nodes[current]
                .link_leading_here
                .and_then(|id| self.links[id].as_ref())
            else {
                break;
            };
            current = link.other(current);
        }
        route.push(current);
        route.reverse();
        FoundPath {
            nodes: route,
            length,
            status: PathStatus::FoundGoal,
        }
    }
}
