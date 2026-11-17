// The search roots only where a shortest route can turn (`MeshSearch::find_route`), checked
// against the search rooting at every outline corner in view with each root looking every way
// (`find_route_rooting_everywhere`): on fields of boxes, of tilted triangles and of boxes that
// touch at their corners, every route is as long, by far fewer nodes, and the same each time; the
// search setup a mesh keeps from its first search changes neither the mesh nor its routes.

use super::{box_field, g, p, square, Lcg};
use xrpg_pathing::{MeshSearch, NavMesh, Point, Polygon, Sheet, Solid, TiledNavMesh};

/// Triangles at every angle, one in each cell of a grid, some cells left empty.
fn triangle_field(seed: u64, size: i64, cells: i64) -> Vec<Polygon> {
    let mut random = Lcg(seed);
    let cell = size / cells;
    let mut triangles = Vec::new();
    for row in 0..cells {
        for column in 0..cells {
            if random.below(5) == 0 {
                continue;
            }
            let (x0, y0) = (column * cell + cell / 10, row * cell + cell / 10);
            let span = cell * 8 / 10;
            let mut corner = || p(x0 + random.below(span), y0 + random.below(span));
            let (a, b, c) = (corner(), corner(), corner());
            let turn = (b.x - a.x) as i128 * (c.y - a.y) as i128
                - (b.y - a.y) as i128 * (c.x - a.x) as i128;
            match turn.cmp(&0) {
                std::cmp::Ordering::Greater => triangles.push(vec![a, b, c]),
                std::cmp::Ordering::Less => triangles.push(vec![a, c, b]),
                std::cmp::Ordering::Equal => {}
            }
        }
    }
    triangles
}

/// Boxes on a checkerboard, each touching its diagonal neighbours at a corner: points a walker
/// cannot pass through.
fn touching_field(size: i64, cells: i64) -> Vec<Polygon> {
    let cell = size / cells;
    (0..cells)
        .flat_map(|row| (0..cells).map(move |column| (row, column)))
        .filter(|(row, column)| (row + column) % 2 == 0 && (row * 7 + column * 3) % 5 != 0)
        .map(|(row, column)| {
            square(
                column * cell,
                row * cell,
                (column + 1) * cell,
                (row + 1) * cell,
            )
        })
        .collect()
}

/// Asks both searches `queries` random questions over the field; returns the nodes each made.
fn compare(size: i64, field: &[Polygon], queries: usize, seed: u64) -> (usize, usize) {
    let mesh = NavMesh::build(&[square(0, 0, size, size)], field, 0).unwrap();
    let search = MeshSearch::new(&mesh);
    let mut random = Lcg(seed);
    let (mut asked, mut attempts, mut narrow, mut wide) = (0, 0, 0, 0);
    while asked < queries && attempts < queries * 20 {
        attempts += 1;
        let start = Point::new(random.below(size), random.below(size));
        let goal = Point::new(random.below(size), random.below(size));
        if search.polygons_containing(start, Sheet::GROUND).is_empty() {
            continue;
        }
        let route = search.find_route(g(start), g(goal)).unwrap();
        let every = search
            .find_route_rooting_everywhere(g(start), g(goal))
            .unwrap();
        assert_eq!(route.goal_reached, every.goal_reached);
        assert!(
            (route.length - every.length).abs() <= 1e-9 * every.length.max(1.0),
            "from {start:?} to {goal:?}: {} against {} rooting everywhere ({:?} against {:?})",
            route.length,
            every.length,
            route.points,
            every.points
        );
        assert_eq!(
            search.find_route(g(start), g(goal)).unwrap(),
            route,
            "the same twice"
        );
        narrow += route.nodes;
        wide += every.nodes;
        asked += 1;
    }
    assert_eq!(asked, queries, "too few starts on the field");
    (narrow, wide)
}

#[test]
fn on_a_field_of_boxes_every_route_is_as_short_as_rooting_everywhere() {
    let (narrow, wide) = compare(100_000, &box_field(3, 100_000, 10), 300, 11);
    assert!(narrow * 2 < wide, "{narrow} nodes against {wide}");
}

#[test]
fn on_a_field_of_tilted_triangles_every_route_is_as_short_as_rooting_everywhere() {
    let (narrow, wide) = compare(100_000, &triangle_field(5, 100_000, 9), 300, 13);
    assert!(narrow * 3 < wide * 2, "{narrow} nodes against {wide}");
}

#[test]
fn where_obstacles_touch_at_corners_every_route_is_as_short_as_rooting_everywhere() {
    compare(80_000, &touching_field(80_000, 8), 300, 17);
}

