// Sheets that lie over one another in plan, joined only along stated seams
// (`NavMesh::from_sheets`): a spiral ramp walked round and up, a bridge over a path that neither
// route touches the other on, a seam crossed mid-route, and the same mesh and routes from the
// input in any order.

use super::{g, p, square, Lcg};
use xrpg_pathing::{MeshInputError, MeshSearch, NavMesh, Point, Polygon, Seam, Sheet};

/// The ring round a pillar from (1000, 1000) to (2000, 2000), inside (0, 0) to (3000, 3000), in
/// the order a walker goes round it counter-clockwise from the south-west: every piece but the
/// west side, which is where one turn steps up to the next.
fn turn_pieces() -> Vec<Polygon> {
    vec![
        square(0, 0, 1_000, 1_000),         // south-west
        square(1_000, 0, 2_000, 1_000),     // south
        square(2_000, 0, 3_000, 1_000),     // south-east
        square(2_000, 1_000, 3_000, 2_000), // east
        square(2_000, 2_000, 3_000, 3_000), // north-east
        square(1_000, 2_000, 2_000, 3_000), // north
        square(0, 2_000, 1_000, 3_000),     // north-west
    ]
}

/// A spiral ramp of three turns stacked over one another, each turn a sheet (0, 2 and 4), each
/// step up between two turns a landing on the west side with a sheet of its own (1 and 3), joined
/// to the turn below at its north-west piece and to the turn above at its south-west piece.
fn spiral() -> (Vec<(Sheet, Polygon)>, Vec<Seam>) {
    let mut polygons = Vec::new();
    let mut seams = Vec::new();
    for turn in 0..3u32 {
        let sheet = Sheet(2 * turn);
        polygons.extend(turn_pieces().into_iter().map(|piece| (sheet, piece)));
        if turn < 2 {
            let landing = Sheet(2 * turn + 1);
            polygons.push((landing, square(0, 1_000, 1_000, 2_000)));
            seams.push(Seam {
                ends: [p(0, 2_000), p(1_000, 2_000)],
                sheets: [sheet, landing],
            });
            seams.push(Seam {
                ends: [p(1_000, 1_000), p(0, 1_000)],
                sheets: [Sheet(2 * turn + 2), landing],
            });
        }
    }
    (polygons, seams)
}

#[test]
fn a_route_up_a_spiral_ramp_goes_round_and_up_as_short_as_rooting_everywhere() {
    let (polygons, seams) = spiral();
    let mesh = NavMesh::from_sheets(polygons, &seams).expect("the ramp is a mesh");
    assert_eq!(mesh.region_count(), 1, "the turns are joined into one part");
    let (bottom, top) = ((p(500, 500), Sheet(0)), (p(500, 2_500), Sheet(4)));
    let search = MeshSearch::new(&mesh);
    let route = search.find_route(bottom, top).expect("a route up");
    let every = search
        .find_route_rooting_everywhere(bottom, top)
        .expect("a route up rooting everywhere");
    assert!(route.goal_reached);
    assert!(
        (route.length - every.length).abs() <= 1e-9 * every.length,
        "{} against {} rooting everywhere\n{:?}\n{:?}",
        route.length,
        every.length,
        route.points,
        every.points
    );
    // Hugging the pillar: from the start to its south-east corner, round to the first landing
    // and down it, once more round and down the second, round to its north-east corner, then on
    // to the top.
    let diagonal = (1_500f64 * 1_500.0 + 500.0 * 500.0).sqrt();
    let expected = diagonal + 3_000.0 + 4_000.0 + 2_000.0 + diagonal;
    assert!(
        (route.length - expected).abs() < 1e-6,
        "{} long, not {expected}: {:?}",
        route.length,
        route.points
    );
    assert_eq!(route.points.first(), Some(&bottom));
    assert_eq!(route.points.last(), Some(&top));
    // Up through every sheet in order, never down, each sheet change on a landing's seam.
    let sheets: Vec<u32> = route.points.iter().map(|(_, s)| s.0).collect();
    assert!(
        sheets.windows(2).all(|w| w[0] <= w[1]),
        "{:?}",
        route.points
    );
    for sheet in 0..=4 {
        assert!(sheets.contains(&sheet), "sheet {sheet}: {:?}", route.points);
    }
    for w in route.points.windows(2) {
        if w[0].1 != w[1].1 {
            assert!(
                w[1].0.y == 1_000 || w[1].0.y == 2_000,
                "the sheet changes off a seam: {:?}",
                route.points
            );
            assert!((0..=1_000).contains(&w[1].0.x), "{:?}", route.points);
        }
    }
    // Every stretch lies on the sheet of its first point: inside a polygon of it.
    for w in route.points.windows(2) {
        let middle = Point::new((w[0].0.x + w[1].0.x) / 2, (w[0].0.y + w[1].0.y) / 2);
        if w[0].0 != w[1].0 {
            assert!(
                !mesh.polygons_containing(middle, w[0].1).is_empty(),
                "{middle:?} is not on sheet {:?}: {:?}",
                w[0].1,
                route.points
            );
        }
    }
}

