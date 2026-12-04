//! Legs never pass through each other: a many-legged walker turning in place at full rate (both
//! ways, even and uneven frame times), walking at speed while turning, reversing its turn
//! suddenly, and driven by a seeded random sweep of speed, turn and heading changes. Every frame,
//! every pair of legs (each leg its two segments, hip to knee and knee to foot, as `Gait::poses`
//! places them) stays at least the gait's clearance apart, for a flat body and for one carried
//! by its posture (tilt and bob), and only one step group is ever in the air. The walker is a
//! six-legged tank at its real proportions; a smaller hexapod checks the rule is not one shape's.

use gfg_anim::legs::{BodyPose, Gait, GaitSpec, LegSpec, Posture, PostureSpec};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::f32::consts::TAU;

/// The tank's body height: its hips stand this high, and its posture pivots about it.
const TANK_HEIGHT: f32 = 1.6;

/// The tank's legs: three on the left as its data gives them, each mirrored on the right with
/// the other group, so the two tripods alternate.
fn tank_legs() -> Vec<LegSpec> {
    let left = [
        ([1.05, 1.1], [2.3, 3.0], 0),
        ([0.0, 1.2], [0.1, 3.4], 1),
        ([-1.05, 1.1], [-2.2, 3.0], 0),
    ];
    let mut legs = Vec::new();
    for (hip, rest, group) in left {
        for (mirror, group) in [(1.0, group), (-1.0, 1 - group)] {
            legs.push(LegSpec {
                hip: Vec3::new(hip[0], hip[1] * mirror, TANK_HEIGHT),
                rest: Vec2::new(rest[0], rest[1] * mirror),
                upper: 2.5,
                lower: 2.8,
                group,
            });
        }
    }
    legs
}

fn tank_gait() -> GaitSpec {
    GaitSpec {
        step_time: 0.22,
        step_height: 0.55,
        trigger: 0.7,
        settle: 0.1,
        lead: 0.5,
        clearance: 0.4,
        min_step_time: 0.03,
    }
}

fn tank_posture() -> PostureSpec {
    PostureSpec {
        frequency: 1.6,
        damping: 0.55,
        bob: 0.12,
        shift: 0.06,
        pitch_per_accel: 0.015,
        roll_per_turn: 0.07,
        max_tilt: 0.22,
        breath: 0.035,
        breath_period: 3.2,
    }
}

/// The small hexapod the other leg tests walk.
fn hexapod() -> Vec<LegSpec> {
    let mut legs = Vec::new();
    for (i, x) in [1.0_f32, 0.0, -1.0].into_iter().enumerate() {
        for (side, y) in [(0_usize, 1.0_f32), (1, -1.0)] {
            legs.push(LegSpec {
                hip: Vec3::new(x * 0.8, y * 0.9, 1.0),
                rest: Vec2::new(x * 1.4, y * 2.2),
                upper: 1.6,
                lower: 2.0,
                group: (i + side) % 2,
            });
        }
    }
    legs
}

fn hexapod_gait() -> GaitSpec {
    GaitSpec {
        step_time: 0.25,
        step_height: 0.4,
        trigger: 0.5,
        settle: 0.08,
        lead: 0.5,
        clearance: 0.25,
        min_step_time: 0.03,
    }
}

