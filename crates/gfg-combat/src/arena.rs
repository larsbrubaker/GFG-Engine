//! `Arena`: a fight's state and its step. The game moves the fighter (`step` takes where it
//! stands this tick) and shows what the step reports (`Event`s); everything else is decided
//! here, in the order the crate header gives. Foes, shots and salvage keep where they were
//! before the last step (`before`), so a game can draw them between ticks.

use gfg_math::{Angle, Rng};

use crate::spec::ArenaSpec;
use crate::vec2::{distance, V2};
use crate::{fire, foes, pickup};

/// The player's fighter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fighter {
    pub position: V2,
    pub health: f64,
    /// Salvage carried.
    pub hold: f64,
    /// Salvage unloaded at the haven, the fight's takings.
    pub banked: f64,
    /// Out of the fight until `revive`.
    pub down: bool,
}

/// A foe in the swarm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foe {
    pub id: u64,
    /// An index into the spec's `foes`.
    pub kind: usize,
    pub position: V2,
    pub before: V2,
    /// Metres a second over the last step.
    pub velocity: V2,
    pub health: f64,
    /// Seconds until it may bite again.
    pub bite_in: f64,
}

/// A shot in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    /// The weapon that fired it, an index into the spec's `weapons`.
    pub weapon: usize,
    pub position: V2,
    pub before: V2,
    /// Metres a second.
    pub velocity: V2,
    /// Metres it may still fly.
    pub left: f64,
}

/// Salvage on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub id: u64,
    pub position: V2,
    pub before: V2,
    pub value: f64,
}

/// What a step did, for the game to show and sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A foe appeared.
    Spawned {
        foe: u64,
        at: V2,
    },
    /// A weapon fired a shot from `from` toward a foe at `to`.
    Fired {
        weapon: usize,
        shot: u64,
        from: V2,
        to: V2,
    },
    /// A shot hit a foe and did `damage`.
    Hit {
        shot: u64,
        foe: u64,
        at: V2,
        damage: f64,
    },
    /// A foe died.
    Killed {
        foe: u64,
        kind: usize,
        at: V2,
    },
    /// A foe bit the fighter.
    Bitten {
        foe: u64,
        damage: f64,
    },
    /// Salvage went into the hold.
    Collected {
        drop: u64,
        value: f64,
    },
    /// The haven took salvage from the hold into the bank, and healed the fighter.
    Unloaded {
        value: f64,
    },
    Healed {
        health: f64,
    },
    /// The fighter's health ran out.
    Down,
}

/// A fight (see the module header).
#[derive(Clone, Debug)]
pub struct Arena {
    spec: ArenaSpec,
    rng: Rng,
    time: f64,
    next_id: u64,
    next_batch: f64,
    fighter: Fighter,
    /// Seconds until each weapon may fire again, in the spec's order.
    weapons_in: Vec<f64>,
    foes: Vec<Foe>,
    shots: Vec<Shot>,
    drops: Vec<Drop>,
    events: Vec<Event>,
}

impl Arena {
    /// A fight starting with the fighter whole at `at`, chance seeded by `seed`. Refuses a spec
    /// that does not check.
    pub fn new(spec: ArenaSpec, seed: u64, at: V2) -> Result<Arena, String> {
        spec.check()?;
        Ok(Arena {
            rng: Rng::new(seed),
            time: 0.0,
            next_id: 1,
            next_batch: spec.spawn.first_after,
            fighter: Fighter {
                position: at,
                health: spec.fighter.health,
                hold: 0.0,
                banked: 0.0,
                down: false,
            },
            weapons_in: vec![0.0; spec.weapons.len()],
            foes: Vec::new(),
            shots: Vec::new(),
            drops: Vec::new(),
            events: Vec::new(),
            spec,
        })
    }

    pub fn spec(&self) -> &ArenaSpec {
        &self.spec
    }

    /// Seconds of fight so far.
    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn fighter(&self) -> &Fighter {
        &self.fighter
    }

