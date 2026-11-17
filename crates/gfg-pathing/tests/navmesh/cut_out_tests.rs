// Areas cut out of a tiled mesh exactly: the mesh's edge lies on a cut-out's own edge, not a
// walker's radius short of it as round an obstacle, across a tile line as well; and a door's tick
// beside one (an area rebuild), its undoing, a whole rebuild and new cut-outs each give the mesh a
// full build with the same inputs gives, a cut-out moved through a door's tick far from the door
// as well.

use super::{p, square};
use xrpg_pathing::{Point, Polygon, Rect, Sheet, Solid, TiledNavMesh};

const SIZE: i64 = 16_000;
const TILE: i64 = 8_000;
const REACH: i64 = 300;

fn boundary() -> Polygon {
    square(
        -(REACH - 1),
        -(REACH - 1),
        SIZE + REACH - 1,
        SIZE + REACH - 1,
    )
}

fn on(tiled: &TiledNavMesh, point: Point) -> bool {
    !tiled
        .mesh()
        .polygons_containing(point, Sheet::GROUND)
        .is_empty()
}

/// A cut-out straddling the tile line x = 8 m, and a slanted one wholly inside one tile.
fn cut_outs() -> Vec<Polygon> {
    vec![
        square(7_000, 4_000, 9_500, 6_000),
        vec![p(2_000, 10_000), p(5_000, 11_000), p(3_000, 13_000)],
    ]
}

#[test]
fn an_exact_cut_out_leaves_its_edge_where_given_not_a_radius_short() {
    let tiled =
        TiledNavMesh::build_cut(&boundary(), &[], &cut_outs(), REACH, TILE).expect("it builds");
    assert_eq!(tiled.cut_outs(), cut_outs().as_slice());
    // Each side of the straddling box: a unit outside is on the mesh, a unit inside is not.
    for (outside, inside) in [
        (p(6_999, 5_000), p(7_001, 5_000)),
        (p(9_501, 5_000), p(9_499, 5_000)),
        (p(8_000, 3_999), p(8_000, 4_001)),
        (p(8_000, 6_001), p(8_000, 5_999)),
    ] {
        assert!(
            on(&tiled, outside),
            "{outside:?} beside the cut-out is walked"
        );
        assert!(!on(&tiled, inside), "{inside:?} inside the cut-out is not");
    }
    // Its corners are corners of the mesh, exactly.
    for corner in &cut_outs()[0] {
        assert!(
            tiled.mesh().vertices().contains(corner),
            "the cut-out's corner {corner:?} is a corner of the mesh"
        );
    }
    // The slanted one: two units out from the middle of each side is walked, two in is not.
    let slanted = &cut_outs()[1];
    for i in 0..slanted.len() {
        let (a, b) = (slanted[i], slanted[(i + 1) % slanted.len()]);
        let mid = p((a.x + b.x) / 2, (a.y + b.y) / 2);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length = ((dx * dx + dy * dy) as f64).sqrt();
        // The outward normal of a counter-clockwise side is to its right.
        let step = |by: f64| {
            p(
                mid.x + (dy as f64 / length * by).round() as i64,
                mid.y - (dx as f64 / length * by).round() as i64,
            )
        };
        assert!(
            on(&tiled, step(2.0)),
            "beside side {i} of the slanted cut-out"
        );
        assert!(
            !on(&tiled, step(-2.0)),
            "inside side {i} of the slanted cut-out"
        );
    }
    // The same box as an obstacle keeps the walker a radius off.
    let grown = TiledNavMesh::build(
        &boundary(),
        &[Solid::from(cut_outs()[0].clone())],
        REACH,
        TILE,
    )
    .expect("it builds");
    assert!(!on(&grown, p(6_999, 5_000)));
    assert!(on(&grown, p(7_000 - REACH - 1, 5_000)));
}

