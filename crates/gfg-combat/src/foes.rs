//! The swarm's step: every foe closes on the fighter at its speed, the crowd pushes apart where
//! bodies overlap (each push worked out from where everyone stood before anyone moved, so the
//! order foes are listed in changes nothing), no foe stands inside the fighter's body or the
//! haven, and a foe at the fighter's rim bites when its bite is ready.
//!
//! Every foe checks every other for overlap: a few hundred foes is a few tens of thousands of
//! checks a tick, which phones manage; a spatial grid replaces it when a fight needs more.

use crate::arena::{Event, Fighter, Foe};
use crate::spec::{ArenaSpec, HavenSpec};
use crate::vec2::{add, distance, length, scale, sub, unit_or};

/// How far beyond touching a foe still reaches to bite, metres.
const BITE_REACH: f64 = 0.05;

pub(crate) fn step(
    spec: &ArenaSpec,
    fighter: &mut Fighter,
    foes: &mut [Foe],
    dt: f64,
    events: &mut Vec<Event>,
) {
    if dt <= 0.0 {
        return;
    }
    let pushes: Vec<[f64; 2]> = (0..foes.len())
        .map(|i| {
            let a = &foes[i];
            let ra = spec.foes[a.kind].radius;
            let mut push = [0.0, 0.0];
            for (j, b) in foes.iter().enumerate() {
                if i == j {
                    continue;
                }
                let gap = sub(a.position, b.position);
                let overlap = ra + spec.foes[b.kind].radius - length(gap);
                if overlap > 0.0 {
                    let away = if a.id < b.id { [1.0, 0.0] } else { [-1.0, 0.0] };
                    push = add(push, scale(unit_or(gap, away), overlap));
                }
            }
            push
        })
        .collect();
    let fr = spec.fighter.radius;
    for (foe, push) in foes.iter_mut().zip(pushes) {
        let kind = &spec.foes[foe.kind];
        let from = foe.position;
        let toward = unit_or(sub(fighter.position, from), [0.0, 0.0]);
        // Close in, but never past the fighter's rim.
        let gap = distance(from, fighter.position) - fr - kind.radius;
        let stride = (kind.speed * dt).min(gap.max(0.0));
        let mut at = add(from, scale(toward, stride));
        // Push apart: a share of the overlap a second, never more than the overlap itself.
        let share = (spec.separation * dt).min(1.0);
        at = add(at, scale(push, share));
        keep_out_of(fighter.position, fr + kind.radius, &mut at);
        keep_out_of_haven(&spec.haven, kind.radius, &mut at);
        foe.position = at;
        foe.velocity = scale(sub(at, from), 1.0 / dt);

        foe.bite_in = (foe.bite_in - dt).max(0.0);
        let touching = distance(at, fighter.position) <= fr + kind.radius + BITE_REACH;
        if touching && foe.bite_in <= 0.0 && kind.bite > 0.0 {
            fighter.health -= kind.bite;
            foe.bite_in = kind.bite_every;
            events.push(Event::Bitten {
                foe: foe.id,
                damage: kind.bite,
            });
        }
    }
}

/// `at` moved out to `reach` from `centre` when it is closer.
fn keep_out_of(centre: [f64; 2], reach: f64, at: &mut [f64; 2]) {
    let gap = sub(*at, centre);
    let d = length(gap);
    if d < reach {
        *at = add(centre, scale(unit_or(gap, [1.0, 0.0]), reach));
    }
}

/// A foe of `radius` at `at` moved out of the haven when its body would be inside it.
pub(crate) fn keep_out_of_haven(haven: &HavenSpec, radius: f64, at: &mut [f64; 2]) {
    if haven.radius > 0.0 {
        keep_out_of(haven.centre, haven.radius + radius, at);
    }
}