    /// Foes alive, ids ascending.
    pub fn foes(&self) -> &[Foe] {
        &self.foes
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    pub fn drops(&self) -> &[Drop] {
        &self.drops
    }

    /// The generator's state, for a save.
    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Whether `at` is inside the haven.
    pub fn in_haven(&self, at: V2) -> bool {
        distance(at, self.spec.haven.centre) <= self.spec.haven.radius
    }

    /// The fighter back in the fight at `at`, whole, its hold lost; the swarm, its shots and
    /// the salvage on the ground cleared, and the next batch a full delay away.
    pub fn revive(&mut self, at: V2) {
        self.fighter = Fighter {
            position: at,
            health: self.spec.fighter.health,
            hold: 0.0,
            banked: self.fighter.banked,
            down: false,
        };
        self.foes.clear();
        self.shots.clear();
        self.drops.clear();
        self.weapons_in.iter_mut().for_each(|w| *w = 0.0);
        self.next_batch = self.time + self.spec.spawn.first_after;
    }

    /// One tick of `dt` seconds with the fighter standing at `at`. Returns what happened.
    pub fn step(&mut self, dt: f64, at: V2) -> &[Event] {
        self.events.clear();
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.time += dt;
        self.fighter.position = at;
        for f in &mut self.foes {
            f.before = f.position;
        }
        for s in &mut self.shots {
            s.before = s.position;
        }
        for d in &mut self.drops {
            d.before = d.position;
        }
        if self.fighter.down {
            return &self.events;
        }
        self.haven(dt);
        self.spawn();
        foes::step(
            &self.spec,
            &mut self.fighter,
            &mut self.foes,
            dt,
            &mut self.events,
        );
        fire::step(
            &self.spec,
            &self.fighter,
            &mut self.weapons_in,
            &mut self.foes,
            &mut self.shots,
            &mut self.drops,
            &mut self.next_id,
            dt,
            &mut self.events,
        );
        pickup::step(
            &self.spec,
            &mut self.fighter,
            &mut self.drops,
            dt,
            &mut self.events,
        );
        if self.fighter.health <= 0.0 {
            self.fighter.health = 0.0;
            self.fighter.down = true;
            self.events.push(Event::Down);
        }
        &self.events
    }

    fn haven(&mut self, dt: f64) {
        if !self.in_haven(self.fighter.position) {
            return;
        }
        let h = self.spec.haven;
        let f = &mut self.fighter;
        let value = (h.unload_per_second * dt).min(f.hold);
        if value > 0.0 {
            f.hold -= value;
            f.banked += value;
            self.events.push(Event::Unloaded { value });
        }
        let health = (h.heal_per_second * dt).min(self.spec.fighter.health - f.health);
        if health > 0.0 {
            f.health += health;
            self.events.push(Event::Healed { health });
        }
    }

    fn spawn(&mut self) {
        let s = self.spec.spawn;
        while self.time >= self.next_batch {
            self.next_batch += s.every;
            let minutes = self.time / 60.0;
            let size = (s.batch + s.batch_per_minute * minutes).floor() as usize;
            for _ in 0..size {
                if self.foes.len() >= s.max_alive {
                    break;
                }
                let kind = self.pick_kind();
                // A facing in whole hundredths of a degree, whose sine and cosine every machine
                // computes alike.
                let turn = Angle::from_hundredths(i64::from(self.rng.below(36_000)));
                let (sin, cos) = turn.sin_cos();
                let reach = self.rng.between(s.near, s.far);
                // The haven stays clear: a foe that would appear inside it is placed at its rim.
                let mut at = [
                    self.fighter.position[0] + cos * reach,
                    self.fighter.position[1] + sin * reach,
                ];
                foes::keep_out_of_haven(&self.spec.haven, self.spec.foes[kind].radius, &mut at);
                let id = self.next_id;
                self.next_id += 1;
                self.foes.push(Foe {
                    id,
                    kind,
                    position: at,
                    before: at,
                    velocity: [0.0, 0.0],
                    health: self.spec.foes[kind].health,
                    bite_in: 0.0,
                });
                self.events.push(Event::Spawned { foe: id, at });
            }
        }
    }

    fn pick_kind(&mut self) -> usize {
        let total: f64 = self.spec.foes.iter().map(|f| f.weight).sum();
        let mut roll = self.rng.unit() * total;
        for (i, f) in self.spec.foes.iter().enumerate() {
            if roll < f.weight {
                return i;
            }
            roll -= f.weight;
        }
        self.spec
            .foes
            .iter()
            .rposition(|f| f.weight > 0.0)
            .unwrap_or(0)
    }
}
