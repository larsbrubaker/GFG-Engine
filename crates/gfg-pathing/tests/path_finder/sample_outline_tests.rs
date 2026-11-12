// The outlines MatterSlice's tests carry from real prints (`tests/data`), each with a start and
// an end that once gave a bad route. As there, every one is routed twice: plainly with no
// distance map, and optimized with an inset and the distance map; both routes must exist and
// stay inside the outlines.

use xrpg_pathing::{polygons_from_string, PathFinder, Point};

fn route_stays_inside(outline: &str, start: (i64, i64), end: (i64, i64)) {
    let boundary = polygons_from_string(outline);
    assert!(!boundary.is_empty(), "the outline did not read");
    let (start, end) = (Point::new(start.0, start.1), Point::new(end.0, end.1));

    let mut plain = PathFinder::new(&boundary, 0, None, false);
    let path = plain
        .create_path_inside_boundary(start, end, false)
        .expect("a plain route");
    assert!(
        plain.all_path_segments_are_inside_outlines(&path, start, end),
        "the plain route leaves the outlines: {path:?}"
    );

    let mut eased = PathFinder::new(&boundary, 600, None, true);
    let path = eased
        .create_path_inside_boundary(start, end, true)
        .expect("an optimized route");
    assert!(
        eased.all_path_segments_are_inside_outlines(&path, start, end),
        "the optimized route leaves the outlines: {path:?}"
    );
}

#[test]
fn thin_middle_from_the_sample_models() {
    route_stays_inside(
        include_str!("../data/thin_middle.txt"),
        (178000, 64600),
        (177700, 49000),
    );
}

#[test]
fn small_ab_text() {
    route_stays_inside(
        include_str!("../data/small_ab_text.txt"),
        (102125, 96835),
        (104770, 101569),
    );
}

#[test]
fn layers_of_a_skeletal_face() {
    route_stays_inside(
        include_str!("../data/skeletal_face_a.txt"),
        (155001, 39529),
        (138209, 64104),
    );
    route_stays_inside(
        include_str!("../data/skeletal_face_b.txt"),
        (59966, 105138),
        (72176, 96073),
    );
    let layer = include_str!("../data/skeletal_face_c.txt");
    route_stays_inside(layer, (135177, 107718), (64040, 97859));
    route_stays_inside(layer, (79439, 94082), (137615, 112153));
    route_stays_inside(layer, (145465, 139640), (133698, 104384));
    route_stays_inside(
        include_str!("../data/skeletal_face_d.txt"),
        (119160, 104727),
        (111711, 91412),
    );
}

#[test]
fn small_shapes_after_optimizing() {
    route_stays_inside(
        include_str!("../data/small_shapes_a.txt"),
        (84590, 89182),
        (85070, 90966),
    );
    route_stays_inside(
        include_str!("../data/small_shapes_c.txt"),
        (205084, 78424),
        (213725, 47315),
    );
}

#[test]
fn karl_coin_head() {
    route_stays_inside(
        include_str!("../data/karl_coin_head.txt"),
        (100017, 114113),
        (98067, 109177),
    );
}

// Two cases the original keeps switched off. They are kept, and run, so that it shows when the
// path finder comes to handle them.
#[test]
fn the_roctopus_layer_the_original_leaves_switched_off() {
    route_stays_inside(
        include_str!("../data/roctopus.txt"),
        (153099, 78023),
        (153104, 77984),
    );
}

#[test]
fn the_small_shape_the_original_leaves_switched_off() {
    route_stays_inside(
        include_str!("../data/small_shapes_b.txt"),
        (83319, 87278),
        (86711, 90660),
    );
}
