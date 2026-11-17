// The search: the shortest route across the mesh, from starts inside polygons, on their edges and
// on their corners, and to the nearest reachable point when the goal cannot be reached.

use super::{g, p, plan, square};
use xrpg_pathing::{MeshSearch, NavMesh, Point, SearchError};

fn length(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|w| {
            let (dx, dy) = ((w[1].x - w[0].x) as f64, (w[1].y - w[0].y) as f64);
            (dx * dx + dy * dy).sqrt()
        })
        .sum()
}

fn pillar_room() -> NavMesh {
    NavMesh::build(
        &[square(0, 0, 10_000, 10_000)],
        &[square(4_000, 4_000, 6_000, 6_000)],
        0,
    )
    .unwrap()
}

#[test]
fn a_goal_in_plain_view_is_reached_in_a_straight_line() {
    let mesh = pillar_room();
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(1_000, 1_000)), g(p(9_000, 2_000)))
        .unwrap();
    assert_eq!(plan(&route), vec![p(1_000, 1_000), p(9_000, 2_000)]);
    assert!(route.goal_reached);
}

#[test]
fn a_route_bends_round_the_corners_of_what_is_in_the_way() {
    let mesh = pillar_room();
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(2_000, 5_000)), g(p(8_000, 5_100)))
        .unwrap();
    assert_eq!(
        plan(&route),
        vec![
            p(2_000, 5_000),
            p(4_000, 6_000),
            p(6_000, 6_000),
            p(8_000, 5_100)
        ]
    );
    assert!((route.length - length(&plan(&route))).abs() < 1e-9);
}

#[test]
fn a_route_takes_the_shortcut_the_path_finder_misses() {
    // The maze of `a_route_is_planned_along_what_the_straight_line_crosses_and_so_is_not_always_
    // the_shortest` (path_finder tests): there the route goes back down to the start's line
    // between the first and third walls; the shortest cuts from the top of the first wall
    // straight to the foot of the second.
    let walls = vec![
        square(200, 0, 260, 800),
        square(480, 200, 540, 1_000),
        square(760, 0, 820, 800),
    ];
    let mesh = NavMesh::build(&[square(0, 0, 1_000, 1_000)], &walls, 0).unwrap();
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(100, 100)), g(p(900, 100)))
        .unwrap();
    assert_eq!(
        plan(&route),
        vec![
            p(100, 100),
            p(200, 800),
            p(260, 800),
            p(480, 200),
            p(540, 200),
            p(760, 800),
            p(820, 800),
            p(900, 100)
        ]
    );
}

#[test]
fn starts_and_goals_on_edges_and_corners_are_routed_from_where_they_are() {
    let mesh = pillar_room();
    let search = MeshSearch::new(&mesh);
    // On the pillar's corner, round to the far side.
    let route = search
        .find_route(g(p(4_000, 4_000)), g(p(6_000, 6_500)))
        .unwrap();
    assert_eq!(plan(&route).first(), Some(&p(4_000, 4_000)));
    assert_eq!(plan(&route).last(), Some(&p(6_000, 6_500)));
    let expected = 2_000.0 + (2_000f64 * 2_000.0 + 500.0 * 500.0).sqrt();
    assert!((route.length - expected).abs() < 1e-6, "{:?}", route);
    // On the pillar's edge, to a point on the room's wall.
    let route = search
        .find_route(g(p(4_000, 5_000)), g(p(10_000, 5_000)))
        .unwrap();
    assert!(route.goal_reached);
    let expected = (1_000f64 * 1_000.0 + 0.0).sqrt()
        + 2_000.0
        + (4_000f64 * 4_000.0 + 1_000.0 * 1_000.0).sqrt();
    assert!((route.length - expected).abs() < 1e-6, "{:?}", route);
    // On a corner of the room.
    let route = search.find_route(g(p(0, 0)), g(p(10_000, 10_000))).unwrap();
    assert_eq!(plan(&route).len(), 3, "{:?}", route);
}

#[test]
fn a_goal_that_cannot_be_reached_gives_the_route_to_the_nearest_point_that_can() {
    let mesh = pillar_room();
    let search = MeshSearch::new(&mesh);
    let route = search
        .find_route(g(p(1_000, 5_000)), g(p(4_500, 5_200)))
        .unwrap();
    assert!(!route.goal_reached);
    assert_eq!(plan(&route), vec![p(1_000, 5_000), p(4_000, 5_200)]);

    let rooms = [square(0, 0, 1_000, 1_000), square(2_000, 0, 3_000, 1_000)];
    let mesh = NavMesh::build(&rooms, &[], 0).unwrap();
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(500, 500)), g(p(2_500, 300)))
        .unwrap();
    assert!(!route.goal_reached);
    assert_eq!(plan(&route), vec![p(500, 500), p(1_000, 300)]);
}

#[test]
fn a_start_off_the_mesh_is_an_error() {
    let mesh = pillar_room();
    let error = MeshSearch::new(&mesh)
        .find_route(g(p(5_000, 5_000)), g(p(1_000, 1_000)))
        .unwrap_err();
    assert_eq!(error, SearchError::StartOutsideMesh(p(5_000, 5_000)));
}

#[test]
fn the_same_question_gives_the_same_route_whatever_order_the_obstacles_came_in() {
    let boundary = [square(0, 0, 100_000, 100_000)];
    let field = super::box_field(11, 100_000, 10);
    let mut reversed = field.clone();
    reversed.reverse();
    let (a, b) = (
        NavMesh::build(&boundary, &field, 300).unwrap(),
        NavMesh::build(&boundary, &reversed, 300).unwrap(),
    );
    let (start, goal) = (p(500, 500), p(99_500, 99_000));
    let first = MeshSearch::new(&a).find_route(g(start), g(goal)).unwrap();
    assert_eq!(
        MeshSearch::new(&a).find_route(g(start), g(goal)).unwrap(),
        first
    );
    assert_eq!(
        MeshSearch::new(&b).find_route(g(start), g(goal)).unwrap(),
        first
    );
}
