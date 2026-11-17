// The mesh kept in tiles: after any run of obstacles added, moved, turned and removed, the
// tile-by-tile rebuild is the mesh a full build gives, and it cuts only the tiles a change
// reaches; told the area a change lies in, it looks only there, joins again only round the
// tiles it cuts and takes an undone change's earlier cut back, and is still the full build, polygon
// for polygon; a route on the tiled mesh is as short as on the untiled one, to the millimetre.

use super::{box_field, g, square, Lcg};
use xrpg_pathing::{
    MeshSearch, NavMesh, Point, Polygon, Rebuilt, Rect, Sheet, Solid, TiledNavMesh,
};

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
        let cut = tiled
            .rebuild(&solids(&field), &[])
            .expect("it rebuilds")
            .changed();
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
        tiled.rebuild(&solids(&field), &[]),
        Ok(Rebuilt::default()),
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
        let (Some((start, _)), Some(_)) = (
            whole.nearest_point(g(from)),
            tiled.mesh().nearest_point(g(from)),
        ) else {
            continue;
        };
        if tiled
            .mesh()
            .polygons_containing(start, Sheet::GROUND)
            .is_empty()
        {
            continue;
        }
        let a = whole_search
            .find_route(g(start), g(to))
            .expect("untiled route");
        let b = tiled_search
            .find_route(g(start), g(to))
            .expect("tiled route");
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

fn bounds(polygon: &Polygon) -> Rect {
    let xs = polygon.iter().map(|p| p.x);
    let ys = polygon.iter().map(|p| p.y);
    Rect::new(
        xs.clone().min().unwrap(),
        ys.clone().min().unwrap(),
        xs.max().unwrap(),
        ys.max().unwrap(),
    )
}

/// A box straddling a tile line, or a tile corner when `corner`, at a random place along it.
fn straddling(lcg: &mut Lcg, corner: bool) -> Polygon {
    let line = |lcg: &mut Lcg| TILE * (1 + lcg.below(SIZE / TILE - 1));
    let along = |lcg: &mut Lcg| 1_000 + lcg.below(SIZE - 2_000);
    let (cx, cy) = match (corner, lcg.below(2)) {
        (true, _) => (line(lcg), line(lcg)),
        (false, 0) => (line(lcg), along(lcg)),
        _ => (along(lcg), line(lcg)),
    };
    let (w, h) = (200 + lcg.below(1_200), 200 + lcg.below(1_200));
    square(cx - w, cy - h, cx + w, cy + h)
}

#[test]
fn an_area_rebuild_is_the_full_build_polygon_for_polygon_and_an_undo_costs_no_cut() {
    for seed in [3, 41, 97] {
        let mut lcg = Lcg(seed);
        let mut field = box_field(seed, SIZE, 10);
        field.extend((0..10).map(|_| slanted(&mut lcg)));
        let mut tiled =
            TiledNavMesh::build(&boundary(), &solids(&field), REACH, TILE).expect("it builds");
        for step in 0..30 {
            let before = field.clone();
            let which = lcg.below(field.len() as i64) as usize;
            let mut changed = vec![bounds(&field[which])];
            match step % 5 {
                0 => field[which] = slanted(&mut lcg),
                1 => field[which] = straddling(&mut lcg, false),
                2 => field[which] = straddling(&mut lcg, true),
                3 => {
                    field.remove(which);
                }
                _ => {
                    let corner = lcg.below(2) == 0;
                    let added = straddling(&mut lcg, corner);
                    changed = vec![bounds(&added)];
                    field.insert(which, added);
                }
            }
            if step % 5 < 3 {
                changed.push(bounds(&field[which]));
            }
            let rebuilt = tiled
                .rebuild_area(&solids(&field), &[], &changed)
                .expect("it rebuilds");
            let full =
                TiledNavMesh::build(&boundary(), &solids(&field), REACH, TILE).expect("it builds");
            assert_eq!(
                tiled.mesh(),
                full.mesh(),
                "seed {seed} step {step}: the full build"
            );
            assert_eq!(tiled, full, "seed {seed} step {step}: tile for tile");
            assert!(
                rebuilt.changed() > 0,
                "seed {seed} step {step}: something changed"
            );
            assert!(rebuilt.cut <= rebuilt.changed(), "seed {seed} step {step}");
            // Undone, the earlier cuts are taken back, then done again, the same.
            let undone = tiled
                .rebuild_area(&solids(&before), &[], &changed)
                .expect("it rebuilds");
            let fresh =
                TiledNavMesh::build(&boundary(), &solids(&before), REACH, TILE).expect("it builds");
            assert_eq!(
                tiled.mesh(),
                fresh.mesh(),
                "seed {seed} step {step}: undone"
            );
            assert_eq!(
                undone.cut, 0,
                "seed {seed} step {step}: an undo cuts nothing"
            );
            assert_eq!(
                undone.changed(),
                rebuilt.changed(),
                "seed {seed} step {step}"
            );
            let redone = tiled
                .rebuild_area(&solids(&field), &[], &changed)
                .expect("it rebuilds");
            assert_eq!(tiled.mesh(), full.mesh(), "seed {seed} step {step}: redone");
            assert_eq!(
                redone.cut, 0,
                "seed {seed} step {step}: a redo cuts nothing"
            );
        }
    }
}

