//! `Room`: where one leg's foot may stand without that leg coming near any other. `Gait` keeps
//! every foot inside its room, planted or in the air, so no two legs ever pass through each
//! other however the body walks and turns; this module works the rooms out from the legs and
//! says how long a foot has before the body's motion carries it out of its room.
//!
//! A room is a wedge seen from the leg's hip, around the direction of its rest point, cut by a
//! circle about the rest point (the gait's `trigger`, the stride a foot may fall behind). The
//! wedge's two sides are found once, when the gait is made: each pair of legs is swung toward
//! each other about their hips, the same angle each, until their segments (hip to knee, knee to
//! foot, the knee placed as `Gait::poses` places it) come within the gait's `clearance`; each leg
//! gets the angle that stays clear, on the side it was swung to. Then the gait plans with a
//! share of that (`PLAN`), so a foot that a fast frame, a tilted body or a sudden turn carries a
//! little past its plan still stands clear. Body-frame, top-down, `f32`; presentation only.

use glam::{Vec2, Vec3};

use super::{two_bone, LegSpec};

/// The share of the clear wedge the gait plans with: the rest is margin for what it cannot
/// foresee (an uneven frame, a reversed turn, the body's tilt).
const PLAN: f32 = 0.72;

/// The widest a wedge's side may be, radians: past this the stride circle bounds a foot anyway.
const WIDEST: f32 = 1.2;

/// The angle step the wedges are found in, radians (a quarter of a degree).
const SCAN: f32 = 0.25 * std::f32::consts::PI / 180.0;

/// How a foot moves in the body's frame: the body's velocity in its own frame and its turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Motion {
    /// The body's velocity, metres a second, in its own frame (x forward, y left).
    pub velocity: Vec2,
    /// Radians a second, counter-clockwise.
    pub turn: f32,
}

impl Motion {
    /// Where a ground point now at body-frame `at` will be in the body's frame `t` seconds on,
    /// if the body keeps this motion (its world velocity and its turn).
    pub fn carry(&self, at: Vec2, t: f32) -> Vec2 {
        Vec2::from_angle(-self.turn * t).rotate(at - self.velocity * t)
    }
}

/// One leg's room (see the module header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
    hip: Vec2,
    rest: Vec2,
    /// The rest direction from the hip, a unit vector.
    facing: Vec2,
    /// The wedge's planned sides, radians: counter-clockwise and clockwise of `facing`.
    ccw: f32,
    cw: f32,
    /// The stride circle's radius about `rest`, metres.
    stride: f32,
}

impl Room {
    /// The signed angle of body-frame point `at` from the rest direction, seen from the hip
    /// (counter-clockwise positive).
    fn angle(&self, at: Vec2) -> f32 {
        let d = at - self.hip;
        self.facing.perp_dot(d).atan2(self.facing.dot(d))
    }

    /// Whether body-frame point `at` is in the room, its sides and stride taken at `share` of
    /// their planned size.
    pub fn holds(&self, at: Vec2, share: f32) -> bool {
        let a = self.angle(at);
        (at - self.hip).length_squared() > 1e-6
            && a <= self.ccw * share
            && a >= -self.cw * share
            && (at - self.rest).length() <= self.stride * share
    }

    /// The nearest point to `at` inside the room at `share` of its size: turned about the hip
    /// into the wedge, then drawn toward the rest point into the stride circle (the wedge holds
    /// the rest point and is convex, so that keeps it in the wedge).
    pub fn clamp(&self, at: Vec2, share: f32) -> Vec2 {
        let d = at - self.hip;
        let a = self.angle(at);
        let held = a.clamp(-self.cw * share, self.ccw * share);
        let mut p = if (held - a).abs() > 0.0 {
            self.hip + Vec2::from_angle(held).rotate(self.facing) * d.length()
        } else {
            at
        };
        let off = p - self.rest;
        let r = self.stride * share;
        if off.length() > r {
            p = self.rest + off.normalize_or_zero() * r;
        }
        p
    }

    /// How long, seconds, until a ground point now at body-frame `at` leaves the room under
    /// `motion` (0 if it is out already; `horizon` if it stays in that long).
    pub fn time_left(&self, at: Vec2, motion: &Motion, horizon: f32) -> f32 {
        if !self.holds(at, 1.0) {
            return 0.0;
        }
        const STEP: f32 = 1.0 / 120.0;
        let mut inside = 0.0;
        let mut t = STEP;
        while t <= horizon {
            if !self.holds(motion.carry(at, t), 1.0) {
                // Halve the step it left in down to a fraction of a millisecond.
                let mut out = t;
                for _ in 0..6 {
                    let mid = 0.5 * (inside + out);
                    if self.holds(motion.carry(at, mid), 1.0) {
                        inside = mid;
                    } else {
                        out = mid;
                    }
                }
                return inside;
            }
            inside = t;
            t += STEP;
        }
        horizon
    }
}

