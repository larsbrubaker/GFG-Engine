// Sheets joined along a segment (`NavMesh::from_sheets_along`): two sheets cut on their own
// along a slanted seam, their corners a few units off it and at different places, are split at
// each other's corners and share identical edges there, every polygon convex (one a corner made
// concave cut again), neighbours symmetric, the same mesh whatever the order of the polygons or
// of a seam's two sheets; a second seam over edges already joined joins nothing; and, seeded, a
// tiled ground with a slanted deck cut out of it (a random obstacle crossing the lip, the lip
// through a tile corner too) joined to the deck's own region along the whole overlap but for the
// slivers at its ends, every corner within `SEAM_DRIFT` of the lip; a route from a point exactly
// on the seam sets out across it.

use super::{p, square, Lcg};
use xrpg_pathing::nav_region::region_within;
use xrpg_pathing::{
    MeshSearch, NavMesh, Point, Polygon, Seam, SeamJoin, Sheet, Solid, TiledNavMesh, SEAM_DRIFT,
};

const DECK: Sheet = Sheet(1);

/// The ground south-east of the segment (0, 0)-(3000, 1000), its corners on it at 0, 1201 and
/// 3001 east, and the deck north-west of it, its corners at 1, 2100 and 2999: each a few units
/// off the line, none shared.
fn slanted() -> (Vec<(Sheet, Polygon)>, Seam) {
    let polygons = vec![
        (Sheet::GROUND, vec![p(0, 0), p(1200, -3000), p(1201, 402)]),
        (
            Sheet::GROUND,
            vec![p(1200, -3000), p(3000, -3000), p(3001, 1002), p(1201, 402)],
        ),
        (DECK, vec![p(1, -2), p(2100, 702), p(0, 3000)]),
        (
            DECK,
            vec![p(2100, 702), p(2999, 999), p(3000, 3000), p(0, 3000)],
        ),
    ];
    let seam = Seam {
        ends: [p(0, 0), p(3000, 1000)],
        sheets: [Sheet::GROUND, DECK],
    };
    (polygons, seam)
}

fn cross(a: Point, b: Point, c: Point) -> i128 {
    (b.x as i128 - a.x as i128) * (c.y as i128 - a.y as i128)
        - (b.y as i128 - a.y as i128) * (c.x as i128 - a.x as i128)
}

/// Every polygon convex and counter-clockwise, every neighbour link answered, and the number of
/// links across sheets.
fn sound(mesh: &NavMesh) -> usize {
    let mut across = 0;
    for (index, polygon) in mesh.polygons().iter().enumerate() {
        let ring = mesh.polygon_points(index);
        let n = ring.len();
        for i in 0..n {
            for &c in &ring {
                assert!(cross(ring[i], ring[(i + 1) % n], c) >= 0, "{ring:?} convex");
            }
        }
        for (i, neighbour) in polygon.neighbours.iter().enumerate() {
            let Some(other) = *neighbour else { continue };
            let theirs = mesh.polygon_points(other);
            let (u, v) = (ring[i], ring[(i + 1) % n]);
            let back = (0..theirs.len())
                .find(|&j| theirs[j] == v && theirs[(j + 1) % theirs.len()] == u)
                .expect("the neighbour has the edge reversed");
            assert_eq!(mesh.polygons()[other].neighbours[back], Some(index));
            across += usize::from(mesh.polygons()[other].sheet != polygon.sheet);
        }
    }
    across
}

#[test]
fn a_slanted_seam_with_different_corners_is_joined_by_identical_edges() {
    let (polygons, seam) = slanted();
    let (mesh, joins) = NavMesh::from_sheets_along(polygons.clone(), &[seam]).expect("a mesh");
    let across = sound(&mesh);
    assert!(
        across >= 6,
        "both sides split at each other's corners: {across}"
    );
    let join = &joins[0];
    assert!(join.unjoined.is_empty(), "{join:?}");
    // From the deck's first corner to its last, a little under the whole segment.
    assert!((3000.0..=3162.3).contains(&join.joined_length), "{join:?}");
    assert!(join.drift < SEAM_DRIFT as f64);
    // The ground's corner made a polygon concave once the deck's corner was put in: cut again.
    assert!(mesh.polygons().len() > polygons.len());
    let route = MeshSearch::new(&mesh)
        .find_route((p(2000, -1000), Sheet::GROUND), (p(1000, 2000), DECK))
        .expect("a route");
    assert!(route.goal_reached);
    // The same whatever order the polygons or the seam's two sheets come in.
    let mut shuffled = polygons.clone();
    shuffled.reverse();
    shuffled.swap(0, 2);
    let flipped = Seam {
        ends: [seam.ends[1], seam.ends[0]],
        sheets: [DECK, Sheet::GROUND],
    };
    for (again, seams) in [(shuffled.clone(), vec![seam]), (polygons, vec![flipped])] {
        let (other, _) = NavMesh::from_sheets_along(again, &seams).expect("a mesh");
        assert_eq!(other, mesh);
    }
}

#[test]
fn a_second_seam_over_joined_edges_joins_nothing() {
    let (polygons, seam) = slanted();
    let (_, joins) = NavMesh::from_sheets_along(polygons, &[seam, seam]).expect("a mesh");
    let joined: Vec<f64> = joins.iter().map(|j| j.joined_length).collect();
    assert!(joined[0] > 0.0 || joined[1] > 0.0);
    assert!(joined[0] == 0.0 || joined[1] == 0.0, "{joined:?}");
}

