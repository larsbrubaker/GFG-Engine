//! An exact facing: a whole number of hundredths of a degree, counter-clockwise seen from above
//! (from east towards north), and the sine and cosine every machine computes alike for it.
//!
//! The platform's `sin` and `cos` may differ in the last bit between machines, and a facing
//! feeds the simulation (where a body walks, which way it turns), so this module never calls
//! them. `sin_cos` reduces the angle with whole numbers to the first octant (0 to 45 degrees),
//! evaluates fixed Taylor polynomials there with plain `f64` multiplies and adds in one order
//! (never `mul_add`), and puts the quadrant back by swapping and negating, which is exact. A
//! multiple of 90 degrees therefore gives exactly 0 and +-1. `half_sin_cos` is the same routine
//! at half the angle, which a rotation quaternion is built from. Turning toward another facing
//! (`turned_toward`) is whole-number arithmetic, so a body turning at a rate lands on the same
//! hundredth everywhere.
//!
//! This began as XRPG's `xrpg_core::angle`, which is to become a re-export of this one.

use serde::{Deserialize, Serialize};

/// Hundredths of a degree in a whole turn.
pub const FULL_TURN: i64 = 36_000;

/// A facing in hundredths of a degree, always `0..FULL_TURN`. A file writes it as that whole
/// number; reading one normalises it, so `-9000` reads as `27000`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Angle(u16);

impl Angle {
    /// No turn: facing east.
    pub const ZERO: Angle = Angle(0);

    /// `hundredths` of a degree, any whole number, brought into one turn.
    pub fn from_hundredths(hundredths: i64) -> Angle {
        // rem_euclid of a positive modulus is in 0..FULL_TURN, which fits a u16.
        Angle(hundredths.rem_euclid(FULL_TURN) as u16)
    }

    /// `turns` quarter turns counter-clockwise.
    pub fn quarter_turns(turns: u8) -> Angle {
        Angle::from_hundredths(i64::from(turns % 4) * (FULL_TURN / 4))
    }

    /// The nearest whole hundredth of a degree to `degrees`; None when it is not finite.
    pub fn from_degrees(degrees: f64) -> Option<Angle> {
        if !degrees.is_finite() {
            return None;
        }
        let hundredths = (degrees * 100.0).round() % (FULL_TURN as f64);
        Some(Angle::from_hundredths(hundredths as i64))
    }

    /// Hundredths of a degree, `0..FULL_TURN`.
    pub fn hundredths(self) -> i64 {
        i64::from(self.0)
    }

    /// Degrees, `0.0..360.0`.
    pub fn degrees(self) -> f64 {
        f64::from(self.0) / 100.0
    }

    /// The quarter turns it is, when it is a multiple of 90 degrees.
    pub fn as_quarter_turns(self) -> Option<u8> {
        let quarter = FULL_TURN / 4;
        (self.hundredths() % quarter == 0).then(|| (self.hundredths() / quarter) as u8)
    }

    /// The nearest number of quarter turns, 0 to 3 (halfway rounds up).
    pub fn nearest_quarter_turns(self) -> u8 {
        let quarter = FULL_TURN / 4;
        (((self.hundredths() + quarter / 2) / quarter) % 4) as u8
    }

    /// The whole hundredth of a degree a facing (a vector east and north) points nearest, for
    /// writing a character's facing to a file; None for a zero or not finite vector. The
    /// platform's `atan2` only guesses: the answer is whichever of the guess and its two
    /// neighbours `sin_cos` puts nearest the vector (by the larger product with it; the lower
    /// angle when the two products are equal to the bit), and a guess is never more than one
    /// hundredth out, so every machine picks the same one. A facing made from an angle
    /// (`Angle::facing`) gives that angle back, every one of the 36,000. It is exact for a
    /// facing of about unit length, as a character's is; one so large its products overflow
    /// to infinity can answer a neighbour. A facing within rounding of halfway between two
    /// hundredths answers one of them, whichever its last bits favour, the same everywhere.
    pub fn of_facing(facing: [f64; 2]) -> Option<Angle> {
        let [east, north] = facing;
        if !(east.is_finite() && north.is_finite()) || (east == 0.0 && north == 0.0) {
            return None;
        }
        let guess = (north.atan2(east).to_degrees() * 100.0).round() as i64;
        let along = |hundredths: i64| {
            let (sin, cos) = Angle::from_hundredths(hundredths).sin_cos();
            east * cos + north * sin
        };
        let mut best = Angle::from_hundredths(guess - 1);
        let mut best_along = along(guess - 1);
        for hundredths in [guess, guess + 1] {
            let angle = Angle::from_hundredths(hundredths);
            let a = along(hundredths);
            if a > best_along || (a == best_along && angle < best) {
                (best, best_along) = (angle, a);
            }
        }
        Some(best)
    }

