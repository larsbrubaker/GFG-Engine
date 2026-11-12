// MatterSlice's `PathSolverTests`, case for case, with the routes it expects: a square with a
// square hole, a plain square, and a room with two pillars and a notch in its wall.

use xrpg_pathing::polygons::{find_crossing_points, move_point_inside_boundary, point_is_inside};
use xrpg_pathing::segments::on_segment;
use xrpg_pathing::{polygons_from_string, PathFinder, Point, Polygons};

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

// A square with a hole (outside counter-clockwise, inside clockwise):
// _______________2__
// | __1__________  |
// 3 |            | |
// | |            2 |
// | |            | |
// | 0            | |
// | |__________3_| 1
// |__0_____________|
fn square_with_hole() -> Polygons {
    polygons_from_string(
        "x:0, y:0,x:1000, y:0,x:1000, y:1000,x:0, y:1000,|x:100, y:100,x:100, y:900,x:900, y:900,x:900, y:100,|",
    )
}

#[test]
fn a_line_below_the_hole_does_not_cross_it() {
    let hole = polygons_from_string("x:100, y:100,x:100, y:900,x:900, y:900,x:900, y:100,|");
    assert_eq!(
        find_crossing_points(&hole, p(-10, 10), p(1010, 10)),
        Vec::new()
    );
}

#[test]
fn a_route_under_the_hole_goes_straight_between_the_walls() {
    let mut finder = PathFinder::new(&square_with_hole(), 0, None, true);
    assert!(finder.point_is_inside_boundary(p(1, 1)));
    let (start, end) = (p(-10, 10), p(1010, 10));
    let path = finder
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
    // Each end is moved onto the wall nearest it.
    assert_eq!(path, vec![p(-10, 10), p(0, 10), p(1000, 10), p(1010, 10)]);
}

#[test]
fn a_route_through_the_hole_goes_round_the_nearer_side() {
    let mut finder = PathFinder::new(&square_with_hole(), 0, None, true);

    // Just above the middle: over the top of the hole, corner by corner.
    let (start, end) = (p(-10, 501), p(1010, 501));
    let path = finder
        .create_path_inside_boundary(start, end, false)
        .unwrap();
    assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
    assert_eq!(
        path,
        vec![
            p(-10, 501),
            p(0, 501),
            p(100, 501),
            p(100, 900),
            p(900, 900),
            p(900, 501),
            p(1000, 501),
            p(1010, 501),
        ]
    );

    // The same trip optimized: the two stops on the hole's sides are cut out.
    let path = finder
        .create_path_inside_boundary(start, end, true)
        .unwrap();
    assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
    assert_eq!(
        path,
        vec![
            p(-10, 501),
            p(0, 501),
            p(100, 900),
            p(900, 900),
            p(1000, 501),
            p(1010, 501)
        ]
    );

    // Just below the middle: under the hole instead.
    let (start, end) = (p(-10, 499), p(1010, 499));
    let path = finder
        .create_path_inside_boundary(start, end, false)
        .unwrap();
    assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
    assert_eq!(
        path,
        vec![
            p(-10, 499),
            p(0, 499),
            p(100, 499),
            p(100, 100),
            p(900, 100),
            p(900, 499),
            p(1000, 499),
            p(1010, 499),
        ]
    );
}

// ______________2__
// |               |
// 3               |
// |               |
// |               1
// |__0____________|
fn plain_square() -> Polygons {
    vec![vec![p(0, 0), p(40, 0), p(40, 40), p(0, 40)]]
}

