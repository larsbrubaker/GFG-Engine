//! Weapons and shots. Each weapon, when ready, fires at the nearest foe within its range (ties
//! to the lower id) and waits its cooldown; it fires at most once a tick, and an idle weapon is
//! ready at once when a foe comes in range. Each shot flies straight, and in a tick hits the
//! first foe along its path (the nearest along it, ties to the lower id): it does its damage and
//! is gone. A foe with no health left dies where it stands and drops its salvage. Shots are
//! taken in the order they were fired, so which shot kills a foe is the same on every machine.

use crate::arena::{Drop, Event, Fighter, Foe, Shot};
use crate::spec::ArenaSpec;
use crate::vec2::{add, distance, dot, length, scale, sub, unit_or};

#[allow(clippy::too_many_arguments)]
pub(crate) fn step(
    spec: &ArenaSpec,
    fighter: &Fighter,
    weapons_in: &mut [f64],
    foes: &mut Vec<Foe>,
    shots: &mut Vec<Shot>,
    drops: &mut Vec<Drop>,
    next_id: &mut u64,
    dt: f64,
    events: &mut Vec<Event>,
) {
    for (w, (weapon, ready_in)) in spec.weapons.iter().zip(weapons_in.iter_mut()).enumerate() {
        *ready_in -= dt;
        if *ready_in > 0.0 {
            continue;
        }
        let target = foes
            .iter()
            .map(|f| (distance(f.position, fighter.position), f))
            .filter(|(d, _)| *d <= weapon.range)
            .fold(None::<(f64, &Foe)>, |best, (d, f)| match best {
                Some((bd, _)) if bd <= d => best,
                _ => Some((d, f)),
            });
        let Some((_, target)) = target else {
            *ready_in = 0.0;
            continue;
        };
        let dir = unit_or(sub(target.position, fighter.position), [1.0, 0.0]);
        let from = add(fighter.position, scale(dir, weapon.muzzle));
        let id = *next_id;
        *next_id += 1;
        shots.push(Shot {
            id,
            weapon: w,
            position: from,
            before: from,
            velocity: scale(dir, weapon.shot_speed),
            left: weapon.range,
        });
        events.push(Event::Fired {
            weapon: w,
            shot: id,
            from,
            to: target.position,
        });
        *ready_in = ready_in.max(-weapon.cooldown) + weapon.cooldown;
    }

    let mut flying = Vec::with_capacity(shots.len());
    for mut shot in shots.drain(..) {
        let weapon = &spec.weapons[shot.weapon];
        let stride = (length(shot.velocity) * dt).min(shot.left);
        let path = scale(unit_or(shot.velocity, [0.0, 0.0]), stride);
        let hit = foes
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let reach = spec.foes[f.kind].radius + weapon.shot_radius;
                entry(shot.position, path, f.position, reach).map(|t| (t, i))
            })
            .fold(None::<(f64, usize)>, |best, (t, i)| match best {
                Some((bt, _)) if bt <= t => best,
                _ => Some((t, i)),
            });
        match hit {
            Some((t, i)) => {
                let at = add(shot.position, scale(path, t));
                let foe = &mut foes[i];
                foe.health -= weapon.damage;
                events.push(Event::Hit {
                    shot: shot.id,
                    foe: foe.id,
                    at,
                    damage: weapon.damage,
                });
                if foe.health <= 0.0 {
                    let dead = foes.remove(i);
                    events.push(Event::Killed {
                        foe: dead.id,
                        kind: dead.kind,
                        at: dead.position,
                    });
                    let value = spec.foes[dead.kind].salvage;
                    if value > 0.0 {
                        let id = *next_id;
                        *next_id += 1;
                        drops.push(Drop {
                            id,
                            position: dead.position,
                            before: dead.position,
                            value,
                        });
                    }
                }
            }
            None => {
                shot.position = add(shot.position, path);
                shot.left -= stride;
                if shot.left > 1e-9 {
                    flying.push(shot);
                }
            }
        }
    }
    *shots = flying;
}

/// How far along `path` from `start` (0 to 1) it first comes within `reach` of `centre`, if it
/// does: 0 when it starts within reach.
fn entry(start: [f64; 2], path: [f64; 2], centre: [f64; 2], reach: f64) -> Option<f64> {
    let f = sub(start, centre);
    let c = dot(f, f) - reach * reach;
    if c <= 0.0 {
        return Some(0.0);
    }
    let a = dot(path, path);
    if a <= 0.0 {
        return None;
    }
    let b = 2.0 * dot(f, path);
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let t = (-b - disc.sqrt()) / (2.0 * a);
    (0.0..=1.0).contains(&t).then_some(t)
}
