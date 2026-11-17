// Awkward outlines: holes sharing an edge with the outer loop, obstacles touching at a point,
// clockwise obstacles (solid whatever their winding, holes only where stated), turned props whose rounded outlines cross, narrow diagonal gaps, and
// points far outside any level.

use super::{g, mesh_twice_area, p, plan, square, twice_area, Lcg};
use xrpg_pathing::nav_region::walkable_region;
use xrpg_pathing::{MeshSearch, NavMesh, Point, Polygon, SearchError, Solid};

fn region_twice_area(boundary: &[Polygon], obstacles: &[Polygon], radius: i64) -> i128 {
    walkable_region(boundary, obstacles, radius)
        .iter()
        .map(|r| twice_area(r))
        .sum()
}

#[test]
fn an_obstacle_sharing_the_rooms_wall_is_not_walkable() {
    let room = [square(0, 0, 40, 40)];
    let ledge = [square(29, 30, 40, 31)];
    let mesh = NavMesh::build(&room, &ledge, 0).unwrap();
    assert_eq!(mesh_twice_area(&mesh), 2 * (1_600 - 11));
    assert!(MeshSearch::new(&mesh)
        .find_route(g(p(35, 35)), g(p(35, 25)))
        .unwrap()
        .points
        .iter()
        .all(|(q, _)| q.x <= 29 || q.x == 35));

    // The same region handed in directly: a hole sharing part of the outer loop's edge.
    let region = vec![
        square(0, 0, 40, 40),
        vec![p(30, 29), p(30, 31), p(40, 31), p(40, 29)],
    ];
    let mesh = NavMesh::from_region(&region).unwrap();
    assert_eq!(
        mesh_twice_area(&mesh),
        region.iter().map(|r| twice_area(r)).sum::<i128>()
    );
}

/// Random rectangles and triangles, some on a coarse grid so they share edges and corners.
fn mixed_field(random: &mut Lcg, size: i64, gridded: bool) -> Vec<Polygon> {
    let grid = if gridded { size / 20 } else { 1 };
    let snap = |v: i64| v / grid * grid;
    let mut obstacles = Vec::new();
    for _ in 0..3 + random.below(10) {
        if random.below(3) < 2 {
            let (x, y) = (snap(random.below(size)), snap(random.below(size)));
            let w = snap(grid + random.below(size / 3)).max(grid);
            let h = snap(grid + random.below(size / 3)).max(grid);
            obstacles.push(square(x, y, (x + w).min(size + 10), (y + h).min(size + 10)));
        } else {
            let a = p(random.below(size), random.below(size));
            let b = p(
                a.x + random.below(size / 3) + 1,
                a.y + random.below(size / 6),
            );
            let c = p(
                a.x + random.below(size / 6),
                a.y + random.below(size / 3) + 1,
            );
            obstacles.push(vec![a, b, c]);
        }
    }
    obstacles
}

#[test]
fn on_many_random_fields_the_mesh_covers_exactly_the_walkable_region() {
    for seed in 0..300u64 {
        let mut random = Lcg(seed * 7_919 + 1);
        let size = [40, 200, 2_000, 10_000][(seed % 4) as usize];
        let obstacles = mixed_field(&mut random, size, seed % 3 == 0);
        let radius = [0, (size / 40).max(1), size / 100][(seed % 3) as usize];
        let boundary = [square(0, 0, size, size)];
        let mesh = NavMesh::build(&boundary, &obstacles, radius)
            .unwrap_or_else(|e| panic!("field {seed}: {e}"));
        assert_eq!(
            mesh_twice_area(&mesh),
            region_twice_area(&boundary, &obstacles, radius),
            "field {seed}"
        );
    }
}