#[test]
fn the_helpers_the_finder_stands_on_agree_about_a_square() {
    let boundary = plain_square();
    let finder = PathFinder::new(&boundary, 0, None, true);
    let outlines = finder.outline_data().unwrap().polygons();

    for polygons in [boundary.as_slice(), outlines] {
        assert!(!point_is_inside(polygons, p(-1, 5), None));
        assert!(point_is_inside(polygons, p(1, 5), None));
        // On an edge counts as inside.
        assert!(point_is_inside(polygons, p(0, 5), None));
        assert!(point_is_inside(polygons, p(40, 5), None));
        assert!(!point_is_inside(polygons, p(-10, 5), None));
    }

    let square = &boundary[0];
    assert!(on_segment(square[0], p(20, 0), square[1]));
    assert!(!on_segment(square[0], p(-10, 0), square[1]));
    assert!(!on_segment(square[0], p(50, 0), square[1]));

    // A point outside is moved onto the nearest edge: here edge 3, the left wall.
    let moved = move_point_inside_boundary(&boundary, p(-10, 5), None).unwrap();
    assert_eq!(
        (moved.poly_index, moved.point_index, moved.position),
        (0, 3, p(0, 5))
    );
    let moved = move_point_inside_boundary(outlines, p(-10, 5), None).unwrap();
    assert_eq!(moved.position, p(0, 5));
    assert_eq!(finder.move_point_inside_boundary(p(-10, 5)), Some(p(0, 5)));
    assert_eq!(finder.move_point_inside_boundary(p(50, 5)), Some(p(40, 5)));
    assert_eq!(finder.move_point_inside_boundary(p(20, 20)), None);
}

#[test]
fn across_a_convex_shape_the_straight_line_is_the_route() {
    let boundary = plain_square();
    for (start, end) in [(p(-10, 5), p(50, 5)), (p(10, -1), p(30, -1))] {
        let mut finder = PathFinder::new(&boundary, 0, None, true);
        assert!(finder.is_simple_convex());
        let path = finder
            .create_path_inside_boundary(start, end, true)
            .unwrap();
        assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
        assert_eq!(path, Vec::new(), "an empty route means: go straight");
    }
}

// A room with a notch in its top wall and two pillars:
// _____________________4______         ________________________________0________ (644, 415)
// | (85, 417)     (338, 428) |         | (400, 421)                            |
// |                          |         1                                       |
// 5                          3         |                                       |
// |               (344, 325) |_______2_| (399, 324)                            |
// |                                                                            |
// |      ___1____                    404, 291   ___0____                       |
// |      |       _________                      |       _________              |
// |      |               2                      |               1  591, 236    |
// |       0             |                       3             |                |
// |       |       ____3_|                        |       ____2_| 587, 158      |
// |       |_______                     406, 121  |_______                      7
// |__6_________________________________________________________________________|
//  (98, 81)                                                          (664, 75)
fn room_with_pillars() -> Polygons {
    polygons_from_string(concat!(
        "x: 644, y: 415,x: 400, y: 421,x: 399, y: 324,x: 344, y: 325,x: 338, y: 428,x: 85, y: 417,x: 98, y: 81,x: 664, y: 75,",
        "| x:404, y: 291,x: 591, y: 236,x: 587, y: 158,x: 406, y: 121,",
        "| x:154, y: 162,x: 159, y: 235,x: 343, y: 290,x: 340, y: 114,|",
    ))
}

#[test]
fn the_text_form_reads_spaces_and_bars_as_the_original_does() {
    let room = room_with_pillars();
    assert_eq!(room.len(), 3);
    assert_eq!(room[0].len(), 8);
    assert_eq!(room[0][0], p(644, 415));
    assert_eq!(room[1][0], p(404, 291));
    assert_eq!(room[2][3], p(340, 114));
}

#[test]
fn a_route_past_the_notch_follows_its_corners() {
    let boundary = room_with_pillars();
    let (start, end) = (p(672, 435), p(251, 334));
    let mut finder = PathFinder::new(&boundary, 0, None, true);
    let path = finder
        .create_path_inside_boundary(start, end, false)
        .unwrap();
    assert!(finder.all_path_segments_are_inside_outlines(&path, start, end));
    assert_eq!(path.len(), 7, "{path:?}");
    assert_eq!(path[0], start);
    // The start is outside: it is moved to the nearest corner, vertex 0.
    assert_eq!(path[1], boundary[0][0]);
    // Then the straight line meets the notch's right wall, edge 1.
    assert_eq!(path[2], p(400, 365));
    // Round the notch by its two bottom corners, vertices 2 and 3.
    assert_eq!(path[3], boundary[0][2]);
    assert_eq!(path[4], boundary[0][3]);
    assert_eq!(path[6], end);
}