#[test]
fn a_seam_joining_a_sheet_to_itself_is_refused() {
    let (polygons, mut seam) = slanted();
    seam.sheets = [DECK, DECK];
    assert!(NavMesh::from_sheets_along(polygons, &[seam]).is_err());
}

/// A deck `width` wide north-west of the lip `a`-`b`, as its outline, counter-clockwise.
fn deck_outline(a: Point, b: Point, width: i64) -> Polygon {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    let length = (dx * dx + dy * dy).sqrt();
    let (nx, ny) = (
        (-dy / length * width as f64).round() as i64,
        (dx / length * width as f64).round() as i64,
    );
    vec![a, b, p(b.x + nx, b.y + ny), p(a.x + nx, a.y + ny)]
}

/// A strip a unit to either side of `a`-`b`, as a closed edge is.
fn strip(a: Point, b: Point) -> Solid {
    Solid::from(vec![
        p(a.x.min(b.x) - 1, a.y.min(b.y) - 1),
        p(a.x.max(b.x) + 1, a.y.min(b.y) - 1),
        p(a.x.max(b.x) + 1, a.y.max(b.y) + 1),
        p(a.x.min(b.x) - 1, a.y.max(b.y) + 1),
    ])
}

/// The tiled ground less the deck, the deck's own region, joined along its lip.
fn joined(a: Point, b: Point, obstacle: Option<Polygon>, tile: i64) -> (NavMesh, SeamJoin) {
    let reach = 300;
    let outline = deck_outline(a, b, 2_500);
    let boundary = square(
        -reach + 1,
        -reach + 1,
        24_000 + reach - 1,
        24_000 + reach - 1,
    );
    let obstacles: Vec<Solid> = obstacle.into_iter().map(Solid::from).collect();
    let ground = TiledNavMesh::build_cut(
        &boundary,
        &obstacles,
        std::slice::from_ref(&outline),
        reach,
        tile,
    )
    .expect("the ground builds");
    // The deck's closed sides (all but the lip) kept off.
    let closed: Vec<Solid> = (1..4)
        .map(|i| strip(outline[i], outline[(i + 1) % 4]))
        .collect();
    let region = region_within(&[Solid::from(outline)], &closed, reach);
    let pieces = NavMesh::convex_pieces(&region).expect("the deck's pieces");
    let mut polygons: Vec<(Sheet, Polygon)> = (0..ground.mesh().polygons().len())
        .map(|i| (Sheet::GROUND, ground.mesh().polygon_points(i)))
        .collect();
    polygons.extend(pieces.into_iter().map(|piece| (DECK, piece)));
    let seam = Seam {
        ends: [a, b],
        sheets: [Sheet::GROUND, DECK],
    };
    let (mesh, mut joins) = NavMesh::from_sheets_along(polygons, &[seam]).expect("a mesh");
    (mesh, joins.remove(0))
}

#[test]
fn seeded_slanted_lips_over_tiled_ground_are_joined_along_their_whole_overlap() {
    let mut random = Lcg(23);
    let mut worst = 0.0f64;
    for round in 0..60 {
        let tile = [1_000, 2_000, 8_000][round % 3];
        // A lip of 1.5 to 4 m at any slant, its first end on a tile corner every fourth round.
        let a = if round % 4 == 0 {
            p(8_000, 8_000)
        } else {
            p(6_000 + random.below(6_000), 6_000 + random.below(6_000))
        };
        let (along, across) = (1_500 + random.below(2_500), random.below(4_001) - 2_000);
        let b = p(a.x + along, a.y + across);
        // An obstacle crossing the lip half the time.
        let obstacle = (round % 2 == 1).then(|| {
            let (mx, my) = ((a.x + b.x) / 2, (a.y + b.y) / 2);
            let half = 50 + random.below(100);
            square(mx - half, my - half - 600, mx + half, my + half - 600)
        });
        let (mesh, join) = joined(a, b, obstacle, tile);
        sound(&mesh);
        assert!(join.joined_length > 0.0, "round {round}: {join:?}");
        assert!(join.unjoined.is_empty(), "round {round}: {join:?}");
        worst = worst.max(join.drift);
    }
    assert!(worst < SEAM_DRIFT as f64, "{worst}");
    eprintln!("the farthest a joined corner lay from its lip: {worst:.3} units");
}

#[test]
fn a_route_from_a_point_exactly_on_a_seam_sets_out_across_it() {
    let (polygons, seam) = slanted();
    let (mesh, _) = NavMesh::from_sheets_along(polygons, &[seam]).expect("a mesh");
    // (2100, 702) is the deck's corner on the seam, put into the ground's edge there.
    let on_seam = p(2100, 702);
    for (start, goal) in [
        ((on_seam, DECK), (p(2000, -1000), Sheet::GROUND)),
        ((on_seam, Sheet::GROUND), (p(1000, 2000), DECK)),
        ((on_seam, DECK), (p(1000, 2000), DECK)),
    ] {
        let route = MeshSearch::new(&mesh)
            .find_route(start, goal)
            .expect("a route");
        assert!(route.goal_reached, "{start:?} to {goal:?}: {route:?}");
        assert_eq!(MeshSearch::reaches(&mesh, start, goal), Ok(true));
    }
}
