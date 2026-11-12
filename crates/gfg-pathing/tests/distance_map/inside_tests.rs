// The distance map: it never contradicts the polygons where it claims to know, its pixel size
// suits the outlines, and climbing it moves a point away from the edges.

use xrpg_pathing::distance_map::{good_units_per_pixel, DistanceMap};
use xrpg_pathing::{
    polygons_bounds, polygons_from_string, InsideState, PathingData, Point, Polygons, Rect,
};

fn p(x: i64, y: i64) -> Point {
    Point::new(x, y)
}

fn ring() -> Polygons {
    polygons_from_string(
        "x:0, y:0,x:1000, y:0,x:1000, y:1000,x:0, y:1000,|x:100, y:100,x:100, y:900,x:900, y:900,x:900, y:100,|",
    )
}

fn room_with_pillars() -> Polygons {
    polygons_from_string(concat!(
        "x: 644, y: 415,x: 400, y: 421,x: 399, y: 324,x: 344, y: 325,x: 338, y: 428,x: 85, y: 417,x: 98, y: 81,x: 664, y: 75,",
        "| x:404, y: 291,x: 591, y: 236,x: 587, y: 158,x: 406, y: 121,",
        "| x:154, y: 162,x: 159, y: 235,x: 343, y: 290,x: 340, y: 114,|",
    ))
}

/// Checks, over a lattice of points across and around the outlines, that the map never gives
/// an answer the polygons disagree with, and returns how many points it answered inside,
/// outside, and left to the polygons.
fn agrees_with_the_polygons(
    outlines: &Polygons,
    units_per_pixel: f64,
    step: usize,
) -> (u32, u32, u32) {
    let bounds = polygons_bounds(outlines);
    let units = good_units_per_pixel(&bounds, units_per_pixel);
    let map = DistanceMap::new(outlines, bounds, units).unwrap();
    let exact = PathingData::new(outlines.clone(), units, false);
    let with_map = PathingData::new(outlines.clone(), units, true);
    let margin = (units * 3.0) as i64 + 9;
    let (mut inside, mut outside, mut unknown) = (0, 0, 0);
    for y in (bounds.min_y - margin..=bounds.max_y + margin).step_by(step) {
        for x in (bounds.min_x - margin..=bounds.max_x + margin).step_by(step) {
            let truth = exact.point_is_inside(p(x, y));
            match map.state_at(p(x, y)) {
                InsideState::Inside => {
                    inside += 1;
                    assert_eq!(truth, InsideState::Inside, "({x}, {y}) reads inside");
                }
                InsideState::Outside => {
                    outside += 1;
                    assert_eq!(truth, InsideState::Outside, "({x}, {y}) reads outside");
                }
                InsideState::Unknown => unknown += 1,
            }
            // And the data built on the map answers as the data without it.
            assert_eq!(with_map.point_is_inside(p(x, y)), truth, "({x}, {y})");
        }
    }
    (inside, outside, unknown)
}

#[test]
fn at_one_unit_to_the_pixel_the_map_never_disagrees_with_the_polygons() {
    for (name, outlines) in [("ring", ring()), ("room", room_with_pillars())] {
        let (inside, outside, unknown) = agrees_with_the_polygons(&outlines, 1.0, 7);
        assert!(
            inside > 1000 && outside > 1000,
            "{name}: {inside} in, {outside} out"
        );
        // The map answers for nearly every point; only those by an outline go to the polygons.
        assert!(
            unknown * 10 < inside + outside,
            "{name}: {unknown} left to the polygons"
        );
    }
}

#[test]
fn a_coarse_map_of_a_real_outline_never_disagrees_with_the_polygons() {
    // A real print's outline at 150 units to the pixel, as the path finder draws it for an
    // inset of 600: its edges slant every way and its details are a few pixels across.
    let outlines = polygons_from_string(include_str!("../data/karl_coin_head.txt"));
    let (inside, outside, unknown) = agrees_with_the_polygons(&outlines, 150.0, 41);
    assert!(
        inside > 1000 && outside > 1000,
        "{inside} in, {outside} out"
    );
    assert!(
        unknown > 100,
        "an outline this long passes through many pixels"
    );
    // The other real outlines, more coarsely sampled.
    for text in [
        include_str!("../data/skeletal_face_c.txt"),
        include_str!("../data/roctopus.txt"),
        include_str!("../data/thin_middle.txt"),
    ] {
        agrees_with_the_polygons(&polygons_from_string(text), 150.0, 173);
    }
}

