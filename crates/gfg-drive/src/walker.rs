//! `Walker`: a body that walks where the player points and turns to face its way. A hexapod (or
//! anything that can step sideways) need not turn before it moves: it walks the intent's
//! direction at once, at the intent's share of its speed, and its body turns toward that
//! direction at its turn rate. Each tick is plain `f64` adds and multiplies and a facing in
//! whole hundredths of a degree, so the same intents give the same walk on every machine.

use gfg_math::Angle;
use serde::{Deserialize, Serialize};

use crate::intent::MoveIntent;

/// How a walker moves: a game's data.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkerSpec {
    /// Metres a second at full push.
    pub speed: f64,
    /// Degrees a second the body turns toward the way it walks.
    pub turn_rate: f64,
    /// The body's radius on the ground, metres (what it bumps with).
    pub radius: f64,
}

impl WalkerSpec {
    /// A refusal in words when a setting cannot work.
    pub fn check(&self) -> Result<(), String> {
        for (name, v) in [
            ("speed", self.speed),
            ("turn rate", self.turn_rate),
            ("radius", self.radius),
        ] {
            if !(v.is_finite() && v > 0.0) {
                return Err(format!("a walker's {name} must be above 0, not {v}"));
            }
        }
        Ok(())
    }
}

/// A walking body: where it stands, which way it faces, and how fast it went last tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walker {
    /// Metres, x east and y north.
    pub position: [f64; 2],
    /// The way the body faces.
    pub heading: Angle,
    /// Metres a second over the last tick.
    pub velocity: [f64; 2],
}

impl Walker {
    /// Standing at `position`, facing `heading`.
    pub fn new(position: [f64; 2], heading: Angle) -> Walker {
        Walker {
            position,
            heading,
            velocity: [0.0, 0.0],
        }
    }

    /// One tick of `dt` seconds walking `intent`.
    pub fn step(&mut self, spec: &WalkerSpec, intent: MoveIntent, dt: f64) {
        self.velocity = [intent.x * spec.speed, intent.y * spec.speed];
        self.position[0] += self.velocity[0] * dt;
        self.position[1] += self.velocity[1] * dt;
        if let Some(target) = Angle::of_facing([intent.x, intent.y]) {
            let max_step = (spec.turn_rate * 100.0 * dt).round() as i64;
            self.heading = self.heading.turned_toward(target, max_step);
        }
    }
}
