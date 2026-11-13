// The mesh kept in tiles: after any run of obstacles added, moved, turned and removed, the
// tile-by-tile rebuild is the mesh a full build gives, and it cuts only the tiles a change
// reaches; a route on the tiled mesh is as short as on the untiled one, to the millimetre.

use super::{box_field, square, Lcg};
use xrpg_pathing::{MeshSearch, NavMesh, Point, Polygon, Solid, TiledNavMesh};

const SIZE: i64 = 40_000;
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

/// A box turned by a whole-number slant, so its edges cross tile lines at points that round.
fn slanted(lcg: &mut Lcg) -> Polygon {
    let (cx, cy) = (
        1_000 + lcg.below(SIZE - 2_000),
        1_000 + lcg.below(SIZE - 2_000),
    );
    let (ax, ay) = (300 + lcg.below(900), lcg.below(700) - 350);
    let (bx, by) = (-ay * 2 / 3, ax * 2 / 3);
    vec![
        Point::new(cx - ax - bx, cy - ay - by),
        Point::new(cx + ax - bx, cy + ay - by),
        Point::new(cx + ax + bx, cy + ay + by),
        Point::new(cx - ax + bx, cy - ay + by),
    ]
}

fn solids(field: &[Polygon]) -> Vec<Solid> {
    field.iter().cloned().map(Solid::from).collect()
}

#[test]
fn a_tile_by_tile_rebuild_is_the_full_build_after_any_changes() {
    let mut lcg = Lcg(17);
    let mut field = box_field(5, SIZE, 10);
    field.extend((0..12).map(|_| slanted(&mut lcg)));
    let mut tiled =
        TiledNavMesh::build(&boundary(), &solids(&field), REACH, TILE).expect("it builds");
    assert_eq!(tiled.tile_count(), 25, "a 40 m level in 8 m tiles");
    for step in 0..24 {
        let which = lcg.below(field.len() as i64) as usize;
        match step % 4 {
            0 => field[which] = slanted(&mut lcg),
            1 => {
                let (dx, dy) = (lcg.below(2_001) - 1_000, lcg.below(2_001) - 1_000);
                for p in &mut field[which] {
                    *p = Point::new(p.x + dx, p.y + dy);
                }
            }
            2 => {
                field.remove(which);
            }
            _ => field.insert(which, slanted(&mut lcg)),
        }
        let cut = tiled.rebuild(&solids(&field)).expect("it rebuilds");
        let full =
            TiledNavMesh::build(&boundary(), &solids(&field), REACH, TILE).expect("it builds");
        assert_eq!(
            tiled.mesh(),
            full.mesh(),
            "step {step}: the rebuild is the full build"
        );
        assert!(
            cut < tiled.tile_count(),
            "step {step}: one change cut {cut} of {} tiles",
            tiled.tile_count()
        );
    }
    assert_eq!(
        tiled.rebuild(&solids(&field)),
        Ok(0),
        "nothing changed, nothing is cut"
    );
}

#[test]
fn a_route_on_the_tiled_mesh_is_as_short_as_on_the_untiled_one() {
    let mut lcg = Lcg(29);
    let mut field = box_field(11, SIZE, 10);
    field.extend((0..16).map(|_| slanted(&mut lcg)));
    let tiled = TiledNavMesh::build(&boundary(), &solids(&field), REACH, TILE).expect("tiled");
    let whole = NavMesh::build_of_solids(&[boundary()], &solids(&field), REACH).expect("whole");
    assert!(
        tiled.mesh().polygons().len() > whole.polygons().len(),
        "the tiles cut it"
    );
    assert_eq!(tiled.mesh().region_count(), whole.region_count());
    let (tiled_search, whole_search) = (MeshSearch::new(tiled.mesh()), MeshSearch::new(&whole));
    let mut asked = 0;
    while asked < 150 {
        let pick = |lcg: &mut Lcg| Point::new(lcg.below(SIZE), lcg.below(SIZE));
        let (from, to) = (pick(&mut lcg), pick(&mut lcg));
        let (Some(start), Some(_)) = (whole.nearest_point(from), tiled.mesh().nearest_point(from))
        else {
            continue;
        };
        if tiled.mesh().polygons_containing(start).is_empty() {
            continue;
        }
        let a = whole_search.find_route(start, to).expect("untiled route");
        let b = tiled_search.find_route(start, to).expect("tiled route");
        assert_eq!(a.goal_reached, b.goal_reached, "{start:?} to {to:?}");
        if a.goal_reached {
            assert!(
                (a.length - b.length).abs() <= 1.0,
                "{start:?} to {to:?}: untiled {} mm, tiled {} mm\n{:?}\n{:?}",
                a.length,
                b.length,
                a.points,
                b.points
            );
        }
        asked += 1;
    }
}
