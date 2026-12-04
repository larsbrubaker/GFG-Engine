//! Salvage pickup: while the hold has room, the magnet pulls salvage within its reach toward
//! the fighter, and salvage within the collect reach goes into the hold (as much as fits; the
//! rest stays on the ground). A full hold pulls nothing: the player must go home to unload.

use crate::arena::{Drop, Event, Fighter};
use crate::spec::ArenaSpec;
use crate::vec2::{add, distance, scale, sub, unit_or};

pub(crate) fn step(
    spec: &ArenaSpec,
    fighter: &mut Fighter,
    drops: &mut Vec<Drop>,
    dt: f64,
    events: &mut Vec<Event>,
) {
    let p = spec.pickup;
    let capacity = spec.fighter.hold;
    drops.retain_mut(|d| {
        let room = capacity - fighter.hold;
        if room <= 1e-9 {
            return true;
        }
        let gap = distance(d.position, fighter.position);
        if gap <= p.magnet {
            let stride = (p.pull_speed * dt).min(gap);
            let toward = unit_or(sub(fighter.position, d.position), [0.0, 0.0]);
            d.position = add(d.position, scale(toward, stride));
        }
        if distance(d.position, fighter.position) > p.collect {
            return true;
        }
        let value = d.value.min(room);
        fighter.hold += value;
        d.value -= value;
        events.push(Event::Collected { drop: d.id, value });
        d.value > 1e-9
    });
}
