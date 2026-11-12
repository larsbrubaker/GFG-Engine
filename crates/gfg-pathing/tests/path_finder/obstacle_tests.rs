// The path finder used the way the game will use it: an area to stay in and things standing in
// it to walk around, rather than a printed part to stay inside.

use xrpg_pathing::segments::point_in_polygon;
use xrpg_pathing::{polygons_from_string, PathFinder, Point, Polygon, Rect};

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

const AREA: Rect = Rect::new(0, 0, 1000, 1000);

fn pillar() -> Polygon {
    vec![p(400, 300), p(600, 300), p(600, 700), p(400, 700)]
}

/// Whether a route passes through the inside of an obstacle, sampled along each segment.
fn passes_through(route: &[Point], obstacle: &[Point]) -> bool {
    route.windows(2).any(|pair| {
        (1..20).any(|step| {
            let at = pair[0] + (pair[1] - pair[0]) * step / 20;
            point_in_polygon(at, obstacle) == 1
        })
    })
}

#[test]
fn a_route_goes_round_a_pillar_by_its_corners() {
    let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
    assert!(
        !finder.is_simple_convex(),
        "a lone pillar in an area still has to be walked round"
    );
    let (start, end) = (p(100, 500), p(900, 500));

    let route = finder
        .create_path_inside_boundary(start, end, false)
        .unwrap();
    assert_eq!(
        route,
        vec![
            p(100, 500),
            p(400, 500),
            p(400, 300),
            p(600, 300),
            p(600, 500),
            p(900, 500)
        ]
    );
    assert!(!passes_through(&route, &pillar()));

    // Optimized, it heads straight for the corners.
    let route = finder
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert_eq!(
        route,
        vec![p(100, 500), p(400, 300), p(600, 300), p(900, 500)]
    );
    assert!(!passes_through(&route, &pillar()));
    assert!(finder.all_path_segments_are_inside_outlines(&route, start, end));
}

#[test]
fn it_goes_round_the_nearer_end_of_the_pillar() {
    let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
    let above = finder
        .create_path_inside_boundary(p(100, 501), p(900, 501), true)
        .unwrap();
    assert_eq!(
        above,
        vec![p(100, 501), p(400, 700), p(600, 700), p(900, 501)]
    );
    let below = finder
        .create_path_inside_boundary(p(100, 499), p(900, 499), true)
        .unwrap();
    assert_eq!(
        below,
        vec![p(100, 499), p(400, 300), p(600, 300), p(900, 499)]
    );
}

#[test]
fn with_nothing_in_the_way_the_route_is_the_straight_line() {
    let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
    let route = finder
        .create_path_inside_boundary(p(100, 100), p(900, 100), true)
        .unwrap();
    assert_eq!(route, vec![p(100, 100), p(900, 100)]);
}

#[test]
fn a_start_inside_an_obstacle_first_steps_out_of_it() {
    let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
    assert!(!finder.point_is_inside_boundary(p(500, 500)));
    assert_eq!(
        finder.move_point_inside_boundary(p(450, 500)),
        Some(p(400, 500))
    );
    let route = finder
        .create_path_inside_boundary(p(450, 500), p(900, 500), true)
        .unwrap();
    assert_eq!(route[0], p(450, 500));
    assert_eq!(route[1], p(400, 500), "out by the nearest wall");
    assert_eq!(route.last(), Some(&p(900, 500)));
    // After stepping out, it stays out.
    assert!(!passes_through(&route[1..], &pillar()));
}

#[test]
fn a_route_threads_between_several_obstacles() {
    // Three walls with gaps at alternating ends, like a short maze.
    let walls = vec![
        vec![p(200, 0), p(260, 0), p(260, 800), p(200, 800)],
        vec![p(480, 200), p(540, 200), p(540, 1000), p(480, 1000)],
        vec![p(760, 0), p(820, 0), p(820, 800), p(760, 800)],
    ];
    let mut finder = PathFinder::new(&walls, 0, Some(AREA), true);
    let (start, end) = (p(100, 100), p(900, 100));
    let route = finder
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert_eq!((route[0], *route.last().unwrap()), (start, end));
    for wall in &walls {
        assert!(!passes_through(&route, wall), "through a wall: {route:?}");
    }
    // Over the top of the first wall and of the third: there is no other way past them.
    assert!(route.iter().any(|q| q.y >= 800 && q.x <= 260), "{route:?}");
    assert!(route.iter().any(|q| q.y >= 800 && q.x >= 760), "{route:?}");
    // The second wall is passed underneath, through its gap.
    let under_second = route.windows(2).any(|pair| {
        let (a, b) = (pair[0], pair[1]);
        a.x.min(b.x) <= 480 && a.x.max(b.x) >= 540 && a.y.max(b.y) <= 200
    });
    assert!(under_second, "{route:?}");
    assert!(finder.all_path_segments_are_inside_outlines(&route, start, end));
}

