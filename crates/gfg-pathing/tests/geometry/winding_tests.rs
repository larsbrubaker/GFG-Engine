// Winding: whatever way outlines arrive, they leave with outer boundaries counter-clockwise and
// holes clockwise, and overlapping outlines resolved.

use xrpg_pathing::winding::{fix_winding, union};
use xrpg_pathing::Point;

use crate::signed_area;

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Point> {
    vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]
}

#[test]
fn an_outline_and_its_hole_come_out_wound_the_right_way_however_they_went_in() {
    let outer = rect(0, 0, 1000, 1000);
    let hole = rect(400, 400, 600, 600);
    for (flip_outer, flip_hole) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut a = outer.clone();
        let mut b = hole.clone();
        if flip_outer {
            a.reverse();
        }
        if flip_hole {
            b.reverse();
        }
        let fixed = fix_winding(&[a, b]);
        assert_eq!(fixed.len(), 2);
        let mut areas: Vec<f64> = fixed.iter().map(|polygon| signed_area(polygon)).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, vec![-40_000.0, 1_000_000.0]);
    }
}

#[test]
fn overlapping_outlines_are_resolved_by_the_even_odd_rule() {
    // Two squares overlapping in a 500 by 500 corner: under even-odd the overlap is outside.
    let fixed = fix_winding(&[rect(0, 0, 1000, 1000), rect(500, 500, 1500, 1500)]);
    let total: f64 = fixed.iter().map(|polygon| signed_area(polygon)).sum();
    assert_eq!(total, 1_000_000.0 + 1_000_000.0 - 2.0 * 250_000.0);
}

#[test]
fn a_union_merges_shapes_that_overlap_or_touch_into_outlines_that_do_not() {
    // A wall given as three blocks in a row, the middle one overlapping its neighbours.
    let merged = union(&[
        rect(0, 0, 100, 50),
        rect(90, 0, 210, 50),
        rect(200, 0, 300, 50),
    ]);
    assert_eq!(merged.len(), 1);
    assert_eq!(signed_area(&merged[0]), 300.0 * 50.0);
    // Blocks that only touch along an edge merge too.
    let touching = union(&[rect(0, 0, 100, 100), rect(100, 0, 200, 100)]);
    assert_eq!(touching.len(), 1);
    assert_eq!(signed_area(&touching[0]), 20_000.0);
    // Four walls round a yard: the yard comes back as a clockwise hole.
    let yard = union(&[
        rect(0, 0, 300, 50),
        rect(0, 250, 300, 300),
        rect(0, 0, 50, 300),
        rect(250, 0, 300, 300),
    ]);
    let mut areas: Vec<f64> = yard.iter().map(|polygon| signed_area(polygon)).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas, vec![-40_000.0, 90_000.0]);
    // Shapes apart stay apart.
    assert_eq!(union(&[rect(0, 0, 10, 10), rect(50, 50, 60, 60)]).len(), 2);
    assert_eq!(union(&[]), Vec::<Vec<Point>>::new());
}

#[test]
fn nothing_in_gives_nothing_out() {
    assert_eq!(fix_winding(&[]), Vec::<Vec<Point>>::new());
    assert_eq!(
        fix_winding(&[vec![p(0, 0), p(1, 0)]]),
        Vec::<Vec<Point>>::new()
    );
}
