//! Procedural legs for a many-legged walker (a hexapod tank, a spider, a crab): the simulation
//! moves a body, and `Gait` places the feet. A planted foot stays where it landed while the
//! body moves over it; when it falls too far behind where it would rest, it steps, lifting in an
//! arc and landing ahead of the body, so the legs keep up at any speed and turn. Legs step in
//! groups (a hexapod's two tripods): only one group is in the air at a time, so the body always
//! stands on the other. Standing still, any foot left out of place steps home, so a stopped
//! walker settles into its rest stance. Knees are placed by `two_bone`, bent toward a hint (up
//! and out, for a spider's high knees).
//!
//! `posture` carries the body over the legs: it rises, lowers, pitches and rolls on springs
//! (weight shift, inertia, the ground under the feet, an asked-for crouch), and its body matrix is
//! what `Gait::poses` solves the knees from, so the legs follow every tilt organically.
//!
//! The body's frame is x forward, y left, z up, its origin on the ground under the body's
//! centre; `BodyPose` puts that frame in the world (x east, y north, z up) by a position and a
//! yaw. This is presentation: `f32`, glam's types, and nothing the simulation reads.

pub mod posture;

pub use posture::{Posture, PostureSpec};

use glam::{Mat4, Quat, Vec2, Vec3};

/// One leg, in the body's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegSpec {
    /// Where the leg joins the body, relative to the body's origin (body height included).
    pub hip: Vec3,
    /// Where the foot rests on the ground (z = 0), relative to the body's origin.
    pub rest: Vec2,
    /// From hip to knee, metres.
    pub upper: f32,
    /// From knee to foot, metres.
    pub lower: f32,
    /// The step group: legs of one group step together, one group at a time.
    pub group: usize,
}

/// How the legs step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaitSpec {
    /// Seconds a foot is in the air.
    pub step_time: f32,
    /// How high a foot lifts at the top of its arc, metres.
    pub step_height: f32,
    /// How far a foot may fall from its rest point, metres, before its group steps while the body
    /// moves.
    pub trigger: f32,
    /// How far out of place a foot may stand while the body is still, metres, before its group
    /// steps home.
    pub settle: f32,
    /// How far ahead of its rest point a foot lands, as a share of the distance the body covers
    /// in one step (0.5 lands half a stride ahead, so the foot passes its rest point mid-stance).
    pub lead: f32,
}

/// Where the body stands now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyPose {
    /// The body's origin on the ground, world metres.
    pub position: Vec3,
    /// Radians counter-clockwise from east.
    pub yaw: f32,
    /// World metres a second.
    pub velocity: Vec2,
    /// Radians a second, counter-clockwise.
    pub yaw_rate: f32,
}

impl BodyPose {
    /// A body-frame point in the world, the yaw only (no body tilt).
    pub fn to_world(&self, local: Vec3) -> Vec3 {
        self.position + Quat::from_rotation_z(self.yaw) * local
    }
}

/// One leg's joints in the world, for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegPose {
    pub hip: Vec3,
    pub knee: Vec3,
    pub foot: Vec3,
    /// Whether the foot is on the ground.
    pub planted: bool,
}

