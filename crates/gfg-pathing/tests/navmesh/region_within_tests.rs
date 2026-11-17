// A raised surface's region (`nav_region::region_within`): its own outline kept exactly where it
// is, with no shrinking, a corner lying straight along an edge kept, its stated holes left out,
// and what stands in the way on it grown by the walker's radius and taken away.

use super::{p, square};
use xrpg_pathing::nav_region::region_within;
use xrpg_pathing::{NavMesh, Point, Sheet, Solid};

fn on(mesh: &NavMesh, point: Point) -> bool {
    !mesh.polygons_containing(point, Sheet::GROUND).is_empty()
}

#[test]
fn the_outline_is_kept_exactly_and_what_is_in_the_way_is_grown() {
    // A corner straight along the south edge, where a lip's chain would put one.
    let mut outline = square(0, 0, 10_000, 10_000);
    outline.insert(1, p(5_000, 0));
    let post = Solid::from(square(4_000, 4_000, 6_000, 6_000));
    let region = region_within(&[Solid::from(outline)], &[post], 300);
    let mesh = NavMesh::from_region(&region).expect("a mesh");
    for corner in [
        p(0, 0),
        p(5_000, 0),
        p(10_000, 0),
        p(10_000, 10_000),
        p(0, 10_000),
    ] {
        assert!(mesh.vertices().contains(&corner), "{corner:?} is kept");
    }
    assert!(
        on(&mesh, p(1, 1)) && on(&mesh, p(9_999, 9_999)),
        "not shrunk"
    );
    assert!(on(&mesh, p(3_699, 5_000)) && !on(&mesh, p(3_701, 5_000)));
    assert!(on(&mesh, p(5_000, 6_301)) && !on(&mesh, p(5_000, 6_299)));
}

#[test]
fn nothing_in_the_way_gives_the_outline_and_its_holes_are_left_out() {
    let outline = Solid {
        outer: square(0, 0, 8_000, 4_000),
        holes: vec![square(2_000, 1_000, 3_000, 2_000)],
    };
    let region = region_within(&[outline], &[], 300);
    let mesh = NavMesh::from_region(&region).expect("a mesh");
    assert!(on(&mesh, p(1_999, 1_500)) && !on(&mesh, p(2_500, 1_500)));
    assert!(on(&mesh, p(8_000, 4_000)), "its corner, exactly");
    assert!(!on(&mesh, p(8_001, 2_000)), "nothing past it");
}
