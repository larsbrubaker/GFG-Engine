// Finding the polygons a point is in by the mesh's grid gives what testing every polygon in
// order gives: at random points, at every corner and the middle of every edge (where a point is
// in two or more polygons), outside the mesh's box, and on a tiled mesh before and after a
// rebuild re-cuts some of its tiles.

use super::{box_field, square, Lcg};
use xrpg_pathing::{NavMesh, Point, Polygon, Sheet, Solid, TiledNavMesh};

/// The polygons holding `point`, found by testing every one in order.
fn every_polygon_holding(mesh: &NavMesh, point: Point) -> Vec<usize> {
    (0..mesh.polygons().len())
        .filter(|&p| mesh.contains(p, point))
        .collect()
}

/// Asks `mesh` where each of a spread of points is and holds the answer to the full walk's;
/// returns how many points were in at least two polygons, and how many in none.
fn agrees_everywhere(mesh: &NavMesh, size: i64, seed: u64) -> (usize, usize) {
    let mut points = Vec::new();
    let mut random = Lcg(seed);
    // Random points over the field and a margin round it.
    for _ in 0..4_000 {
        points.push(Point::new(
            random.below(size + 2_000) - 1_000,
            random.below(size + 2_000) - 1_000,
        ));
    }
    for polygon in 0..mesh.polygons().len() {
        let corners = mesh.polygon_points(polygon);
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            points.push(a);
            points.push(Point::new((a.x + b.x) / 2, (a.y + b.y) / 2));
        }
    }
    let (mut shared, mut off) = (0, 0);
    for point in points {
        let found = mesh.polygons_containing(point, Sheet::GROUND);
        assert_eq!(found, every_polygon_holding(mesh, point), "{point:?}");
        shared += usize::from(found.len() >= 2);
        off += usize::from(found.is_empty());
    }
    (shared, off)
}

#[test]
fn the_grid_finds_the_polygons_every_polygon_tested_in_order_finds() {
    let size = 20_000;
    let field = box_field(5, size, 8);
    let mesh = NavMesh::build(&[square(0, 0, size, size)], &field, 150).expect("the mesh builds");
    assert!(mesh.polygons().len() > 50, "{}", mesh.polygons().len());
    let (shared, off) = agrees_everywhere(&mesh, size, 41);
    assert!(
        shared > 100,
        "only {shared} points on a shared edge or corner"
    );
    assert!(off > 100, "only {off} points off the mesh");
    // A clone answers from the same grid.
    let copy = mesh.clone();
    agrees_everywhere(&copy, size, 43);
    // An empty mesh holds no point.
    assert!(NavMesh::default()
        .polygons_containing(Point::new(0, 0), Sheet::GROUND)
        .is_empty());
}

#[test]
fn a_tiled_mesh_re_cut_where_an_obstacle_moved_is_located_afresh() {
    let size = 24_000;
    let reach = 300;
    let boundary: Polygon = square(
        -(reach - 1),
        -(reach - 1),
        size + reach - 1,
        size + reach - 1,
    );
    let mut field = box_field(17, size, 6);
    let solids =
        |field: &[Polygon]| -> Vec<Solid> { field.iter().cloned().map(Solid::from).collect() };
    let mut tiled = TiledNavMesh::build(&boundary, &solids(&field), reach, 6_000)
        .expect("the tiled mesh builds");
    agrees_everywhere(tiled.mesh(), size, 47);
    // A box moved across the field: the tiles it left and the ones it reached are cut again.
    let moved = field.remove(0);
    field.push(
        moved
            .iter()
            .map(|p| Point::new(p.x + 9_000, p.y + 7_000))
            .collect(),
    );
    let rebuilt = tiled.rebuild(&solids(&field), &[]).expect("the rebuild");
    assert!(rebuilt.changed() > 0, "nothing was cut again");
    agrees_everywhere(tiled.mesh(), size, 53);
}