/// One foot as `Gait::feet` reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootState {
    pub leg: LegSpec,
    /// In the world.
    pub at: Vec3,
    /// 0 planted, up to 1 at the top of its step.
    pub lift: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Foot {
    at: Vec3,
    swing: Option<Swing>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Swing {
    from: Vec3,
    /// 0 when it lifts, 1 when it lands.
    t: f32,
}

/// The feet of one walker (see the module header).
#[derive(Clone, Debug, PartialEq)]
pub struct Gait {
    legs: Vec<LegSpec>,
    spec: GaitSpec,
    feet: Vec<Foot>,
}

/// Below this speed (metres a second) and turn (radians a second) the body counts as still.
const STILL_SPEED: f32 = 0.05;
const STILL_TURN: f32 = 0.05;

impl Gait {
    /// Legs standing at rest under a body at `pose`.
    pub fn new(legs: Vec<LegSpec>, spec: GaitSpec, pose: &BodyPose) -> Gait {
        let feet = legs
            .iter()
            .map(|leg| Foot {
                at: pose.to_world(leg.rest.extend(0.0)),
                swing: None,
            })
            .collect();
        Gait { legs, spec, feet }
    }

    /// The legs it was made with.
    pub fn legs(&self) -> &[LegSpec] {
        &self.legs
    }

    /// Moves the feet on by `dt` seconds for a body now at `pose`, on flat ground at the body's
    /// own height.
    pub fn update(&mut self, dt: f32, pose: &BodyPose) {
        let flat = pose.position.z;
        self.update_on(dt, pose, &|_| flat);
    }

    /// Moves the feet on by `dt` seconds for a body now at `pose`, on ground whose height at a
    /// point (east, north) is `ground`: each foot lands on the ground where it comes down, so on
    /// rubble and slopes the feet stand at their own heights and the body's posture
    /// (`posture::Posture`) settles onto them.
    pub fn update_on(&mut self, dt: f32, pose: &BodyPose, ground: &dyn Fn(Vec2) -> f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let step_time = self.spec.step_time.max(1e-3);
        // Feet in the air move on, toward where their rest point will be when they land.
        for (leg, foot) in self.legs.iter().zip(self.feet.iter_mut()) {
            let Some(swing) = foot.swing.as_mut() else {
                continue;
            };
            swing.t = (swing.t + dt / step_time).min(1.0);
            let ahead = (1.0 - swing.t) * step_time + self.spec.lead * step_time;
            let target = landing(leg, pose, ahead, ground);
            let s = smoothstep(swing.t);
            let mut at = swing.from.lerp(target, s);
            at.z += self.spec.step_height * (std::f32::consts::PI * swing.t).sin();
            if swing.t >= 1.0 {
                foot.at = target;
                foot.swing = None;
            } else {
                foot.at = at;
            }
        }
        if self.feet.iter().any(|f| f.swing.is_some()) {
            return;
        }
        // All feet down: the group furthest out of place steps, if it is out far enough.
        let moving = pose.velocity.length() > STILL_SPEED || pose.yaw_rate.abs() > STILL_TURN;
        let threshold = if moving {
            self.spec.trigger
        } else {
            self.spec.settle
        };
        let errors: Vec<f32> = self
            .legs
            .iter()
            .zip(&self.feet)
            .map(|(leg, foot)| {
                let home = pose.to_world(leg.rest.extend(0.0));
                (foot.at - home).truncate().length()
            })
            .collect();
        let groups = self.legs.iter().map(|l| l.group + 1).max().unwrap_or(0);
        let worst = (0..groups)
            .map(|g| {
                let e = self
                    .legs
                    .iter()
                    .zip(&errors)
                    .filter(|(l, _)| l.group == g)
                    .map(|(_, e)| *e)
                    .fold(0.0_f32, f32::max);
                (g, e)
            })
            .fold(None::<(usize, f32)>, |best, (g, e)| match best {
                Some((_, be)) if be >= e => best,
                _ => Some((g, e)),
            });
        if let Some((group, error)) = worst {
            if error > threshold {
                let small = self.spec.settle * 0.5;
                for ((leg, foot), e) in self.legs.iter().zip(self.feet.iter_mut()).zip(&errors) {
                    if leg.group == group && *e > small {
                        foot.swing = Some(Swing {
                            from: foot.at,
                            t: 0.0,
                        });
                    }
                }
            }
        }
    }

    /// Every foot: its leg, where it is, and how high in its step it is (0 planted, 1 at the
    /// top of its arc), in the legs' order.
    pub fn feet(&self) -> Vec<FootState> {
        self.legs
            .iter()
            .zip(&self.feet)
            .map(|(leg, foot)| FootState {
                leg: *leg,
                at: foot.at,
                lift: foot
                    .swing
                    .map_or(0.0, |s| (std::f32::consts::PI * s.t).sin()),
            })
            .collect()
    }

    /// The share of feet in the air, weighted by how high they are (0 to 1): a body sinks a
    /// little as its weight shifts onto fewer legs.
    pub fn lift(&self) -> f32 {
        if self.feet.is_empty() {
            return 0.0;
        }
        let sum: f32 = self
            .feet
            .iter()
            .filter_map(|f| f.swing.map(|s| (std::f32::consts::PI * s.t).sin()))
            .sum();
        sum / self.feet.len() as f32
    }

    /// Every leg's hip, knee and foot in the world, for a body drawn with `body` (its frame to
    /// the world, tilt and bob included). Knees bend up and away from the body.
    pub fn poses(&self, body: Mat4) -> Vec<LegPose> {
        let centre = body.transform_point3(Vec3::ZERO);
        self.legs
            .iter()
            .zip(&self.feet)
            .map(|(leg, foot)| {
                let hip = body.transform_point3(leg.hip);
                let mut out = hip - centre;
                out.z = 0.0;
                let bend = out.normalize_or_zero() + Vec3::Z * 1.5;
                let knee = two_bone(hip, foot.at, leg.upper, leg.lower, bend);
                LegPose {
                    hip,
                    knee,
                    foot: foot.at,
                    planted: foot.swing.is_none(),
                }
            })
            .collect()
    }
}

/// Where a leg's rest point will be `ahead` seconds from now, if the body keeps its velocity
/// and turn, on the ground there.
fn landing(leg: &LegSpec, pose: &BodyPose, ahead: f32, ground: &dyn Fn(Vec2) -> f32) -> Vec3 {
    let later = BodyPose {
        position: pose.position + (pose.velocity * ahead).extend(0.0),
        yaw: pose.yaw + pose.yaw_rate * ahead,
        ..*pose
    };
    let mut at = later.to_world(leg.rest.extend(0.0));
    at.z = ground(at.truncate());
    at
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The knee of a two-bone limb from `hip` to `foot` (bone lengths `upper` and `lower`), bent
/// toward `bend`. A foot out of reach straightens the limb toward it; one too near folds it as
/// far as the bones allow.
pub fn two_bone(hip: Vec3, foot: Vec3, upper: f32, lower: f32, bend: Vec3) -> Vec3 {
    let to_foot = foot - hip;
    let dist = to_foot.length();
    let dir = if dist > 1e-6 {
        to_foot / dist
    } else {
        Vec3::NEG_Z
    };
    let min = (upper - lower).abs() + 1e-4;
    let max = (upper + lower - 1e-4).max(min);
    let d = dist.clamp(min, max);
    // The law of cosines: the angle at the hip between the line to the foot and the upper bone.
    let cos_a = ((upper * upper + d * d - lower * lower) / (2.0 * upper * d)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
    // The bend hint, made square to the line to the foot.
    let mut side = bend - dir * bend.dot(dir);
    if side.length_squared() < 1e-8 {
        side = dir.any_orthonormal_vector();
    }
    let side = side.normalize();
    hip + dir * (upper * cos_a) + side * (upper * sin_a)
}