#[test]
fn the_pixel_size_suits_the_outlines() {
    // Never finer than one unit.
    assert_eq!(good_units_per_pixel(&Rect::new(0, 0, 1000, 1000), 0.0), 1.0);
    assert_eq!(
        good_units_per_pixel(&Rect::new(0, 0, 100_000, 50_000), 150.0),
        150.0
    );
    // Too many pixels across: coarser, to fit 4096.
    assert_eq!(
        good_units_per_pixel(&Rect::new(0, 0, 1_000_000, 1_000_000), 1.0),
        244.0
    );
    // Too few: finer, toward 32 pixels on the short side.
    assert_eq!(
        good_units_per_pixel(&Rect::new(0, 0, 6400, 6400), 400.0),
        200.0
    );
    assert_eq!(good_units_per_pixel(&Rect::new(0, 0, 20, 20), 150.0), 1.0);
    // Long and thin: 32 pixels on the short side wins over the limit on the long one.
    assert_eq!(
        good_units_per_pixel(&Rect::new(0, 0, 1_000_000, 1000), 1.0),
        31.0
    );
}

#[test]
fn distance_grows_from_the_edges_to_the_middle_and_is_zero_outside() {
    let square = vec![vec![p(0, 0), p(100, 0), p(100, 100), p(0, 100)]];
    let map = DistanceMap::new(&square, polygons_bounds(&square), 1.0).unwrap();
    // A hundred pixels and a margin of three all round.
    assert_eq!(map.size(), (106, 106));
    assert_eq!(map.distance_at(p(-5, 50)), 0);
    assert_eq!(map.distance_at(p(50, 150)), 0);
    let along: Vec<i32> = [0, 10, 25, 50]
        .iter()
        .map(|x| map.distance_at(p(*x, 50)))
        .collect();
    // At the edge it is a step or two in: the pixels within a unit outside the edge count as
    // on, because a point there still counts as on the edge.
    assert!((1..=3).contains(&along[0]), "at the edge: {along:?}");
    assert!(
        along.windows(2).all(|pair| pair[0] < pair[1]),
        "it grows inward: {along:?}"
    );
    assert!(
        (50..=53).contains(&along[3]),
        "half the width at the middle: {along:?}"
    );
    // The same from the far side, to within the one pixel a point sits to one side of: a point
    // reads the pixel whose lower left corner it is.
    let (near, far) = (map.distance_at(p(10, 50)), map.distance_at(p(90, 50)));
    assert!(
        (near - far).abs() <= 1,
        "{near} from one side, {far} from the other"
    );
    assert_eq!(map.state_at(p(50, 50)), InsideState::Inside);
    assert_eq!(map.state_at(p(-5, 50)), InsideState::Outside);
    assert_eq!(map.state_at(p(0, 50)), InsideState::Unknown);
    assert_eq!(
        map.state_at(p(-1, 50)),
        InsideState::Unknown,
        "within a unit of the edge"
    );
    // Nothing to draw: no map.
    assert!(DistanceMap::new(&[], Rect::default(), 1.0).is_none());
    let line = vec![vec![p(0, 0), p(100, 0)]];
    assert!(DistanceMap::new(&line, polygons_bounds(&line), 1.0).is_none());
}

#[test]
fn a_point_at_an_edge_climbs_inward_and_a_point_in_the_middle_stays() {
    let square = vec![vec![p(0, 0), p(10_000, 0), p(10_000, 10_000), p(0, 10_000)]];
    let data = PathingData::new(square, 150.0, true);
    let (moved, to) = data.move_point_away_from_edge(p(0, 5000), 600);
    assert!(moved);
    assert!(to.x >= 600 && to.x <= 1200, "moved to {to:?}");
    assert!((to.y - 5000).abs() <= 150, "moved to {to:?}");
    // From a corner it climbs along the diagonal.
    let (moved, to) = data.move_point_away_from_edge(p(0, 0), 600);
    assert!(moved);
    assert!(
        to.x >= 400 && to.y >= 400 && (to.x - to.y).abs() <= 150,
        "moved to {to:?}"
    );
    // Already far enough in: it is left alone.
    assert_eq!(
        data.move_point_away_from_edge(p(5000, 5000), 600),
        (false, p(5000, 5000))
    );
    // With no map there is nothing to climb.
    let plain = PathingData::new(
        vec![vec![p(0, 0), p(100, 0), p(100, 100), p(0, 100)]],
        1.0,
        false,
    );
    assert_eq!(
        plain.move_point_away_from_edge(p(0, 50), 10),
        (false, p(0, 50))
    );
}