/// A path along the ground from west to east, a bridge on sheet 1 crossing over its middle from
/// south to north, and an apron of ground south of the bridge it is joined to by a seam.
fn bridge() -> (Vec<(Sheet, Polygon)>, Vec<Seam>) {
    let ground = Sheet::GROUND;
    let deck = Sheet(1);
    let polygons = vec![
        (ground, square(0, 2_000, 2_000, 3_000)),
        (ground, square(2_000, 2_000, 4_000, 3_000)),
        (ground, square(4_000, 2_000, 6_000, 3_000)),
        (ground, square(2_500, -1_000, 3_500, 0)),
        (deck, square(2_500, 0, 3_500, 2_000)),
        (deck, square(2_500, 2_000, 3_500, 3_000)),
        (deck, square(2_500, 3_000, 3_500, 5_000)),
    ];
    let seams = vec![Seam {
        ends: [p(2_500, 0), p(3_500, 0)],
        sheets: [ground, deck],
    }];
    (polygons, seams)
}

#[test]
fn a_route_along_a_path_passes_under_a_bridge_and_one_along_the_bridge_over_the_path() {
    let (polygons, seams) = bridge();
    let mesh = NavMesh::from_sheets(polygons, &seams).expect("the bridge is a mesh");
    assert_eq!(
        mesh.region_count(),
        2,
        "the path, and the bridge with its apron"
    );
    let under = p(3_000, 2_500);
    assert_eq!(mesh.polygons_containing(under, Sheet::GROUND).len(), 1);
    assert_eq!(mesh.polygons_containing(under, Sheet(1)).len(), 1);
    assert!(mesh
        .polygons_containing(p(1_000, 2_500), Sheet(1))
        .is_empty());
    let search = MeshSearch::new(&mesh);

    let along = search
        .find_route(g(p(500, 2_500)), g(p(5_500, 2_500)))
        .expect("a route along the path");
    assert_eq!(along.points, vec![g(p(500, 2_500)), g(p(5_500, 2_500))]);
    assert!(along.goal_reached);

    let over = search
        .find_route((p(3_000, 500), Sheet(1)), (p(3_000, 4_500), Sheet(1)))
        .expect("a route along the bridge");
    assert_eq!(
        over.points,
        vec![(p(3_000, 500), Sheet(1)), (p(3_000, 4_500), Sheet(1))]
    );

    // The path and the bridge do not meet: a walker under the bridge cannot reach its deck.
    let up = search
        .find_route(g(under), (p(3_000, 4_500), Sheet(1)))
        .expect("a route toward the deck");
    assert!(!up.goal_reached);
    assert!(up.points.iter().all(|&(_, s)| s == Sheet::GROUND));
    assert_eq!(
        MeshSearch::reaches(&mesh, g(under), (under, Sheet(1))),
        Ok(false)
    );
}