/// Pairs of triangles meeting point to point, so mesh polygons have a straight angle (half a
/// turn) at outline corners: a corner's view there is cut to the polygon's angle, and the far
/// edge ending exactly opposite one of its rays must still be looked through.
pub fn bowtie_field() -> Vec<Polygon> {
    let mut field = Vec::new();
    for i in 0..6 {
        for j in 0..6 {
            let (x, y) = (4_000 + 12_000 * i, 4_000 + 12_000 * j);
            field.push(vec![p(x, y), p(x + 8_000, y + 4_000), p(x, y + 8_000)]);
            field.push(vec![
                p(x + 8_000, y + 4_000),
                p(x + 12_000, y),
                p(x + 12_000, y + 8_000),
            ]);
        }
    }
    field
}

#[test]
fn a_route_looks_past_a_corner_where_a_polygon_runs_straight_on() {
    let mesh = NavMesh::build(&[square(0, 0, 80_000, 80_000)], &bowtie_field(), 0).unwrap();
    let search = MeshSearch::new(&mesh);
    let (start, goal) = (p(76_000, 16_000), p(73_828, 1_420));
    let route = search.find_route(g(start), g(goal)).unwrap();
    // Down to the triangle's corner, then straight to the goal.
    let shortest = 12_000.0 + (2_172f64 * 2_172.0 + 2_580.0 * 2_580.0).sqrt();
    assert!(
        (route.length - shortest).abs() < 1e-6,
        "{} by {:?}, not {shortest}",
        route.length,
        route.points
    );
    compare(80_000, &bowtie_field(), 300, 19);
}

#[test]
fn on_boxes_in_tiles_every_route_is_as_short_as_rooting_everywhere() {
    // 4 m boxes on 4 m positions, some meeting side to side or corner to corner, cut in 16 m
    // tiles: tile lines through box corners give polygons running straight on past them.
    let (size, mut random) = (64_000, Lcg(5));
    let mut field = Vec::new();
    for row in 0..size / 4_000 {
        for column in 0..size / 4_000 {
            if random.below(3) == 0 {
                let (x, y) = (column * 4_000, row * 4_000);
                field.push(square(x, y, x + 4_000, y + 4_000));
            }
        }
    }
    let solids: Vec<Solid> = field.into_iter().map(Solid::from).collect();
    let tiled = TiledNavMesh::build(&square(0, 0, size, size), &solids, 0, 16_000).unwrap();
    let search = MeshSearch::new(tiled.mesh());
    let mut asked = 0;
    while asked < 400 {
        let (start, goal) = (
            p(random.below(size), random.below(size)),
            p(random.below(size), random.below(size)),
        );
        if search.polygons_containing(start, Sheet::GROUND).is_empty() {
            continue;
        }
        let (route, every) = (
            search.find_route(g(start), g(goal)).unwrap(),
            search
                .find_route_rooting_everywhere(g(start), g(goal))
                .unwrap(),
        );
        assert!(
            (route.length - every.length).abs() <= 1e-9 * every.length.max(1.0),
            "from {start:?} to {goal:?}: {} by {:?} against {} rooting everywhere",
            route.length,
            route.points,
            every.length
        );
        asked += 1;
    }
}

#[test]
fn a_searched_mesh_equals_an_unsearched_one_and_its_copies_route_the_same() {
    let build = || {
        NavMesh::build(
            &[square(0, 0, 100_000, 100_000)],
            &triangle_field(5, 100_000, 9),
            0,
        )
        .unwrap()
    };
    let (searched, fresh) = (build(), build());
    let (start, goal) = (p(1_000, 1_000), p(99_000, 98_000));
    let route = MeshSearch::new(&searched)
        .find_route(g(start), g(goal))
        .unwrap();
    // The setup the search made and the mesh keeps is no part of what the mesh is.
    assert_eq!(searched, fresh);
    assert_eq!(format!("{searched:?}"), format!("{fresh:?}"));
    let copy = searched.clone();
    let mut random = Lcg(23);
    for _ in 0..200 {
        let (start, goal) = (
            p(random.below(100_000), random.below(100_000)),
            p(random.below(100_000), random.below(100_000)),
        );
        let first = MeshSearch::new(&fresh).find_route(g(start), g(goal));
        assert_eq!(
            MeshSearch::new(&searched).find_route(g(start), g(goal)),
            first
        );
        assert_eq!(MeshSearch::new(&copy).find_route(g(start), g(goal)), first);
    }
    assert_eq!(
        MeshSearch::new(&fresh)
            .find_route(g(start), g(goal))
            .unwrap(),
        route
    );
}