/// Every leg's room, for legs that must stay `clearance` metres apart and a foot that may fall
/// `stride` metres from its rest point.
pub(super) fn rooms(legs: &[LegSpec], clearance: f32, stride: f32) -> Vec<Room> {
    // Each leg's clear angle counter-clockwise and clockwise.
    let mut clear = vec![[WIDEST; 2]; legs.len()];
    for i in 0..legs.len() {
        for j in i + 1..legs.len() {
            for (si, sj) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let sign = |s: usize| if s == 0 { 1.0 } else { -1.0 };
                let mut ok = 0.0;
                let mut a = 0.0;
                while a <= WIDEST {
                    let gap = leg_gap(&legs[i], sign(si) * a, &legs[j], sign(sj) * a, stride);
                    if gap < clearance {
                        break;
                    }
                    ok = a;
                    a += SCAN;
                }
                if ok < WIDEST {
                    clear[i][si] = clear[i][si].min(ok);
                    clear[j][sj] = clear[j][sj].min(ok);
                }
            }
        }
    }
    legs.iter()
        .zip(clear)
        .map(|(leg, [ccw, cw])| {
            let hip = leg.hip.truncate();
            Room {
                hip,
                rest: leg.rest,
                facing: (leg.rest - hip).normalize_or(Vec2::X),
                ccw: ccw * PLAN,
                cw: cw * PLAN,
                stride: stride.max(0.0),
            }
        })
        .collect()
}

/// The closest two legs come with each foot on the ground turned `ai` and `aj` radians about
/// its hip from its rest point, the body level, each foot anywhere from `stride` nearer its hip
/// to `stride` further out.
fn leg_gap(a: &LegSpec, ai: f32, b: &LegSpec, aj: f32, stride: f32) -> f32 {
    let mut gap = f32::INFINITY;
    for ra in [-stride, 0.0, stride] {
        for rb in [-stride, 0.0, stride] {
            let (ah, ak, af) = joints(a, ai, ra);
            let (bh, bk, bf) = joints(b, aj, rb);
            gap = [
                gap,
                segment_gap(ah, ak, bh, bk),
                segment_gap(ah, ak, bk, bf),
                segment_gap(ak, af, bh, bk),
                segment_gap(ak, af, bk, bf),
            ]
            .into_iter()
            .fold(f32::INFINITY, f32::min);
        }
    }
    gap
}

/// A leg's hip, knee and foot in the level body's frame, its foot turned `angle` about the hip
/// and moved `out` metres further from it.
fn joints(leg: &LegSpec, angle: f32, out: f32) -> (Vec3, Vec3, Vec3) {
    let hip = leg.hip;
    let from = hip.truncate();
    let rest = leg.rest - from;
    let reach = (rest.length() + out).max(0.1);
    let foot =
        (from + Vec2::from_angle(angle).rotate(rest.normalize_or(Vec2::X) * reach)).extend(0.0);
    let knee = two_bone(
        hip,
        foot,
        leg.upper,
        leg.lower,
        super::bend(hip, Vec3::ZERO),
    );
    (hip, knee, foot)
}

/// The closest two segments `a0..a1` and `b0..b1` come.
pub(super) fn segment_gap(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> f32 {
    let d1 = a1 - a0;
    let d2 = b1 - b0;
    let r = a0 - b0;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    if a <= 1e-12 && e <= 1e-12 {
        return r.length();
    }
    let (s, t) = if a <= 1e-12 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 1e-12 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let s = if denom > 1e-12 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t = (b * s + f) / e;
            if t < 0.0 {
                ((-c / a).clamp(0.0, 1.0), 0.0)
            } else if t > 1.0 {
                (((b - c) / a).clamp(0.0, 1.0), 1.0)
            } else {
                (s, t)
            }
        }
    };
    ((a0 + d1 * s) - (b0 + d2 * t)).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_apart_crossing_and_parallel() {
        let gap = segment_gap(
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(0.5, 1.0, -1.0),
            Vec3::new(0.5, 1.0, 1.0),
        );
        assert!((gap - 1.0).abs() < 1e-6);
        let cross = segment_gap(
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::X,
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::Y,
        );
        assert!(cross < 1e-6);
        let par = segment_gap(
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(2.0, 0.5, 0.0),
            Vec3::new(3.0, 0.5, 0.0),
        );
        assert!((par - Vec2::new(1.0, 0.5).length()).abs() < 1e-6);
    }
}