    /// The unit vector it faces, east and north: `[cos, sin]`.
    pub fn facing(self) -> [f64; 2] {
        let (sin, cos) = self.sin_cos();
        [cos, sin]
    }

    /// The shortest signed turn from `self` to `other`, in hundredths of a degree,
    /// `-FULL_TURN/2 < d <= FULL_TURN/2` (positive is counter-clockwise; a half turn is +).
    pub fn turn_to(self, other: Angle) -> i64 {
        let d = (other.hundredths() - self.hundredths()).rem_euclid(FULL_TURN);
        if d > FULL_TURN / 2 {
            d - FULL_TURN
        } else {
            d
        }
    }

    /// `self` turned toward `target` the shortest way by at most `max_step` hundredths of a
    /// degree (a negative step counts as none). Lands exactly on `target` when it is within the
    /// step.
    pub fn turned_toward(self, target: Angle, max_step: i64) -> Angle {
        let step = max_step.max(0);
        let d = self.turn_to(target);
        Angle::from_hundredths(self.hundredths() + d.clamp(-step, step))
    }

    /// Its sine and cosine, the same on every machine.
    pub fn sin_cos(self) -> (f64, f64) {
        sin_cos_of(self.hundredths(), FULL_TURN)
    }

    /// The sine and cosine of half of it: in two-hundredths of a degree it is a whole number,
    /// so it is reduced as exactly as the whole angle is.
    pub fn half_sin_cos(self) -> (f64, f64) {
        sin_cos_of(self.hundredths(), FULL_TURN * 2)
    }
}

impl Serialize for Angle {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Angle {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let hundredths = i64::deserialize(d).map_err(|_| {
            serde::de::Error::custom("an angle is a whole number of hundredths of a degree")
        })?;
        Ok(Angle::from_hundredths(hundredths))
    }
}

/// The sine and cosine of `units` of a turn of `per_turn` units (`per_turn` a multiple of 8).
fn sin_cos_of(units: i64, per_turn: i64) -> (f64, f64) {
    let quarter = per_turn / 4;
    let eighth = per_turn / 8;
    let units = units.rem_euclid(per_turn);
    let quadrant = units / quarter;
    let within = units % quarter;
    // Past 45 degrees within the quadrant, the complement's cosine is the sine and its sine the
    // cosine.
    let (s, c) = if within > eighth {
        let (s, c) = octant_sin_cos(quarter - within, per_turn);
        (c, s)
    } else {
        octant_sin_cos(within, per_turn)
    };
    match quadrant {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Sine and cosine of `units` (0 to an eighth of `per_turn`), by Taylor polynomials in Horner
/// form: at most 45 degrees (0.786 radians) the first omitted terms are below 1e-18.
fn octant_sin_cos(units: i64, per_turn: i64) -> (f64, f64) {
    if units == 0 {
        return (0.0, 1.0);
    }
    let x = units as f64 * (2.0 * std::f64::consts::PI) / per_turn as f64;
    let x2 = x * x;
    // sin x = x (1 - x²/(2·3) (1 - x²/(4·5) (1 - ...))), to the x^17 term.
    let mut sin = 1.0;
    let mut k = 16.0;
    while k >= 2.0 {
        sin = 1.0 - x2 / (k * (k + 1.0)) * sin;
        k -= 2.0;
    }
    let sin = x * sin;
    // cos x = 1 - x²/(1·2) (1 - x²/(3·4) (1 - ...)), to the x^18 term.
    let mut cos = 1.0;
    let mut k = 17.0;
    while k >= 1.0 {
        cos = 1.0 - x2 / (k * (k + 1.0)) * cos;
        k -= 2.0;
    }
    (sin, cos)
}