#[test]
fn a_route_across_a_seam_has_a_point_on_it_where_the_sheet_changes() {
    let (polygons, seams) = bridge();
    let mesh = NavMesh::from_sheets(polygons, &seams).expect("the bridge is a mesh");
    let search = MeshSearch::new(&mesh);
    // Straight up the bridge from the apron, crossing the seam at y = 0 a third of the way along.
    let route = search
        .find_route(g(p(2_700, -600)), (p(3_300, 1_200), Sheet(1)))
        .expect("a route onto the bridge");
    assert!(route.goal_reached);
    assert_eq!(
        route.points,
        vec![
            g(p(2_700, -600)),
            (p(2_900, 0), Sheet(1)),
            (p(3_300, 1_200), Sheet(1))
        ]
    );
    let straight = ((600f64 * 600.0) + (1_800f64 * 1_800.0)).sqrt();
    assert!((route.length - straight).abs() < 1e-9, "{}", route.length);
    // And over the path, still on the deck.
    let across = search
        .find_route(g(p(3_000, -500)), (p(3_000, 2_500), Sheet(1)))
        .expect("a route onto the deck over the path");
    assert_eq!(
        across.points,
        vec![
            g(p(3_000, -500)),
            (p(3_000, 0), Sheet(1)),
            (p(3_000, 2_500), Sheet(1))
        ]
    );
}

#[test]
fn the_same_sheets_in_any_order_give_the_same_mesh_and_routes() {
    let (polygons, seams) = spiral();
    let mesh = NavMesh::from_sheets(polygons.clone(), &seams).expect("the ramp is a mesh");
    let (bottom, top) = ((p(500, 500), Sheet(0)), (p(2_500, 2_700), Sheet(4)));
    let route = MeshSearch::new(&mesh)
        .find_route(bottom, top)
        .expect("a route");
    let mut lcg = Lcg(7);
    for _ in 0..8 {
        let mut shuffled = polygons.clone();
        for i in (1..shuffled.len()).rev() {
            shuffled.swap(i, lcg.below(i as i64 + 1) as usize);
        }
        for (_, polygon) in &mut shuffled {
            let turn = lcg.below(polygon.len() as i64) as usize;
            polygon.rotate_left(turn);
        }
        let mut seams = seams.clone();
        seams.reverse();
        for seam in &mut seams {
            if lcg.below(2) == 0 {
                seam.ends.reverse();
            }
            if lcg.below(2) == 0 {
                seam.sheets.reverse();
            }
        }
        let again = NavMesh::from_sheets(shuffled, &seams).expect("the ramp is a mesh");
        assert_eq!(again, mesh);
        assert_eq!(
            MeshSearch::new(&again).find_route(bottom, top),
            Ok(route.clone())
        );
    }
}

#[test]
fn a_seam_that_is_no_outline_edge_or_a_polygon_that_is_not_convex_is_refused() {
    let (polygons, mut seams) = bridge();
    let stray = Seam {
        ends: [p(0, 2_000), p(1_000, 2_000)],
        sheets: [Sheet::GROUND, Sheet(1)],
    };
    seams.push(stray);
    assert_eq!(
        NavMesh::from_sheets(polygons.clone(), &seams),
        Err(MeshInputError::UnmatchedSeam(stray))
    );
    let mut bent = polygons;
    bent.push((Sheet(2), vec![p(0, 0), p(10, 10), p(20, 0), p(10, 20)]));
    assert_eq!(
        NavMesh::from_sheets(bent.clone(), &[]),
        Err(MeshInputError::NotConvex(bent.len() - 1))
    );
}

#[test]
fn a_crossing_of_a_slanting_seam_is_a_point_the_sheet_beyond_holds() {
    // The ground south of a seam rising one in three, a deck north of it.
    let seam = Seam {
        ends: [p(0, 0), p(3_000, 1_000)],
        sheets: [Sheet::GROUND, Sheet(1)],
    };
    let polygons = vec![
        (
            Sheet::GROUND,
            vec![p(0, -2_000), p(3_000, -2_000), p(3_000, 1_000), p(0, 0)],
        ),
        (
            Sheet(1),
            vec![p(0, 0), p(3_000, 1_000), p(3_000, 3_000), p(0, 3_000)],
        ),
    ];
    let mesh = NavMesh::from_sheets(polygons, &[seam]).expect("the slant is a mesh");
    // The leg meets the seam at (1501.125, 500.375), between whole numbers on both axes.
    let (start, goal) = (g(p(1_500, -1_000)), (p(1_503, 3_000), Sheet(1)));
    let route = MeshSearch::new(&mesh)
        .find_route(start, goal)
        .expect("a route onto the deck");
    assert_eq!(route.points.len(), 3, "{:?}", route.points);
    let (on_seam, sheet) = route.points[1];
    assert_eq!(sheet, Sheet(1));
    assert!(
        !mesh.polygons_containing(on_seam, sheet).is_empty(),
        "{on_seam:?} is not on the deck it is labelled with"
    );
    let (dx, dy) = (on_seam.x as f64 - 1_501.125, on_seam.y as f64 - 500.375);
    assert!(
        dx * dx + dy * dy <= 1.0,
        "{on_seam:?} is not by the crossing"
    );
    assert_eq!(on_seam, p(1_501, 501), "the nearest such point");
}

