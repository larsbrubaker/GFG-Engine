//! `Posture`: how a many-legged body carries itself over its legs, so it moves like a living
//! machine rather than a box on rails. The body's height, pitch and roll each ride a spring that
//! is a little under-damped, so changes ease in and settle with a small overshoot. The springs
//! pull toward the sum of what a heavy walker's body does:
//!
//! - **It stands on its feet.** The body rises and falls with the average height of its planted
//!   feet, and tilts to the plane they stand on (a slope, rubble under one side).
//! - **Weight shift.** It sinks a little as its weight moves onto fewer legs, and leans away from
//!   the legs in the air, toward those holding it up.
//! - **Inertia.** The nose rises as it speeds up and dips as it brakes; it rolls into a turn.
//! - **Breath.** Standing still, it rises and falls a hair, slowly, so it never looks switched off.
//! - **Asked-for height.** A game sets how far below (or above) its standing height the body
//!   should sit (`set_height_offset`): a crouch, a squat to fire, rising to look over a wall. The
//!   body moves there on the same spring.
//!
//! The legs follow whatever the body does: `Gait::poses` solves every knee from the body matrix
//! this gives (`Posture::body`), with the planted feet staying put. Presentation only, `f32`.

use glam::{Mat4, Quat, Vec2, Vec3};

use super::{BodyPose, Gait};

/// How a body carries itself: a game's data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostureSpec {
    /// How quickly the body moves to where it is pulled, as a spring's natural frequency in
    /// cycles a second (higher is stiffer).
    pub frequency: f32,
    /// The springs' damping ratio: 1 settles with no overshoot, below 1 overshoots a little.
    pub damping: f32,
    /// How far the body sinks with every leg at the top of its step, metres (a gait's `lift`).
    pub bob: f32,
    /// How far it leans away from the legs in the air, radians per metre of their offset from
    /// the body's centre.
    pub shift: f32,
    /// How far the nose rises as it speeds up, radians per metre a second squared.
    pub pitch_per_accel: f32,
    /// How far it rolls into a turn, radians per radian a second.
    pub roll_per_turn: f32,
    /// The most it ever pitches or rolls, radians.
    pub max_tilt: f32,
    /// How far it rises and falls breathing, metres, and over how many seconds.
    pub breath: f32,
    pub breath_period: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spring {
    value: f32,
    speed: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32, omega: f32, damping: f32) {
        // Semi-implicit Euler, in small enough pieces to stay stable at any frame time.
        let pieces = (dt / (0.25 / omega.max(1e-3))).ceil().clamp(1.0, 16.0);
        let h = dt / pieces;
        for _ in 0..pieces as u32 {
            let accel = omega * omega * (target - self.value) - 2.0 * damping * omega * self.speed;
            self.speed += accel * h;
            self.value += self.speed * h;
        }
    }
}

/// A body's carriage over its legs (see the module header).
#[derive(Clone, Debug, PartialEq)]
pub struct Posture {
    spec: PostureSpec,
    height: Spring,
    pitch: Spring,
    roll: Spring,
    offset: f32,
    last_velocity: Option<Vec2>,
    accel: f32,
    time: f32,
}

impl Posture {
    /// Standing level at its standing height.
    pub fn new(spec: PostureSpec) -> Posture {
        Posture {
            spec,
            height: Spring::default(),
            pitch: Spring::default(),
            roll: Spring::default(),
            offset: 0.0,
            last_velocity: None,
            accel: 0.0,
            time: 0.0,
        }
    }

    /// Sit `offset` metres below the standing height (negative rises above it).
    pub fn set_height_offset(&mut self, offset: f32) {
        self.offset = if offset.is_finite() { offset } else { 0.0 };
    }

    /// The asked-for offset.
    pub fn height_offset(&self) -> f32 {
        self.offset
    }

    /// The body's height above its pose's ground, metres (negative is below its standing height).
    pub fn height(&self) -> f32 {
        self.height.value
    }

    /// Radians, positive dips the nose.
    pub fn pitch(&self) -> f32 {
        self.pitch.value
    }

    /// Radians, positive lifts the left side.
    pub fn roll(&self) -> f32 {
        self.roll.value
    }

