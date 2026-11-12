// One polygon, and a set of them, against a point or a segment: inside and outside with holes,
// crossings in order, the nearest way back onto an outline.

use xrpg_pathing::polygons::{
    find_crossing_points, find_intersection, move_point_inside_boundary, point_is_inside,
    skip_same, touching_edge,
};
use xrpg_pathing::segments::{self, point_in_polygon};
use xrpg_pathing::{
    polygons_bounds, polygons_from_string, polygons_to_string, Intersection, Point, PolyPoint,
    Polygons, Rect,
};

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

fn square() -> Vec<Point> {
    vec![p(0, 0), p(10, 0), p(10, 10), p(0, 10)]
}

fn ring() -> Polygons {
    vec![
        vec![p(0, 0), p(100, 0), p(100, 100), p(0, 100)],
        vec![p(40, 40), p(40, 60), p(60, 60), p(60, 40)],
    ]
}

#[test]
fn a_point_is_inside_outside_or_on_the_boundary_whichever_way_the_polygon_winds() {
    let mut polygon = square();
    for _ in 0..2 {
        assert_eq!(point_in_polygon(p(5, 5), &polygon), 1);
        assert_eq!(point_in_polygon(p(15, 5), &polygon), 0);
        assert_eq!(point_in_polygon(p(5, -1), &polygon), 0);
        assert_eq!(point_in_polygon(p(10, 5), &polygon), -1, "on an edge");
        assert_eq!(point_in_polygon(p(5, 0), &polygon), -1, "on an edge");
        assert_eq!(point_in_polygon(p(0, 0), &polygon), -1, "on a corner");
        polygon.reverse();
    }
    assert_eq!(
        point_in_polygon(p(1, 1), &[p(0, 0), p(10, 0)]),
        0,
        "two points bound nothing"
    );
    assert_eq!(segments::point_is_inside(&square(), p(10, 10)), -1);
    assert_eq!(segments::point_is_inside(&square(), p(500, 500)), 0);
}

#[test]
fn a_holes_inside_is_outside_and_every_edge_counts_as_inside() {
    let ring = ring();
    assert!(point_is_inside(&ring, p(10, 10), None));
    assert!(!point_is_inside(&ring, p(50, 50), None), "in the hole");
    assert!(!point_is_inside(&ring, p(150, 50), None));
    assert!(
        point_is_inside(&ring, p(40, 50), None),
        "on the hole's edge"
    );
    assert!(point_is_inside(&ring, p(0, 50), None), "on the outer edge");
    assert!(touching_edge(&ring, p(60, 45)));
    assert!(!touching_edge(&ring, p(61, 45)));
    assert!(!point_is_inside(&[], p(0, 0), None));
}

#[test]
fn crossings_come_in_polygon_then_edge_order_with_ends_on_edges_reported_as_ends() {
    let ring = ring();
    let found = find_crossing_points(&ring, p(-10, 50), p(110, 50));
    let places: Vec<(usize, usize, Point)> = found
        .iter()
        .map(|c| (c.poly_index, c.point_index, c.position))
        .collect();
    assert_eq!(
        places,
        vec![
            (0, 1, p(100, 50)),
            (0, 3, p(0, 50)),
            (1, 0, p(40, 50)),
            (1, 2, p(60, 50)),
        ]
    );
    // A segment that ends on an edge reports that end, exactly.
    let found = find_crossing_points(&ring, p(20, 50), p(40, 50));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].position, p(40, 50));
    assert_eq!(
        find_crossing_points(&ring, p(10, 10), p(20, 20)),
        Vec::new()
    );
}

#[test]
fn a_segment_crosses_touches_or_misses_the_outlines() {
    let ring = ring();
    assert_eq!(
        find_intersection(&ring, p(20, 50), p(80, 50)),
        Intersection::Intersect
    );
    assert_eq!(
        find_intersection(&ring, p(10, 10), p(20, 20)),
        Intersection::None
    );
    // Sharing a corner with an edge is a touch.
    assert_eq!(
        find_intersection(&ring, p(40, 40), p(20, 20)),
        Intersection::Colinear
    );
    // Running along an edge is a touch.
    assert_eq!(
        find_intersection(&ring, p(40, 45), p(40, 55)),
        Intersection::Colinear
    );
}

#[test]
fn a_point_outside_is_moved_to_the_nearest_edge_or_corner() {
    let outline = vec![square()];
    // Beside an edge: the foot of the perpendicular, on edge 3 (the left side).
    let moved = move_point_inside_boundary(&outline, p(-7, 4), None).unwrap();
    assert_eq!((moved.point_index, moved.position), (3, p(0, 4)));
    // Beyond a corner: the corner.
    let moved = move_point_inside_boundary(&outline, p(-10, -10), None).unwrap();
    assert_eq!((moved.point_index, moved.position), (0, p(0, 0)));
    let moved = move_point_inside_boundary(&outline, p(14, 13), None).unwrap();
    assert_eq!((moved.point_index, moved.position), (2, p(10, 10)));
    // Inside, on an edge, or in a hole's rim: no move.
    assert_eq!(move_point_inside_boundary(&outline, p(5, 5), None), None);
    assert_eq!(move_point_inside_boundary(&outline, p(10, 5), None), None);
    // In a hole the nearest outline is the hole's own.
    let moved = move_point_inside_boundary(&ring(), p(45, 50), None).unwrap();
    assert_eq!((moved.poly_index, moved.position), (1, p(40, 50)));
}

#[test]
fn skip_same_keeps_the_first_of_each_run_at_one_position() {
    let at = |poly_index, x| PolyPoint {
        poly_index,
        point_index: 0,
        position: p(x, 0),
    };
    let kept = skip_same(&[at(0, 5), at(1, 5), at(0, 9), at(2, 9), at(1, 5)]);
    assert_eq!(kept, vec![at(0, 5), at(0, 9), at(1, 5)]);
}

#[test]
fn the_text_form_round_trips_and_bounds_take_in_every_polygon() {
    let ring = ring();
    let text = polygons_to_string(&ring);
    assert_eq!(text, "x:0, y:0,x:100, y:0,x:100, y:100,x:0, y:100,|x:40, y:40,x:40, y:60,x:60, y:60,x:60, y:40,|");
    assert_eq!(polygons_from_string(&text), ring);
    // Points may carry z and width, which are ignored.
    let with_extras = "x:93366, y:91331, z:1350, width:0,x:94003, y:91156, z:1350, width:0,|";
    assert_eq!(
        polygons_from_string(with_extras),
        vec![vec![p(93366, 91331), p(94003, 91156)]]
    );
    assert_eq!(polygons_from_string(""), Polygons::new());
    assert_eq!(polygons_bounds(&ring), Rect::new(0, 0, 100, 100));
}
