// Cleaning: corners on top of one another go, corners in line go when the tolerance allows,
// a finely stepped curve keeps its shape, and a route keeps its two ends.

use xrpg_pathing::clean::{clean_closed_polygon, clean_polygon, clean_polygons};
use xrpg_pathing::Point;

use crate::signed_area;

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

fn same_corners(mut a: Vec<Point>, mut b: Vec<Point>) -> bool {
    a.sort();
    b.sort();
    a == b
}

#[test]
fn with_no_tolerance_only_doubled_corners_go() {
    let doubled = [p(0, 0), p(0, 0), p(10, 0), p(10, 10), p(0, 10)];
    let cleaned = clean_polygon(&doubled, 0.0);
    assert!(same_corners(
        cleaned,
        vec![p(0, 0), p(10, 0), p(10, 10), p(0, 10)]
    ));
    // A corner exactly in line with its neighbours is kept: nothing is "nearer than zero".
    let in_line = [p(0, 0), p(5, 0), p(10, 0), p(10, 10), p(0, 10)];
    assert_eq!(clean_polygon(&in_line, 0.0).len(), 5);
}

#[test]
fn with_a_tolerance_corners_in_line_go_too() {
    let in_line = [
        p(0, 0),
        p(500, 0),
        p(1000, 0),
        p(1000, 1000),
        p(500, 1001),
        p(0, 1000),
    ];
    let cleaned = clean_polygon(&in_line, 1.415);
    assert!(
        same_corners(
            cleaned.clone(),
            vec![p(0, 0), p(1000, 0), p(1000, 1000), p(0, 1000)]
        ),
        "{cleaned:?}"
    );
    // A corner well off the line stays.
    let bent = [p(0, 0), p(500, 30), p(1000, 0), p(1000, 1000), p(0, 1000)];
    assert_eq!(clean_polygon(&bent, 1.415).len(), 5);
}

#[test]
fn a_polygon_that_cleans_to_fewer_than_three_corners_is_empty() {
    assert_eq!(
        clean_polygon(&[p(0, 0), p(1, 0), p(0, 1)], 1.415),
        Vec::new()
    );
    assert_eq!(clean_polygon(&[], 1.415), Vec::new());
    let cleaned = clean_polygons(
        &[
            vec![p(0, 0), p(1, 0), p(0, 1)],
            vec![p(0, 0), p(9, 0), p(0, 9)],
        ],
        1.415,
    );
    assert_eq!(
        cleaned.len(),
        2,
        "an emptied polygon keeps its place in the list"
    );
    assert!(cleaned[0].is_empty());
    assert_eq!(cleaned[1].len(), 3);
}

#[test]
fn a_finely_stepped_circle_is_thinned_but_not_flattened() {
    // 720 corners on a circle of radius 10,000: each is within the tolerance of the line
    // through its neighbours, so dropping them one after another would cut the circle down
    // to a few long flats. Cleaning must stop each run where the run's own middle leaves the
    // tolerance.
    let radius = 10_000.0_f64;
    let circle: Vec<Point> = (0..720)
        .map(|i| {
            let angle = i as f64 * std::f64::consts::TAU / 720.0;
            p(
                (radius * angle.cos()).round() as i64,
                (radius * angle.sin()).round() as i64,
            )
        })
        .collect();
    let cleaned = clean_polygon(&circle, 1.415);
    assert!(cleaned.len() < circle.len(), "nothing was dropped");
    assert!(cleaned.len() > 100, "only {} corners left", cleaned.len());
    let kept = signed_area(&cleaned) / signed_area(&circle);
    assert!(
        kept > 0.9995 && kept <= 1.0,
        "the circle kept {kept} of its area"
    );
}

#[test]
fn a_route_loses_the_points_in_line_and_keeps_its_ends_and_corners() {
    let route = [p(0, 0), p(5, 0), p(10, 0), p(10, 5), p(10, 10)];
    assert_eq!(
        clean_closed_polygon(&route, 1.0),
        vec![p(0, 0), p(10, 0), p(10, 10)]
    );
    // A straight route keeps both ends.
    let straight = [p(0, 0), p(3, 0), p(6, 0), p(9, 0)];
    assert_eq!(clean_closed_polygon(&straight, 1.0), vec![p(0, 0), p(9, 0)]);
    // With no tolerance nothing is in line enough to drop.
    assert_eq!(clean_closed_polygon(&straight, 0.0), straight.to_vec());
    assert_eq!(
        clean_closed_polygon(&[p(1, 1), p(2, 2)], 5.0),
        vec![p(1, 1), p(2, 2)]
    );
    assert_eq!(clean_closed_polygon(&[], 5.0), Vec::new());
}
