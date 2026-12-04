//! The arena fight: specs refuse bad data; weapons pick the nearest foe in range and keep their
//! cooldown; shots kill and kills drop salvage; the magnet fills the hold up to its capacity;
//! the swarm spawns off screen, closes in, crowds without stacking, stays out of the fighter
//! and the haven, and bites; the fighter goes down and is revived; the haven heals and unloads;
//! and the same seed and steps give the same fight to the bit.

use gfg_combat::{
    Arena, ArenaSpec, Event, FighterSpec, FoeSpec, HavenSpec, PickupSpec, SpawnSpec, WeaponSpec,
};

const DT: f64 = 1.0 / 60.0;

fn spec() -> ArenaSpec {
    ArenaSpec {
        fighter: FighterSpec {
            radius: 1.5,
            health: 100.0,
            hold: 10.0,
        },
        weapons: vec![WeaponSpec {
            range: 12.0,
            cooldown: 0.25,
            damage: 10.0,
            shot_speed: 40.0,
            shot_radius: 0.1,
            muzzle: 1.0,
        }],
        foes: vec![FoeSpec {
            speed: 3.0,
            radius: 0.5,
            health: 20.0,
            bite: 5.0,
            bite_every: 1.0,
            salvage: 3.0,
            weight: 1.0,
        }],
        spawn: SpawnSpec {
            first_after: 1.0,
            every: 2.0,
            batch: 5.0,
            batch_per_minute: 10.0,
            max_alive: 40,
            near: 15.0,
            far: 20.0,
        },
        pickup: PickupSpec {
            magnet: 4.0,
            pull_speed: 10.0,
            collect: 1.0,
        },
        haven: HavenSpec {
            centre: [-50.0, 0.0],
            radius: 6.0,
            heal_per_second: 20.0,
            unload_per_second: 5.0,
        },
        separation: 8.0,
    }
}

/// A spec whose swarm never comes on its own, so a test places what it needs.
fn quiet() -> ArenaSpec {
    let mut s = spec();
    s.spawn.first_after = 1e9;
    s
}

fn run(a: &mut Arena, seconds: f64, at: [f64; 2]) -> Vec<Event> {
    let mut all = Vec::new();
    for _ in 0..(seconds / DT).round() as usize {
        all.extend_from_slice(a.step(DT, at));
    }
    all
}

#[test]
fn bad_specs_are_refused_in_words() {
    let mut s = spec();
    s.foes[0].speed = 0.0;
    assert!(s.check().unwrap_err().contains("foe 0's speed"));
    let mut s = spec();
    s.foes.clear();
    assert!(Arena::new(s, 1, [0.0, 0.0]).is_err());
    let mut s = spec();
    s.spawn.far = 1.0;
    assert!(s.check().unwrap_err().contains("far"));
    let mut s = spec();
    s.weapons[0].cooldown = f64::NAN;
    assert!(s.check().is_err());
    assert!(spec().check().is_ok());
}

#[test]
fn the_swarm_spawns_off_screen_in_growing_batches_up_to_its_limit() {
    let mut a = Arena::new(spec(), 7, [0.0, 0.0]).unwrap();
    let first = run(&mut a, 1.0, [0.0, 0.0]);
    let spawned: Vec<[f64; 2]> = first
        .iter()
        .filter_map(|e| match e {
            Event::Spawned { at, .. } => Some(*at),
            _ => None,
        })
        .collect();
    assert_eq!(spawned.len(), 5, "the first batch, a second in");
    for at in spawned {
        let d = (at[0] * at[0] + at[1] * at[1]).sqrt();
        assert!((15.0..=20.0).contains(&d), "between near and far: {d}");
    }
    // Disarmed and never bitten down, the swarm only grows, and never past its limit.
    let mut s = spec();
    s.weapons.clear();
    s.foes[0].bite = 0.0;
    let mut a = Arena::new(s, 7, [0.0, 0.0]).unwrap();
    let mut most = 0;
    for _ in 0..(120.0 / DT) as usize {
        a.step(DT, [0.0, 0.0]);
        most = most.max(a.foes().len());
    }
    assert_eq!(most, 40);
}

