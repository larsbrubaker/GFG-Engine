// The network: polygons become linked corners, a search walks the links, temporary nodes come
// and go without disturbing what is permanent, and two nodes at mirror-image positions do not
// push one another out of the search.

use xrpg_pathing::network::{PathNetwork, PathStatus};
use xrpg_pathing::Point;

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

fn square_network() -> PathNetwork {
    let mut network = PathNetwork::new();
    network.add_polygon(&vec![p(0, 0), p(10, 0), p(10, 10), p(0, 10)]);
    network
}

#[test]
fn a_polygon_becomes_a_ring_of_linked_corners() {
    let network = square_network();
    assert_eq!(network.node_count(), 4);
    for node in 0..4 {
        assert_eq!(network.link_count(node), 2);
    }
    let mut next_to_first = network.neighbours(0);
    next_to_first.sort_unstable();
    assert_eq!(next_to_first, vec![1, 3]);
    assert_eq!(network.position(2), p(10, 10));
}

#[test]
fn a_search_follows_the_links_and_adds_up_their_lengths() {
    let mut network = square_network();
    let found = network.find_path(0, 2);
    assert_eq!(found.status, PathStatus::FoundGoal);
    assert_eq!(found.nodes.len(), 3);
    assert_eq!((found.nodes[0], found.nodes[2]), (0, 2));
    assert_eq!(found.length, 20.0);
    // Asked again, the same way round: nothing left over from the last search steers this one.
    assert_eq!(network.find_path(0, 2), found);

    assert_eq!(network.find_path(1, 1).status, PathStatus::AlreadyThere);
}

#[test]
fn a_node_with_no_way_to_it_is_unreachable() {
    let mut network = square_network();
    network.add_polygon(&vec![p(100, 100), p(110, 100), p(110, 110)]);
    let found = network.find_path(0, 5);
    assert_eq!(found.status, PathStatus::DestinationUnreachable);
    assert_eq!(found.nodes, Vec::new());
}

#[test]
fn the_shorter_of_two_ways_is_taken() {
    // A long thin rectangle with the start and goal joined to corners at opposite ends:
    // round by the short side, not the long.
    let mut network = PathNetwork::new();
    network.add_polygon(&vec![p(0, 0), p(1000, 0), p(1000, 10), p(0, 10)]);
    let start = network.add_temporary_node(p(-5, 0));
    let goal = network.add_temporary_node(p(-5, 10));
    network.add_link(start, 0);
    network.add_link(goal, 3);
    let found = network.find_path(start, goal);
    let route: Vec<Point> = found.nodes.iter().map(|n| network.position(*n)).collect();
    assert_eq!(route, vec![p(-5, 0), p(0, 0), p(0, 10), p(-5, 10)]);
}

#[test]
fn temporary_nodes_and_their_links_are_cleared_and_permanent_ones_stay() {
    let mut network = square_network();
    let a = network.add_temporary_node(p(5, -5));
    let b = network.add_temporary_node(p(5, 15));
    network.add_link(a, 0);
    network.add_link(a, b);
    network.add_link(b, 2);
    // A straight link across the square, between two permanent corners.
    network.add_link(0, 2);
    assert_eq!(network.node_count(), 6);
    assert_eq!(network.link_count(0), 4);

    network.clear_temporary();
    assert_eq!(network.node_count(), 4);
    assert_eq!(
        network.link_count(0),
        3,
        "the ring's two links and the one across"
    );
    assert_eq!(network.link_count(2), 3);
    assert_eq!(network.link_count(1), 2);
    // The link across is used by the next search.
    let found = network.find_path(0, 2);
    assert_eq!(found.nodes, vec![0, 2]);

    // The next request's temporary nodes take the numbers the last ones had.
    assert_eq!(network.add_temporary_node(p(1, 1)), 4);
}

#[test]
fn links_are_not_doubled_and_a_node_is_not_linked_to_its_own_position() {
    let mut network = square_network();
    network.add_link(0, 1);
    network.add_link(1, 0);
    assert_eq!(network.link_count(0), 2);
    let twin = network.add_temporary_node(p(0, 0));
    network.add_link(twin, 0);
    assert_eq!(network.link_count(twin), 0);
    network.add_link(twin, twin);
    assert_eq!(network.link_count(twin), 0);
}

#[test]
fn find_node_takes_the_first_node_within_reach() {
    let network = square_network();
    assert_eq!(network.find_node(p(10, 0), 0), Some(1));
    assert_eq!(network.find_node(p(9, 1), 0), None);
    assert_eq!(network.find_node(p(9, 1), 2), Some(1));
    // Within reach of two corners, the earlier one.
    assert_eq!(network.find_node(p(5, 0), 5), Some(0));
}

#[test]
fn nodes_at_mirror_image_positions_are_both_remembered() {
    // Two ways lead on from the start: by (900, 100), a dead end, and by (100, 900), which
    // reaches the goal. The two positions are mirror images, and a search that filed waiting
    // nodes under x XOR y, as the original did, kept only the dead end and gave up.
    let mut network = PathNetwork::new();
    let start = network.add_temporary_node(p(0, 0));
    let way = network.add_temporary_node(p(100, 900));
    let dead_end = network.add_temporary_node(p(900, 100));
    let goal = network.add_temporary_node(p(100, 2000));
    network.add_link(start, way);
    network.add_link(start, dead_end);
    network.add_link(way, goal);
    let found = network.find_path(start, goal);
    assert_eq!(found.status, PathStatus::FoundGoal);
    assert_eq!(found.nodes, vec![start, way, goal]);
}
