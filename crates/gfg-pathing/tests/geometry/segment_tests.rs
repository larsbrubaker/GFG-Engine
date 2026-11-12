// Two segments: which way a turn goes, whether and where they meet, and the one-unit tolerance
// that lets a point just moved onto an edge count as on it.

use xrpg_pathing::segments::{
    calc_intersection, do_intersect, get_intersection, on_segment, orientation,
};
use xrpg_pathing::{Intersection, Point};

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

#[test]
fn orientation_names_the_turn() {
    assert_eq!(orientation(p(0, 0), p(10, 0), p(20, 0)), 0, "in line");
    assert_eq!(orientation(p(0, 0), p(10, 0), p(5, -5)), 1, "clockwise");
    assert_eq!(
        orientation(p(0, 0), p(10, 0), p(5, 5)),
        2,
        "counter-clockwise"
    );
    // Far beyond what 64-bit products could hold, the answer is still right.
    let big = 3_000_000_000;
    assert_eq!(orientation(p(-big, -big), p(big, big), p(-big, big)), 2);
}

#[test]
fn segments_cross_touch_or_miss() {
    let cross = get_intersection(p(0, 0), p(10, 10), p(0, 10), p(10, 0));
    assert_eq!(cross, Intersection::Intersect);
    // An end of one lying on the other is a touch, not a crossing.
    let tee = get_intersection(p(0, 0), p(10, 0), p(5, 0), p(5, 10));
    assert_eq!(tee, Intersection::Colinear);
    let overlap = get_intersection(p(0, 0), p(10, 0), p(5, 0), p(15, 0));
    assert_eq!(overlap, Intersection::Colinear);
    let parallel = get_intersection(p(0, 0), p(10, 0), p(0, 5), p(10, 5));
    assert_eq!(parallel, Intersection::None);
    // In line with one another but apart.
    let apart = get_intersection(p(0, 0), p(10, 0), p(20, 0), p(30, 0));
    assert_eq!(apart, Intersection::None);
    assert!(do_intersect(p(0, 0), p(10, 10), p(0, 10), p(10, 0)));
    assert!(!do_intersect(p(0, 0), p(10, 0), p(0, 5), p(10, 5)));
}

#[test]
fn the_crossing_point_is_truncated_to_whole_numbers() {
    assert_eq!(
        calc_intersection(p(0, 0), p(10, 10), p(0, 10), p(10, 0)),
        Some(p(5, 5))
    );
    // The true crossing is at x = 3.5.
    assert_eq!(
        calc_intersection(p(0, 0), p(10, 0), p(3, -5), p(4, 5)),
        Some(p(3, 0))
    );
    assert_eq!(
        calc_intersection(p(0, 0), p(10, 0), p(0, 5), p(10, 5)),
        None
    );
    // Coordinates whose products pass 64 bits.
    let big = 2_000_000_000;
    assert_eq!(
        calc_intersection(p(-big, -big), p(big, big), p(-big, big), p(big, -big)),
        Some(p(0, 0))
    );
}

#[test]
fn on_a_segment_means_within_a_unit_of_it_and_between_its_ends() {
    assert!(on_segment(p(0, 0), p(50, 0), p(100, 0)));
    assert!(on_segment(p(0, 0), p(0, 0), p(100, 0)));
    assert!(on_segment(p(0, 0), p(100, 0), p(100, 0)));
    // A whole unit to the side is off it.
    assert!(!on_segment(p(0, 0), p(50, 1), p(100, 0)));
    // Less than a unit to the side of a slanted segment is on it (here 0.7 of a unit).
    assert!(on_segment(p(0, 0), p(50, 51), p(100, 100)));
    assert!(!on_segment(p(0, 0), p(50, 53), p(100, 100)));
    // Past either end is off it.
    assert!(!on_segment(p(0, 0), p(-1, 0), p(100, 0)));
    assert!(!on_segment(p(0, 0), p(101, 0), p(100, 0)));
    // A segment with no length is only its own point.
    assert!(on_segment(p(7, 7), p(7, 7), p(7, 7)));
    assert!(!on_segment(p(7, 7), p(7, 8), p(7, 7)));
}