#[test]
fn a_weapon_shoots_the_nearest_foe_in_range_at_its_cooldown_and_kills_drop_salvage() {
    // Two foes standing still in range: the nearer one is shot first.
    let mut s = quiet();
    s.foes[0].speed = 1e-6; // they stand still, near enough
    s.spawn = SpawnSpec {
        first_after: 0.0,
        every: 1e9,
        batch: 2.0,
        batch_per_minute: 0.0,
        max_alive: 2,
        near: 8.0,
        far: 11.0,
    };
    let mut a = Arena::new(s, 3, [0.0, 0.0]).unwrap();
    let events = run(&mut a, 3.0, [0.0, 0.0]);
    let fired: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::Fired { .. }))
        .collect();
    let kills: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Killed { foe, at, .. } => Some((*foe, *at)),
            _ => None,
        })
        .collect();
    assert_eq!(kills.len(), 2, "both die: 20 health is two hits each");
    // The nearer one died first.
    let d = |p: [f64; 2]| (p[0] * p[0] + p[1] * p[1]).sqrt();
    assert!(d(kills[0].1) <= d(kills[1].1));
    // Four hits needed; at a 0.25 s cooldown that is four shots over 0.75 s plus flight, and
    // no shot is fired with nothing in range.
    assert!(fired.len() >= 4 && fired.len() <= 5, "{}", fired.len());
    assert_eq!(a.drops().len(), 2, "each kill drops salvage where it fell");
    assert!(a.foes().is_empty());
    // Out of range: nothing fires.
    let mut far = quiet();
    far.spawn = SpawnSpec {
        near: 30.0,
        far: 30.0,
        ..s_spawn_once()
    };
    far.foes[0].speed = 1e-6;
    let mut a = Arena::new(far, 3, [0.0, 0.0]).unwrap();
    assert!(!run(&mut a, 2.0, [0.0, 0.0])
        .iter()
        .any(|e| matches!(e, Event::Fired { .. })));
}

fn s_spawn_once() -> SpawnSpec {
    SpawnSpec {
        first_after: 0.0,
        every: 1e9,
        batch: 1.0,
        batch_per_minute: 0.0,
        max_alive: 1,
        near: 5.0,
        far: 5.0,
    }
}

#[test]
fn the_magnet_fills_the_hold_up_to_capacity_and_leaves_the_rest() {
    let mut s = quiet();
    s.spawn = SpawnSpec {
        batch: 6.0,
        max_alive: 6,
        near: 6.0,
        far: 8.0,
        ..s_spawn_once()
    };
    s.foes[0].speed = 1e-6;
    let mut a = Arena::new(s, 5, [0.0, 0.0]).unwrap();
    run(&mut a, 4.0, [0.0, 0.0]);
    assert!(a.foes().is_empty());
    // Six kills drop 18 salvage beyond the magnet's 4 m; walk over each.
    let spots: Vec<[f64; 2]> = a.drops().iter().map(|d| d.position).collect();
    for p in spots {
        run(&mut a, 0.5, p);
    }
    assert!(
        (a.fighter().hold - 10.0).abs() < 1e-9,
        "full: {}",
        a.fighter().hold
    );
    let left: f64 = a.drops().iter().map(|d| d.value).sum();
    assert!((left - 8.0).abs() < 1e-9, "what did not fit stays: {left}");
}