/// A 24 m level for the many-sized-tile cases.
const SMALL: i64 = 24_000;

fn small_boundary() -> Polygon {
    square(
        -(REACH - 1),
        -(REACH - 1),
        SMALL + REACH - 1,
        SMALL + REACH - 1,
    )
}

/// An obstacle of one of the shapes that stress the tile lines, for tiles `tile` units square.
fn awkward(lcg: &mut Lcg, tile: i64) -> Polygon {
    let line = |lcg: &mut Lcg| tile * (1 + lcg.below(SMALL / tile - 1));
    match lcg.below(6) {
        0 => {
            // Slanted, so its edges cross the lines at points that round.
            let (cx, cy) = (
                500 + lcg.below(SMALL - 1_000),
                500 + lcg.below(SMALL - 1_000),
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
        1 => {
            // Grown by the reach, an edge lands exactly on a tile line.
            let x = line(lcg) + if lcg.below(2) == 0 { REACH } else { -REACH };
            let y = lcg.below(SMALL - 2_000);
            let (w, h) = (400 + lcg.below(1_500), 400 + lcg.below(1_500));
            if lcg.below(2) == 0 {
                square(x, y, x + w, y + h)
            } else {
                square(x - w, y, x, y + h)
            }
        }
        2 => {
            // Straddling a tile corner.
            let (cx, cy) = (line(lcg), line(lcg));
            let (w, h) = (100 + lcg.below(1_200), 100 + lcg.below(1_200));
            square(cx - w, cy - h, cx + w, cy + h)
        }
        3 => {
            // Covering a whole tile and more.
            let (cx, cy) = (line(lcg), line(lcg));
            square(
                cx - tile / 2 - lcg.below(tile),
                cy - tile / 2 - lcg.below(tile),
                cx + tile / 2 + lcg.below(tile),
                cy + tile / 2 + lcg.below(tile),
            )
        }
        4 => {
            // At the level's border.
            let x = if lcg.below(2) == 0 {
                -200 + lcg.below(400)
            } else {
                SMALL - 200 - lcg.below(800)
            };
            let y = lcg.below(SMALL);
            square(x, y, x + 300 + lcg.below(1_000), y + 300 + lcg.below(1_000))
        }
        _ => {
            // A long thin bar crossing several lines.
            let (x, y) = (lcg.below(SMALL), lcg.below(SMALL));
            if lcg.below(2) == 0 {
                square(
                    x,
                    y,
                    x + 2 * tile + lcg.below(2 * tile),
                    y + 50 + lcg.below(100),
                )
            } else {
                square(
                    x,
                    y,
                    x + 50 + lcg.below(100),
                    y + 2 * tile + lcg.below(2 * tile),
                )
            }
        }
    }
}

#[test]
fn area_and_whole_rebuilds_mixed_are_the_full_build_for_every_tile_size() {
    let mut checks = 0;
    for seed in 0..12u64 {
        let mut lcg = Lcg(seed * 7_919 + 1);
        let tile = [1_500, 2_000, 3_000, 4_000][(seed % 4) as usize];
        let mut field: Vec<Polygon> = (0..25).map(|_| awkward(&mut lcg, tile)).collect();
        let mut tiled = TiledNavMesh::build(&small_boundary(), &solids(&field), REACH, tile)
            .expect("it builds");
        // After a fault the tiles stay as they were, so the next rebuild must compare them all.
        let mut whole_next = false;
        for step in 0..12 {
            // One to three changes at once, each told by its boxes before and after.
            let mut changed = Vec::new();
            for _ in 0..1 + lcg.below(3) {
                let which = lcg.below(field.len() as i64) as usize;
                match lcg.below(3) {
                    0 => {
                        changed.push(bounds(&field[which]));
                        field[which] = awkward(&mut lcg, tile);
                        changed.push(bounds(&field[which]));
                    }
                    1 if field.len() > 3 => {
                        changed.push(bounds(&field.remove(which)));
                    }
                    _ => {
                        let added = awkward(&mut lcg, tile);
                        changed.push(bounds(&added));
                        field.insert(which, added);
                    }
                }
            }
            let now = solids(&field);
            let rebuilt = if lcg.below(4) == 0 || whole_next {
                tiled.rebuild(&now, &[])
            } else {
                tiled.rebuild_area(&now, &[], &changed)
            };
            match (
                rebuilt,
                TiledNavMesh::build(&small_boundary(), &now, REACH, tile),
            ) {
                (Ok(_), Ok(full)) => {
                    assert_eq!(tiled, full, "seed {seed} tile {tile} step {step}");
                    checks += 1;
                    whole_next = false;
                }
                (Err(_), Err(_)) => whole_next = true,
                (a, b) => panic!("seed {seed} step {step}: {a:?} against {:?}", b.map(|_| ())),
            }
        }
    }
    assert!(checks > 100, "most changes rebuilt: {checks}");
}