    /// Moves on by `dt` seconds for a body at `pose` on the feet of `gait`.
    pub fn update(&mut self, dt: f32, pose: &BodyPose, gait: &Gait) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        if dt == 0.0 {
            return;
        }
        let s = self.spec;
        self.time += dt;

        // Inertia: the forward acceleration, eased so one uneven frame does not jolt the nose.
        let forward = Vec2::new(pose.yaw.cos(), pose.yaw.sin());
        let accel_now = self
            .last_velocity
            .map_or(0.0, |v| (pose.velocity - v).dot(forward) / dt);
        self.last_velocity = Some(pose.velocity);
        self.accel += (accel_now - self.accel) * (1.0 - (-10.0 * dt).exp());

        // The feet, in the body's frame (yaw only): where they stand and which are lifted.
        let turn = Quat::from_rotation_z(-pose.yaw);
        let feet = gait.feet();
        let mut planted: Vec<Vec3> = Vec::new();
        let mut lifted = Vec2::ZERO;
        let mut lift_total = 0.0;
        for f in &feet {
            if f.lift == 0.0 {
                planted.push(turn * (f.at - pose.position));
            }
            lifted += f.leg.rest * f.lift;
            lift_total += f.lift;
        }
        let n = feet.len().max(1) as f32;

        // Standing on the feet: their mean height and the plane through them.
        let (ground_height, slope) = plane(&planted);
        let (terrain_pitch, terrain_roll) = (-slope.x.atan(), slope.y.atan());

        // Weight shift: lean toward the feet holding the body up.
        let shift = if lift_total > 0.0 {
            lifted / n * s.shift
        } else {
            Vec2::ZERO
        };

        let breath = if s.breath_period > 0.0 {
            s.breath * (self.time * std::f32::consts::TAU / s.breath_period).sin()
        } else {
            0.0
        };
        let height = ground_height - self.offset - s.bob * gait.lift() * 2.0 + breath;
        let pitch = terrain_pitch - self.accel * s.pitch_per_accel - shift.x;
        let roll = terrain_roll - pose.yaw_rate * s.roll_per_turn + shift.y;

        let omega = s.frequency.max(0.01) * std::f32::consts::TAU;
        let max = s.max_tilt.abs();
        self.height.step(height, dt, omega, s.damping);
        self.pitch
            .step(pitch.clamp(-max, max), dt, omega, s.damping);
        self.roll.step(roll.clamp(-max, max), dt, omega, s.damping);
        self.pitch.value = self.pitch.value.clamp(-max, max);
        self.roll.value = self.roll.value.clamp(-max, max);
    }

    /// The body's matrix for a body at `pose` whose centre stands `centre` metres above its
    /// origin: raised or lowered, then pitched and rolled about its centre. Hand it to
    /// `Gait::poses`, and place the body's parts on it.
    pub fn body(&self, pose: &BodyPose, centre: f32) -> Mat4 {
        let c = Vec3::new(0.0, 0.0, centre);
        Mat4::from_translation(pose.position + Vec3::Z * self.height.value)
            * Mat4::from_quat(Quat::from_rotation_z(pose.yaw))
            * Mat4::from_translation(c)
            * Mat4::from_quat(
                Quat::from_rotation_y(self.pitch.value) * Quat::from_rotation_x(self.roll.value),
            )
            * Mat4::from_translation(-c)
    }
}

/// The mean height of `points` and the slope (rise per metre along x and along y) of the plane
/// that fits them best; level when there are too few to tell.
fn plane(points: &[Vec3]) -> (f32, Vec2) {
    if points.is_empty() {
        return (0.0, Vec2::ZERO);
    }
    let n = points.len() as f32;
    let mean = points.iter().copied().sum::<Vec3>() / n;
    let (mut xx, mut yy, mut xy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let d = *p - mean;
        xx += d.x * d.x;
        yy += d.y * d.y;
        xy += d.x * d.y;
        xz += d.x * d.z;
        yz += d.y * d.z;
    }
    let det = xx * yy - xy * xy;
    if det.abs() < 1e-6 {
        return (mean.z, Vec2::ZERO);
    }
    let a = (xz * yy - yz * xy) / det;
    let b = (yz * xx - xz * xy) / det;
    (mean.z, Vec2::new(a, b))
}