#[test]
fn a_route_is_planned_along_what_the_straight_line_crosses_and_so_is_not_always_the_shortest() {
    // The same maze. The straight line from start to end crosses the first and third walls
    // but passes under the second, so the plan runs along the first and third walls only: up
    // over the first, back down to the line, along it under the second, up over the third.
    // Cutting from the top of the first wall past the foot of the second would be shorter;
    // this pins what the path finder does today, as the original does it, so that a change to
    // how routes are planned shows up here.
    let walls = vec![
        vec![p(200, 0), p(260, 0), p(260, 800), p(200, 800)],
        vec![p(480, 200), p(540, 200), p(540, 1000), p(480, 1000)],
        vec![p(760, 0), p(820, 0), p(820, 800), p(760, 800)],
    ];
    let mut finder = PathFinder::new(&walls, 0, Some(AREA), true);
    let route = finder
        .create_path_inside_boundary(p(100, 100), p(900, 100), true)
        .unwrap();
    assert_eq!(
        route,
        vec![
            p(100, 100),
            p(200, 800),
            p(260, 800),
            p(260, 100),
            p(760, 100),
            p(760, 800),
            p(820, 800),
            p(900, 100),
        ]
    );
}

#[test]
fn an_inset_eases_the_route_away_from_what_it_passes() {
    // A square room 100,000 units across with a square block in its middle. With no inset
    // the route touches the block's corners; with an inset of 600 and the distance map, it
    // keeps clear of them.
    let room = polygons_from_string(
        "x:0, y:0,x:100000, y:0,x:100000, y:100000,x:0, y:100000,|x:30000, y:30000,x:30000, y:70000,x:70000, y:70000,x:70000, y:30000,|",
    );
    let (start, end) = (p(10_000, 50_100), p(90_000, 50_100));
    let corners = [p(30_000, 70_000), p(70_000, 70_000)];

    let mut hugging = PathFinder::new(&room, 0, None, true);
    let route = hugging
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert_eq!(route, vec![start, corners[0], corners[1], end]);

    let mut eased = PathFinder::new(&room, 600, None, true);
    let route = eased.create_path_inside_boundary(start, end, true).unwrap();
    assert_eq!((route[0], *route.last().unwrap()), (start, end));
    assert!(eased.all_path_segments_are_inside_outlines(&route, start, end));
    for point in &route[1..route.len() - 1] {
        // Clear of the block by at least half the inset, and never inside it.
        let clear_x = (point.x - 30_000).min(70_000 - point.x);
        let clear_y = (point.y - 30_000).min(70_000 - point.y);
        assert!(
            clear_x <= -300 || clear_y <= -300,
            "{point:?} is against the block"
        );
        for corner in corners {
            assert!(
                (*point - corner).length() >= 300,
                "{point:?} is on the corner"
            );
        }
    }
    // Without the map there is nothing to ease by, and the route hugs again.
    let mut no_map = PathFinder::new(&room, 600, None, false);
    let route = no_map
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert_eq!(route, vec![start, corners[0], corners[1], end]);
}

#[test]
fn the_same_requests_give_the_same_routes() {
    let requests = [
        (p(100, 500), p(900, 500)),
        (p(100, 900), p(900, 100)),
        (p(450, 500), p(900, 900)),
        (p(100, 500), p(900, 500)),
    ];
    let run = || {
        let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
        requests
            .iter()
            .map(|(start, end)| finder.create_path_inside_boundary(*start, *end, true))
            .collect::<Vec<_>>()
    };
    let (first, second) = (run(), run());
    assert_eq!(first, second);
    // And asking the same thing again of the same finder gives the same answer.
    assert_eq!(first[0], first[3]);
}