/// 400 rectangles of 4 cm to 3 m turned at random, on a 1 mm grid, over a 100 m field.
fn turned_props(seed: u64) -> Vec<Polygon> {
    let mut random = Lcg(seed + 99);
    let size = 100_000;
    (0..400)
        .map(|_| {
            let (cx, cy) = (random.below(size) as f64, random.below(size) as f64);
            let (w, h) = (
                20.0 + random.below(1_500) as f64,
                20.0 + random.below(1_500) as f64,
            );
            let angle = random.below(3_600) as f64 / 3_600.0 * std::f64::consts::TAU;
            let (c, s) = (angle.cos(), angle.sin());
            [(-w, -h), (w, -h), (w, h), (-w, h)]
                .iter()
                .map(|&(x, y)| {
                    p(
                        (cx + x * c - y * s).round() as i64,
                        (cy + x * s + y * c).round() as i64,
                    )
                })
                .collect()
        })
        .collect()
}

/// Builds `seeds` turned-prop fields at radius 0 and 300: every one builds, and the mesh covers
/// exactly the region's area except where `nav_repair` bent edges that crossed, where a sliver
/// under a unit wide can lie on the other side.
fn turned_props_build(seeds: std::ops::Range<u64>) {
    let boundary = [square(0, 0, 100_000, 100_000)];
    let (mut builds, mut differing, mut worst) = (0, 0, 0i128);
    for seed in seeds {
        let props = turned_props(seed);
        for radius in [0, 300] {
            let mesh = NavMesh::build(&boundary, &props, radius)
                .unwrap_or_else(|e| panic!("field {seed} radius {radius}: {e}"));
            let difference = mesh_twice_area(&mesh) - region_twice_area(&boundary, &props, radius);
            builds += 1;
            if difference != 0 {
                differing += 1;
                worst = worst.max(difference.abs());
            }
        }
    }
    println!(
        "{builds} builds; {differing} differ in area, by at most {worst} (twice the square units)"
    );
    assert!(
        differing * 100 <= builds,
        "{differing} of {builds} builds differ in area"
    );
    assert!(
        worst <= 100,
        "a difference of {worst} is more than a sliver"
    );
}

#[test]
fn turned_props_always_build_and_cover_the_walkable_region() {
    // Field 44 is one whose rounded outlines crossed.
    turned_props_build(30..50);
}

/// The full 600 builds, several seconds: `cargo nextest run --workspace --test navmesh
/// --run-ignored only --no-capture turned_props`.
#[test]
#[ignore]
fn six_hundred_turned_prop_fields_always_build_and_cover_the_walkable_region() {
    turned_props_build(0..300);
}

#[test]
fn obstacles_touching_at_a_corner_leave_no_way_through_the_point() {
    let room = [square(0, 0, 40, 40)];
    let mesh = NavMesh::build(&room, &[square(10, 10, 20, 20), square(20, 20, 30, 30)], 0).unwrap();
    let search = MeshSearch::new(&mesh);
    for (start, goal) in [(p(12, 25), p(28, 15)), (p(12, 22), p(25, 18))] {
        let route = search.find_route(g(start), g(goal)).unwrap();
        assert!(route.goal_reached);
        assert!(
            !plan(&route).contains(&p(20, 20)),
            "through the touch: {route:?}"
        );
    }

    // A pocket closed only where two walls touch at a corner cannot be reached, and says so.
    let mesh = NavMesh::build(&room, &[square(0, 10, 10, 12), square(10, 0, 12, 10)], 0).unwrap();
    assert_eq!(mesh.region_count(), 2);
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(5, 5)), g(p(30, 30)))
        .unwrap();
    assert!(!route.goal_reached);
    assert!(
        plan(&route).iter().all(|q| q.x <= 10 && q.y <= 10),
        "{route:?}"
    );
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(30, 30)), g(p(5, 5)))
        .unwrap();
    assert!(!route.goal_reached);
}

#[test]
fn a_clockwise_obstacle_blocks_as_a_counter_clockwise_one_does() {
    let room = [square(0, 0, 10_000, 10_000)];
    let mut clockwise = square(4_000, 4_000, 6_000, 6_000);
    clockwise.reverse();
    let overlapping = square(5_000, 5_000, 7_000, 7_000);
    let mesh = NavMesh::build(&room, &[clockwise, overlapping], 0).unwrap();
    let blocked = 2 * (4_000_000i128 + 4_000_000 - 1_000_000);
    assert_eq!(mesh_twice_area(&mesh), 2 * 100_000_000 - blocked);
}