/// The closest two segments `a0..a1` and `b0..b1` come.
fn segment_gap(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> f32 {
    let d1 = a1 - a0;
    let d2 = b1 - b0;
    let r = a0 - b0;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (s, t);
    if a <= 1e-12 && e <= 1e-12 {
        return r.length();
    }
    if a <= 1e-12 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-12 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s0 = if denom > 1e-12 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    ((a0 + d1 * s) - (b0 + d2 * t)).length()
}

/// A walker driven frame by frame, checked after every frame.
struct Walk {
    pose: BodyPose,
    gait: Gait,
    posture: Posture,
    clearance: f32,
    /// The quickest a step may be.
    quickest: f32,
    /// The closest any two legs came, and when.
    closest: f32,
    closest_at: f32,
    time: f32,
    steps: usize,
    last_feet: Vec<Vec3>,
    last_planted: Vec<bool>,
    /// Whether the body reports its turn rate eased toward the true one (as a game smoothing
    /// its frames may), so the gait must see the true turn for itself.
    eased: bool,
}

impl Walk {
    fn new(legs: Vec<LegSpec>, spec: GaitSpec, posture: PostureSpec) -> Walk {
        let pose = BodyPose {
            position: Vec3::ZERO,
            yaw: 0.0,
            velocity: Vec2::ZERO,
            yaw_rate: 0.0,
        };
        let gait = Gait::new(legs, spec, &pose);
        let n = gait.legs().len();
        Walk {
            pose,
            gait,
            posture: Posture::new(posture),
            clearance: spec.clearance,
            quickest: spec.min_step_time,
            closest: f32::INFINITY,
            closest_at: 0.0,
            time: 0.0,
            steps: 0,
            last_feet: Vec::new(),
            last_planted: vec![true; n],
            eased: false,
        }
    }

    /// One frame of `dt` seconds: the body turns at `turn` radians a second and moves at
    /// `speed` metres a second toward `heading` radians off its facing.
    fn frame(&mut self, dt: f32, speed: f32, turn: f32, heading: f32) {
        self.time += dt;
        self.pose.yaw_rate = if self.eased {
            self.pose.yaw_rate + (turn - self.pose.yaw_rate) * (1.0 - (-12.0 * dt).exp())
        } else {
            turn
        };
        self.pose.yaw += turn * dt;
        let dir = self.pose.yaw + heading;
        self.pose.velocity = Vec2::new(dir.cos(), dir.sin()) * speed;
        self.pose.position += (self.pose.velocity * dt).extend(0.0);
        self.gait.update(dt, &self.pose);
        self.posture.update(dt, &self.pose, &self.gait);
        let flat = Mat4::from_rotation_translation(
            Quat::from_rotation_z(self.pose.yaw),
            self.pose.position,
        );
        let carried = self.posture.body(&self.pose, TANK_HEIGHT);
        for body in [flat, carried] {
            self.check(body);
        }
        // Count the steps taken, and see that no foot jumps: a planted foot does not move, and
        // one in the air moves no faster than the body carries it plus a step across its reach.
        let poses = self.gait.poses(flat);
        let legs = self.gait.legs().to_vec();
        for (i, (l, leg)) in poses.iter().zip(&legs).enumerate() {
            if self.last_planted[i] && !l.planted {
                self.steps += 1;
            }
            if let Some(last) = self.last_feet.get(i) {
                let moved = (l.foot - *last).length();
                // A foot planted at both ends of a frame has not moved, unless a whole step fit
                // in the frame (a frame longer than the quickest step).
                if self.last_planted[i] && l.planted && dt <= self.quickest {
                    assert!(
                        moved < 1e-4,
                        "a planted foot slid {moved} m at {}",
                        self.time
                    );
                }
                let reach = leg.upper + leg.lower;
                let carried = (speed + turn.abs() * reach * 1.5) * dt;
                let stepping = 2.0 * reach / self.quickest * dt;
                assert!(
                    moved <= carried + stepping + 1e-3,
                    "leg {i} jumped {moved} m in {dt} s at {}",
                    self.time
                );
            }
            self.last_planted[i] = l.planted;
        }
        self.last_feet = poses.iter().map(|l| l.foot).collect();
    }

    fn check(&mut self, body: Mat4) {
        let poses = self.gait.poses(body);
        let legs = self.gait.legs();
        let lifted: Vec<usize> = legs
            .iter()
            .zip(&poses)
            .filter(|(_, l)| !l.planted)
            .map(|(leg, _)| leg.group)
            .collect();
        assert!(
            lifted.windows(2).all(|w| w[0] == w[1]),
            "one group in the air at a time: {lifted:?} at {}",
            self.time
        );
        for i in 0..poses.len() {
            for j in i + 1..poses.len() {
                let a = &poses[i];
                let b = &poses[j];
                let gap = [
                    segment_gap(a.hip, a.knee, b.hip, b.knee),
                    segment_gap(a.hip, a.knee, b.knee, b.foot),
                    segment_gap(a.knee, a.foot, b.hip, b.knee),
                    segment_gap(a.knee, a.foot, b.knee, b.foot),
                ]
                .into_iter()
                .fold(f32::INFINITY, f32::min);
                if gap < self.closest {
                    self.closest = gap;
                    self.closest_at = self.time;
                }
                assert!(
                    gap >= self.clearance,
                    "legs {i} and {j} came {gap:.3} m apart (clearance {}) at {:.3} s, \
                     yaw rate {:.2}, speed {:.2}",
                    self.clearance,
                    self.time,
                    self.pose.yaw_rate,
                    self.pose.velocity.length()
                );
            }
        }
    }
}

/// Frame times that wander between 144 and 20 frames a second.
const UNEVEN: [f32; 8] = [
    1.0 / 60.0,
    1.0 / 30.0,
    1.0 / 144.0,
    1.0 / 45.0,
    1.0 / 20.0,
    1.0 / 90.0,
    1.0 / 75.0,
    1.0 / 24.0,
];

#[test]
fn the_tank_at_rest_stands_clear_of_itself() {
    let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
    for _ in 0..60 {
        w.frame(1.0 / 60.0, 0.0, 0.0, 0.0);
    }
    assert_eq!(w.steps, 0, "standing still, it does not step");
}

#[test]
fn turning_in_place_at_full_rate_never_crosses_legs() {
    for turn in [TAU, -TAU] {
        let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
        for _ in 0..(60 * 5) {
            w.frame(1.0 / 60.0, 0.0, turn, 0.0);
        }
        // Five full turns: it keeps stepping, many steps a second, to keep its legs apart.
        assert!(w.steps > 60, "it steps to keep up: {} steps", w.steps);
    }
}

#[test]
fn turning_in_place_at_uneven_frame_times_never_crosses_legs() {
    for turn in [TAU, -TAU] {
        let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
        let mut i = 0;
        while w.time < 5.0 {
            w.frame(UNEVEN[i % UNEVEN.len()], 0.0, turn, 0.0);
            i += 1;
        }
    }
}

#[test]
fn walking_at_speed_while_turning_at_full_rate_never_crosses_legs() {
    for turn in [TAU, -TAU, TAU * 0.5, -TAU * 0.25] {
        for heading in [0.0, 0.5, -1.2, std::f32::consts::PI] {
            let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
            // Speeding up from still, then holding speed and turn.
            for k in 0..(60 * 4) {
                let speed = 4.0 * (k as f32 / 30.0).min(1.0);
                w.frame(1.0 / 60.0, speed, turn, heading);
            }
        }
    }
}

#[test]
fn sudden_turn_reversals_never_cross_legs() {
    for speed in [0.0, 2.0, 4.0] {
        // Flipping the turn after different lengths of time catches the gait mid-step.
        for hold in [0.05, 0.1, 0.13, 0.2, 0.31, 0.5] {
            let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
            let mut turn = TAU;
            let mut next = hold;
            let mut i = 0;
            while w.time < 4.0 {
                if w.time >= next {
                    turn = -turn;
                    next += hold;
                }
                w.frame(UNEVEN[i % 3], speed, turn, 0.0);
                i += 1;
            }
        }
    }
}

/// A small, seeded generator, so the sweep is the same on every run and every machine.
struct Lcg(u64);

impl Lcg {
    /// The next number in 0..1.
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// Random drives: every so often a new speed (still to full), turn (either way, up to a full
/// turn a second, sometimes none) and heading, at random frame times.
fn sweep(legs: Vec<LegSpec>, spec: GaitSpec, seed: u64, seconds: f32, eased: bool) -> Walk {
    let mut rng = Lcg(seed);
    let mut w = Walk::new(legs, spec, tank_posture());
    w.eased = eased;
    let (mut speed, mut turn, mut heading) = (0.0, 0.0, 0.0);
    let mut next = 0.0;
    while w.time < seconds {
        if w.time >= next {
            speed = if rng.next() < 0.2 {
                0.0
            } else {
                rng.range(0.0, 4.0)
            };
            turn = match rng.next() {
                r if r < 0.15 => 0.0,
                r if r < 0.5 => TAU * rng.range(-1.0, 1.0),
                r if r < 0.75 => TAU,
                _ => -TAU,
            };
            heading = if rng.next() < 0.5 {
                0.0
            } else {
                rng.range(-std::f32::consts::PI, std::f32::consts::PI)
            };
            next += rng.range(0.05, 0.8);
        }
        let dt = if rng.next() < 0.7 {
            1.0 / 60.0
        } else {
            rng.range(1.0 / 144.0, 1.0 / 20.0)
        };
        w.frame(dt, speed, turn, heading);
    }
    w
}

#[test]
fn a_seeded_random_drive_never_crosses_the_tanks_legs() {
    for seed in [1, 7, 42, 2024, 31337] {
        let w = sweep(tank_legs(), tank_gait(), seed, 20.0, false);
        assert!(w.closest.is_finite() && w.steps > 0);
    }
}

#[test]
fn a_seeded_random_drive_never_crosses_a_smaller_hexapods_legs() {
    for seed in [3, 11, 99] {
        sweep(hexapod(), hexapod_gait(), seed, 15.0, false);
    }
}

#[test]
fn a_lagging_reported_turn_rate_never_crosses_legs() {
    // The body says it turns at a rate eased toward the true one, a frame or more behind: the
    // gait sees the true turn between frames and does not trust the report alone.
    for seed in [5, 8, 13] {
        sweep(tank_legs(), tank_gait(), seed, 20.0, true);
    }
}

#[test]
fn turning_faster_takes_more_steps() {
    let steps = |turn: f32| {
        let mut w = Walk::new(tank_legs(), tank_gait(), tank_posture());
        for _ in 0..(60 * 3) {
            w.frame(1.0 / 60.0, 0.0, turn, 0.0);
        }
        w.steps
    };
    let slow = steps(TAU * 0.25);
    let fast = steps(TAU);
    assert!(
        fast * 2 > slow * 3,
        "a quarter-rate turn {slow} steps, full rate {fast}"
    );
}