#[test]
fn a_star_whose_turns_all_go_left_is_not_convex() {
    // The corners of a pentagon taken every second one: each turn is to the left, the area is
    // positive, but it winds twice.
    let pentagon = [
        p(0, -1_000),
        p(951, -309),
        p(588, 809),
        p(-588, 809),
        p(-951, -309),
    ];
    let star: Polygon = [0, 2, 4, 1, 3].iter().map(|&i| pentagon[i]).collect();
    assert_eq!(
        NavMesh::from_sheets(vec![(Sheet::GROUND, star)], &[]),
        Err(MeshInputError::NotConvex(0))
    );
    assert!(NavMesh::from_sheets(vec![(Sheet::GROUND, pentagon.to_vec())], &[]).is_ok());
}

#[test]
fn a_corner_further_out_than_any_mesh_reaches_is_refused_even_at_the_least_whole_number() {
    for far in [1 << 31, -(1 << 31), i64::MIN, i64::MAX] {
        let polygon = vec![p(0, 0), p(10, 0), p(10, 10), p(far, 10)];
        assert_eq!(
            NavMesh::from_sheets(
                vec![(Sheet::GROUND, square(0, 0, 5, 5)), (Sheet(1), polygon)],
                &[]
            ),
            Err(MeshInputError::OutOfRange(1)),
            "{far}"
        );
    }
}

#[test]
fn a_seam_on_one_sheet_on_a_joined_edge_or_on_edges_running_the_same_way_is_refused() {
    let ground = Sheet::GROUND;
    let deck = Sheet(1);
    // Two squares side by side on the ground, sharing the edge at x = 10, and a deck square
    // over the right one, its west edge also at x = 10.
    let polygons = vec![
        (ground, square(0, 0, 10, 10)),
        (ground, square(10, 0, 20, 10)),
        (deck, square(10, 0, 20, 10)),
    ];
    let refused = |seam: Seam| {
        assert_eq!(
            NavMesh::from_sheets(polygons.clone(), &[seam]),
            Err(MeshInputError::UnmatchedSeam(seam)),
            "{seam:?}"
        );
    };
    // A sheet to itself, along the ground's shared edge.
    refused(Seam {
        ends: [p(10, 0), p(10, 10)],
        sheets: [ground, ground],
    });
    // The ground's edge at x = 10 is already joined, to its right-hand square.
    refused(Seam {
        ends: [p(10, 0), p(10, 10)],
        sheets: [ground, deck],
    });
    // The deck's south edge and the right ground square's south edge both run west to east.
    refused(Seam {
        ends: [p(10, 0), p(20, 0)],
        sheets: [ground, deck],
    });
    // The same seam twice: the second finds its edges joined.
    let west = Seam {
        ends: [p(0, 0), p(0, 10)],
        sheets: [ground, Sheet(2)],
    };
    let mut with_west = polygons.clone();
    with_west.push((Sheet(2), square(-10, 0, 0, 10)));
    assert!(NavMesh::from_sheets(with_west.clone(), &[west]).is_ok());
    assert_eq!(
        NavMesh::from_sheets(with_west, &[west, west]),
        Err(MeshInputError::UnmatchedSeam(west))
    );
}

#[test]
fn a_square_listed_round_twice_is_not_convex() {
    // Every corner is on or left of every edge and the area is positive (twice the square's),
    // but each corner comes twice, so each edge would be in the mesh twice.
    let mut twice = square(0, 0, 1_000, 1_000);
    twice.extend(square(0, 0, 1_000, 1_000));
    assert_eq!(
        NavMesh::from_sheets(vec![(Sheet::GROUND, twice)], &[]),
        Err(MeshInputError::NotConvex(0))
    );
}