#[test]
fn a_request_can_be_made_not_to_depend_on_the_ones_before_it() {
    // Earlier requests leave straight links between corners behind, which later searches may
    // use. Forgetting them first, every request is answered as if it were the first.
    let walls = vec![
        vec![p(200, 0), p(260, 0), p(260, 800), p(200, 800)],
        vec![p(480, 200), p(540, 200), p(540, 1000), p(480, 1000)],
        vec![p(760, 0), p(820, 0), p(820, 800), p(760, 800)],
    ];
    let requests = [
        (p(100, 100), p(900, 100)),
        (p(300, 900), p(700, 50)),
        (p(100, 900), p(900, 900)),
        (p(600, 600), p(100, 50)),
    ];
    let fresh: Vec<_> = requests
        .iter()
        .map(|(start, end)| {
            PathFinder::new(&walls, 0, Some(AREA), true).create_path_and_reach(*start, *end, true)
        })
        .collect();
    let mut reused = PathFinder::new(&walls, 0, Some(AREA), true);
    for round in 0..2 {
        for (i, (start, end)) in requests.iter().enumerate() {
            reused.forget_requests();
            let route = reused.create_path_and_reach(*start, *end, true);
            assert_eq!(route, fresh[i], "request {i}, round {round}");
        }
    }
}

#[test]
fn the_reach_flag_says_whether_the_route_arrives_inside_the_region() {
    let mut finder = PathFinder::new(&[pillar()], 0, Some(AREA), true);
    let (route, reached) = finder
        .create_path_and_reach(p(100, 500), p(900, 500), true)
        .unwrap();
    assert!(reached);
    assert_eq!(route.len(), 4);
    // A straight line that needs no search reaches too.
    assert!(
        finder
            .create_path_and_reach(p(100, 100), p(900, 100), true)
            .unwrap()
            .1
    );

    // A wall from one side of the area to the other: no way round.
    let wall = vec![p(450, 0), p(550, 0), p(550, 1000), p(450, 1000)];
    let mut split = PathFinder::new(&[wall], 0, Some(AREA), true);
    let (route, reached) = split
        .create_path_and_reach(p(100, 500), p(900, 500), true)
        .unwrap();
    assert!(!reached);
    assert_eq!(
        route,
        vec![p(100, 500), p(900, 500)],
        "the straight line, flagged"
    );
    // The same side of the wall is still reached.
    assert!(
        split
            .create_path_and_reach(p(100, 100), p(300, 900), true)
            .unwrap()
            .1
    );
}

#[test]
fn two_separate_regions_are_joined_by_the_straight_line() {
    // There is no way from one island to the other that stays inside; as in the original,
    // the answer is then the straight line, for the caller to take or refuse.
    let islands = vec![
        vec![p(0, 0), p(100, 0), p(100, 100), p(0, 100)],
        vec![p(300, 0), p(400, 0), p(400, 100), p(300, 100)],
    ];
    let mut finder = PathFinder::new(&islands, 0, None, true);
    let route = finder
        .create_path_inside_boundary(p(50, 50), p(350, 50), true)
        .unwrap();
    assert_eq!(route, vec![p(50, 50), p(350, 50)]);
}

#[test]
fn with_no_outlines_there_is_nothing_to_route_through() {
    let mut finder = PathFinder::new(&[], 0, None, true);
    assert!(finder.outline_data().is_none());
    assert_eq!(
        finder.create_path_inside_boundary(p(0, 0), p(10, 10), true),
        None
    );
    assert!(!finder.point_is_inside_boundary(p(0, 0)));
    assert_eq!(finder.move_point_inside_boundary(p(0, 0)), None);
    assert!(finder.all_path_segments_are_inside_outlines(
        &[p(0, 0), p(5, 5), p(9, 9)],
        p(0, 0),
        p(9, 9)
    ));
}

#[test]
fn a_route_that_cuts_through_a_hole_is_caught_by_the_check() {
    let room = polygons_from_string(
        "x:0, y:0,x:100000, y:0,x:100000, y:100000,x:0, y:100000,|x:30000, y:30000,x:30000, y:70000,x:70000, y:70000,x:70000, y:30000,|",
    );
    let finder = PathFinder::new(&room, 0, None, true);
    let (start, end) = (p(-500, 50_000), p(100_500, 50_000));
    // Straight through the block.
    let bad = [start, p(0, 50_000), p(100_000, 50_000), end];
    assert!(!finder.all_path_segments_are_inside_outlines(&bad, start, end));
    // Round it.
    let good = [
        start,
        p(0, 50_000),
        p(30_000, 70_000),
        p(70_000, 70_000),
        p(100_000, 50_000),
        end,
    ];
    assert!(finder.all_path_segments_are_inside_outlines(&good, start, end));
}
