// The mesh: built from outlines, it covers exactly the walkable region with convex polygons that
// share whole edges, and the same outlines in any order give the same mesh.

use super::{box_field, mesh_twice_area, square, twice_area};
use xrpg_pathing::nav_region::walkable_region;
use xrpg_pathing::NavMesh;

fn assert_well_formed(mesh: &NavMesh) {
    for (index, polygon) in mesh.polygons().iter().enumerate() {
        let points = mesh.polygon_points(index);
        let n = points.len();
        assert!(n >= 3);
        for i in 0..n {
            let (a, b, c) = (points[i], points[(i + 1) % n], points[(i + 2) % n]);
            let turn = (b.x - a.x) as i128 * (c.y - a.y) as i128
                - (b.y - a.y) as i128 * (c.x - a.x) as i128;
            assert!(turn >= 0, "polygon {index} is not convex at {b:?}");
        }
        assert!(
            twice_area(&points) > 0,
            "polygon {index} is not counter-clockwise"
        );
        for (i, neighbour) in polygon.neighbours.iter().enumerate() {
            if let Some(other) = *neighbour {
                let (a, b) = (polygon.corners[i], polygon.corners[(i + 1) % n]);
                let theirs = &mesh.polygons()[other];
                let m = theirs.corners.len();
                let back = (0..m)
                    .find(|&k| theirs.corners[k] == b && theirs.corners[(k + 1) % m] == a)
                    .expect("a neighbour shares the edge the other way round");
                assert_eq!(theirs.neighbours[back], Some(index));
                assert_eq!(theirs.region, polygon.region);
            }
        }
    }
}

#[test]
fn a_room_with_a_pillar_is_covered_exactly_by_convex_polygons() {
    let room = [square(0, 0, 10_000, 10_000)];
    let pillar = [square(4_000, 4_000, 6_000, 6_000)];
    let mesh = NavMesh::build(&room, &pillar, 0).unwrap();
    assert_well_formed(&mesh);
    assert_eq!(mesh_twice_area(&mesh), 2 * (100_000_000 - 4_000_000));
    assert_eq!(mesh.region_count(), 1);
    // A square ring needs four convex pieces at the least; the merge finds four.
    assert_eq!(mesh.polygons().len(), 4);
}

#[test]
fn an_empty_room_is_one_polygon_kept_the_walkers_radius_from_its_walls() {
    let mesh = NavMesh::build(&[square(0, 0, 1_000, 1_000)], &[], 100).unwrap();
    assert_eq!(mesh.polygons().len(), 1);
    assert_eq!(mesh.polygon_points(0), square(100, 100, 900, 900));
}

#[test]
fn obstacles_grow_by_the_radius_with_squared_corners() {
    let mesh = NavMesh::build(
        &[square(0, 0, 10_000, 10_000)],
        &[square(4_000, 4_000, 6_000, 6_000)],
        500,
    )
    .unwrap();
    assert_well_formed(&mesh);
    // The room's inside corners stay square; the pillar's outside corners are cut across at the
    // radius, so it blocks more than a round body would and less than a mitre.
    let blocked = 9_000i128 * 9_000 - mesh_twice_area(&mesh) / 2;
    let round = 2_000 * 2_000 + 4 * 2_000 * 500 + 785_398;
    let mitre = 3_000 * 3_000;
    assert!(round < blocked && blocked < mitre - 4 * 40_000, "{blocked}");
}

#[test]
fn rooms_with_no_way_between_them_are_separate_regions() {
    let rooms = [square(0, 0, 1_000, 1_000), square(2_000, 0, 3_000, 1_000)];
    let mesh = NavMesh::build(&rooms, &[], 0).unwrap();
    assert_eq!(mesh.region_count(), 2);
    // A wall across one room splits it too.
    let mesh = NavMesh::build(
        &[square(0, 0, 1_000, 1_000)],
        &[square(400, -10, 600, 1_010)],
        0,
    )
    .unwrap();
    assert_eq!(mesh.region_count(), 2);
    assert_well_formed(&mesh);
}

#[test]
fn a_region_blocked_everywhere_gives_an_empty_mesh() {
    let mesh = NavMesh::build(
        &[square(0, 0, 1_000, 1_000)],
        &[square(-10, -10, 1_010, 1_010)],
        0,
    )
    .unwrap();
    assert!(mesh.polygons().is_empty());
    assert_eq!(mesh.region_count(), 0);
}

#[test]
fn a_random_field_is_covered_exactly_and_the_same_mesh_comes_back_for_any_order_of_obstacles() {
    let boundary = [square(0, 0, 100_000, 100_000)];
    let field = box_field(7, 100_000, 12);
    let mesh = NavMesh::build(&boundary, &field, 300).unwrap();
    assert_well_formed(&mesh);
    let region: i128 = walkable_region(&boundary, &field, 300)
        .iter()
        .map(|r| twice_area(r))
        .sum();
    assert_eq!(mesh_twice_area(&mesh), region);

    assert_eq!(NavMesh::build(&boundary, &field, 300).unwrap(), mesh);
    let mut shuffled = field.clone();
    shuffled.reverse();
    shuffled.rotate_left(17);
    for outline in shuffled.iter_mut() {
        outline.rotate_left(1);
    }
    assert_eq!(NavMesh::build(&boundary, &shuffled, 300).unwrap(), mesh);
}

#[test]
fn obstacles_touching_and_overlapping_one_another_are_one_blocked_area() {
    let boundary = [square(0, 0, 10_000, 10_000)];
    let obstacles = [
        square(1_000, 1_000, 3_000, 3_000),
        square(3_000, 2_000, 5_000, 4_000),
        square(4_000, 3_000, 6_000, 6_000),
    ];
    let mesh = NavMesh::build(&boundary, &obstacles, 0).unwrap();
    assert_well_formed(&mesh);
    let blocked = 2 * (4_000_000i128 + 4_000_000 + 6_000_000 - 1_000_000);
    assert_eq!(mesh_twice_area(&mesh), 2 * 100_000_000 - blocked);
}