#[test]
fn a_walker_fits_between_the_corners_of_two_turned_props_with_room_for_its_body() {
    // Two diamonds pointing at each other across the room, each touching a wall, so the only way
    // from the south half to the north is the 700 mm between their tips: room enough for a
    // walker 600 mm across.
    let room = [square(0, 0, 10_000, 10_000)];
    let diamond = |cx: i64, half: i64| -> Polygon {
        vec![
            p(cx, 5_000 - half),
            p(cx + half, 5_000),
            p(cx, 5_000 + half),
            p(cx - half, 5_000),
        ]
    };
    let props = [diamond(2_500, 2_500), diamond(7_850, 2_150)];
    let mesh = NavMesh::build(&room, &props, 300).unwrap();
    assert_eq!(mesh.region_count(), 1);
    let route = MeshSearch::new(&mesh)
        .find_route(g(p(5_350, 1_000)), g(p(5_350, 9_000)))
        .unwrap();
    assert!(route.goal_reached);
}

#[test]
fn a_start_or_goal_too_far_out_is_refused() {
    let mesh = NavMesh::build(&[square(0, 0, 1_000, 1_000)], &[], 0).unwrap();
    let search = MeshSearch::new(&mesh);
    let far = Point::new(i64::MIN, 5);
    assert_eq!(
        search.find_route(g(far), g(p(5, 5))),
        Err(SearchError::OutOfRange(far))
    );
    assert_eq!(
        search.find_route(g(p(5, 5)), g(far)),
        Err(SearchError::OutOfRange(far))
    );
}

#[test]
fn a_yard_stated_as_a_hole_is_left_open_whatever_its_winding() {
    // A ring of walls as one outline: the outer edge, and the yard inside it as its hole.
    let room = [square(0, 0, 10_000, 10_000)];
    let open = 2 * (100_000_000 - (36_000_000 - 16_000_000));
    for reversed in [false, true] {
        let mut yard = square(3_000, 3_000, 7_000, 7_000);
        if reversed {
            yard.reverse();
        }
        let ring = Solid {
            outer: square(2_000, 2_000, 8_000, 8_000),
            holes: vec![yard],
        };
        let mesh = NavMesh::build_of_solids(&room, &[ring], 0).unwrap();
        assert_eq!(mesh_twice_area(&mesh), open, "reversed: {reversed}");
        assert_eq!(mesh.region_count(), 2);
    }
    // The same ring as four walls, joined by nothing: the yard is ground none of them covers.
    let walls = [
        square(2_000, 2_000, 8_000, 3_000),
        square(2_000, 7_000, 8_000, 8_000),
        square(2_000, 3_000, 3_000, 7_000),
        square(7_000, 3_000, 8_000, 7_000),
    ];
    let mesh = NavMesh::build(&room, &walls, 0).unwrap();
    assert_eq!(mesh_twice_area(&mesh), open);
    assert_eq!(mesh.region_count(), 2);
}

#[test]
fn a_mirrored_crate_wholly_on_a_pond_blocks_and_a_hole_opens_only_its_own_obstacle() {
    let room = [square(0, 0, 10_000, 10_000)];
    let pond = square(2_000, 2_000, 8_000, 8_000);
    let mut crate_ = square(4_000, 4_000, 5_000, 5_000);
    crate_.reverse();
    let mesh = NavMesh::build(&room, &[pond.clone(), crate_.clone()], 0).unwrap();
    assert_eq!(mesh_twice_area(&mesh), 2 * (100_000_000 - 36_000_000));
    // A crate in a walled yard: the yard's hole does not open the crate.
    let ring = Solid {
        outer: pond,
        holes: vec![square(3_000, 3_000, 7_000, 7_000)],
    };
    let mesh = NavMesh::build_of_solids(&room, &[ring, Solid::from(crate_)], 0).unwrap();
    assert_eq!(
        mesh_twice_area(&mesh),
        2 * (100_000_000 - (36_000_000 - 16_000_000) - 1_000_000)
    );
}