#[test]
fn the_swarm_closes_in_crowds_without_stacking_bites_and_brings_the_fighter_down() {
    let mut s = spec();
    s.weapons.clear();
    let mut a = Arena::new(s.clone(), 11, [0.0, 0.0]).unwrap();
    let mut bites = 0;
    let mut downs = 0;
    for _ in 0..(60.0 / DT) as usize {
        for e in a.step(DT, [0.0, 0.0]) {
            match e {
                Event::Bitten { .. } => bites += 1,
                Event::Down => downs += 1,
                _ => {}
            }
        }
        for f in a.foes() {
            let d = (f.position[0].powi(2) + f.position[1].powi(2)).sqrt();
            assert!(d >= 1.5 + 0.5 - 1e-9, "no foe inside the fighter: {d}");
        }
        if a.fighter().down {
            break;
        }
    }
    assert_eq!(bites, 20, "100 health at 5 a bite");
    assert_eq!(downs, 1);
    assert!(a.fighter().down && a.fighter().health == 0.0);
    // The crowd settled around the fighter has spread out: no two foes deeply overlap.
    let foes = a.foes();
    for (i, f) in foes.iter().enumerate() {
        for g in &foes[i + 1..] {
            let d = ((f.position[0] - g.position[0]).powi(2)
                + (f.position[1] - g.position[1]).powi(2))
            .sqrt();
            assert!(d > 0.5, "two foes stacked: {d}");
        }
    }
    // Down, nothing happens; revived, it stands whole with an empty hold and no swarm.
    assert!(run(&mut a, 1.0, [0.0, 0.0]).is_empty());
    a.revive([-50.0, 0.0]);
    assert!(!a.fighter().down && a.fighter().health == 100.0 && a.foes().is_empty());
}

#[test]
fn the_haven_heals_unloads_and_keeps_foes_out() {
    let mut s = spec();
    s.weapons.clear();
    s.haven.centre = [0.0, 0.0];
    let mut a = Arena::new(s, 2, [0.0, 0.0]).unwrap();
    let mut all = Vec::new();
    for _ in 0..(20.0 / DT) as usize {
        all.extend_from_slice(a.step(DT, [0.0, 0.0]));
        for f in a.foes() {
            let d = (f.position[0].powi(2) + f.position[1].powi(2)).sqrt();
            assert!(d >= 6.0 + 0.5 - 1e-9, "a foe in the haven: {d}");
        }
    }
    assert!(!all.iter().any(|e| matches!(e, Event::Bitten { .. })));
    assert!(a.foes().len() > 5, "the swarm waits at the rim");
}

#[test]
fn the_haven_unloads_the_hold_into_the_bank_and_heals() {
    let mut s = quiet();
    s.spawn = SpawnSpec {
        batch: 3.0,
        max_alive: 3,
        // Touching the fighter's rim (1.5 + 0.5), so they bite at once.
        near: 2.02,
        far: 2.04,
        ..s_spawn_once()
    };
    s.foes[0].speed = 1e-6;
    // Each bites once (three bites leave the fighter hurt, not down) before it is shot.
    s.foes[0].bite = 30.0;
    s.foes[0].bite_every = 100.0;
    let mut a = Arena::new(s, 9, [0.0, 0.0]).unwrap();
    run(&mut a, 3.0, [0.0, 0.0]);
    let carried = a.fighter().hold;
    let hurt = a.fighter().health;
    assert!(carried > 0.0 && hurt < 100.0, "{carried} {hurt}");
    run(&mut a, 10.0, [-50.0, 0.0]);
    assert_eq!(a.fighter().hold, 0.0);
    assert!((a.fighter().banked - carried).abs() < 1e-9);
    assert_eq!(a.fighter().health, 100.0);
}

#[test]
fn the_same_seed_and_steps_give_the_same_fight_to_the_bit() {
    let walk = |t: usize| [(t as f64 * 0.01).min(30.0), 0.0];
    let fight = |seed: u64| {
        let mut a = Arena::new(spec(), seed, [0.0, 0.0]).unwrap();
        let mut log = Vec::new();
        for t in 0..(40.0 / DT) as usize {
            a.step(DT, walk(t));
            for f in a.foes() {
                log.push(f.position[0].to_bits() ^ f.position[1].to_bits() ^ f.id);
            }
            log.push(a.fighter().health.to_bits() ^ a.fighter().hold.to_bits());
        }
        (log, a.rng_state())
    };
    assert_eq!(fight(42), fight(42));
    assert_ne!(fight(42).0, fight(43).0);
}