#[test]
fn a_door_tick_beside_a_cut_out_rebuilds_as_a_full_build() {
    // A wall west of the straddling cut-out with a door in it, the door its own obstacle.
    let wall = Solid::from(square(5_500, 2_000, 6_000, 8_000));
    let door = Solid::from(square(6_000, 4_500, 6_800, 5_500));
    let shut = vec![wall.clone(), door.clone()];
    let open = vec![wall.clone()];
    let door_box = [Rect::new(6_000, 4_500, 6_800, 5_500)];
    let fresh = |obstacles: &[Solid], cuts: &[Polygon]| {
        TiledNavMesh::build_cut(&boundary(), obstacles, cuts, REACH, TILE).expect("it builds")
    };

    let mut tiled = fresh(&shut, &cut_outs());
    let opened = tiled
        .rebuild_area(&open, &cut_outs(), &door_box)
        .expect("it opens");
    assert!(opened.cut > 0, "the door's tiles are cut again");
    assert_eq!(
        tiled,
        fresh(&open, &cut_outs()),
        "opened, it is the full build"
    );
    assert_eq!(
        tiled.cut_outs(),
        cut_outs().as_slice(),
        "the cut-outs are kept"
    );

    let shut_again = tiled
        .rebuild_area(&shut, &cut_outs(), &door_box)
        .expect("it shuts");
    assert_eq!(shut_again.cut, 0, "shutting takes the earlier cut back");
    assert_eq!(
        tiled,
        fresh(&shut, &cut_outs()),
        "shut, it is the full build"
    );

    tiled.rebuild(&open, &cut_outs()).expect("a whole rebuild");
    assert_eq!(
        tiled,
        fresh(&open, &cut_outs()),
        "a whole rebuild given the same cut-outs"
    );

    let moved = vec![square(7_200, 4_000, 9_500, 6_500)];
    let rebuilt = tiled.rebuild(&open, &moved).expect("new cut-outs");
    assert!(rebuilt.changed() > 0);
    assert_eq!(
        tiled,
        fresh(&open, &moved),
        "new cut-outs give the full build"
    );
    assert!(
        on(&tiled, p(7_100, 5_000)),
        "where the old cut-out was is walked"
    );
}

#[test]
fn no_cut_outs_give_the_plain_build() {
    let obstacles = vec![Solid::from(square(3_000, 3_000, 4_000, 9_000))];
    let plain = TiledNavMesh::build(&boundary(), &obstacles, REACH, TILE).expect("it builds");
    let cut = TiledNavMesh::build_cut(&boundary(), &obstacles, &[], REACH, TILE).expect("builds");
    assert_eq!(plain, cut);
    assert!(plain.cut_outs().is_empty());
}

#[test]
fn a_cut_out_moved_through_an_area_rebuild_far_from_its_area_gives_the_full_build() {
    let wall = Solid::from(square(5_500, 2_000, 6_000, 8_000));
    let door = Solid::from(square(6_000, 4_500, 6_800, 5_500));
    let shut = vec![wall.clone(), door];
    let open = vec![wall];
    let door_box = [Rect::new(6_000, 4_500, 6_800, 5_500)];
    let mut tiled =
        TiledNavMesh::build_cut(&boundary(), &shut, &cut_outs(), REACH, TILE).expect("it builds");
    // The slanted cut-out moves 8 m east, into tiles the door's area does not reach.
    let mut moved = cut_outs();
    for point in &mut moved[1] {
        *point = p(point.x + 8_000, point.y);
    }
    tiled
        .rebuild_area(&open, &moved, &door_box)
        .expect("it rebuilds");
    let fresh =
        TiledNavMesh::build_cut(&boundary(), &open, &moved, REACH, TILE).expect("it builds");
    assert_eq!(tiled, fresh, "the area rebuild is the full build");
    assert_eq!(tiled.cut_outs(), moved.as_slice());
    assert!(on(&tiled, p(3_000, 11_000)), "where it was is walked");
    assert!(!on(&tiled, p(11_000, 11_000)), "where it is now is not");
}
