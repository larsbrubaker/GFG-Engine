//! Procedural legs for a many-legged walker (a hexapod tank, a spider, a crab): the simulation
//! moves a body, and `Gait` places the feet. A planted foot stays where it landed while the
//! body moves over it; before the body's motion carries it out of its room, it steps, lifting in
//! an arc and landing ahead, so the legs keep up at any speed and turn. Legs step in groups (a
//! hexapod's two tripods): only one group is in the air at a time, so the body always stands on
//! the other. Standing still, any foot left out of place steps home, so a stopped walker settles
//! into its rest stance. Knees are placed by `two_bone`, bent toward a hint (up and out, for a
//! spider's high knees).
//!
//! **Legs never pass through each other.** Each foot has a room (`room`): a wedge seen from its
//! hip, sized when the gait is made so that no two legs come within the gait's `clearance`
//! while their feet are in their rooms. A foot is kept in its room at all times: it lands inside
//! it, a planted foot steps before the body's motion carries it out, a group lifts early when
//! waiting would leave the other group's planted feet no time to stand through its step, and a
//! step is quickened (never below `min_step_time`) when the planted feet's time runs short. So
//! a fast turn makes more, quicker steps rather than crossed legs. The gait looks ahead with
//! both the turn and velocity it is told and those it measures between frames, and moves on in
//! small steps however long a frame is, so an uneven frame or a sudden reversal does not catch
//! it out. A foot in the air travels in the body's frame, from where it lifted to where it will
//! land, so it stays in its room while the body turns under it.
//!
//! A walker with physical legs tells the gait the truth with `Gait::stand_at`: a foot that was
//! stopped short of where the gait planted it, or slipped, steps on from where it really is.
//!
//! `posture` carries the body over the legs: it rises, lowers, pitches and rolls on springs
//! (weight shift, inertia, the ground under the feet, an asked-for crouch), and its body matrix is
//! what `Gait::poses` solves the knees from, so the legs follow every tilt organically.
//!
//! The body's frame is x forward, y left, z up, its origin on the ground under the body's
//! centre; `BodyPose` puts that frame in the world (x east, y north, z up) by a position and a
//! yaw. This is presentation: `f32`, glam's types, and nothing the simulation reads.

pub mod posture;
mod room;

pub use posture::{Posture, PostureSpec};

use glam::{Mat4, Quat, Vec2, Vec3};
use room::{Motion, Room};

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
    /// Seconds a foot is in the air, at most: a step is quicker when the body turns or moves
    /// fast enough that the planted feet cannot stand through a full one.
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
    /// The closest any two legs' centre lines (hip to knee to foot) may come, metres: a little
    /// more than the legs are drawn thick. The rest stance must leave at least this much.
    pub clearance: f32,
    /// The quickest a step may be, seconds, lift to landing: how fast feet patter when the body
    /// turns hard. Short enough that the planted feet can stand through it at the fastest turn.
    pub min_step_time: f32,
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

    /// A world point's place on the ground in the body's frame, top-down (yaw only).
    fn seen_from(&self, world: Vec3) -> Vec2 {
        Vec2::from_angle(-self.yaw).rotate((world - self.position).truncate())
    }

    /// A body-frame ground point in the world, top-down.
    fn flat_world(&self, local: Vec2) -> Vec2 {
        self.position.truncate() + Vec2::from_angle(self.yaw).rotate(local)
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
    /// Where it lifted, in the body's frame (top-down), and the ground height there.
    from: Vec2,
    from_z: f32,
    /// 0 when it lifts, 1 when it lands.
    t: f32,
    /// Seconds the whole step takes; shortened when the planted feet's time runs short.
    duration: f32,
    /// Whether it steps home (to its rest point) rather than ahead.
    home: bool,
}

/// The feet of one walker (see the module header).
#[derive(Clone, Debug, PartialEq)]
pub struct Gait {
    legs: Vec<LegSpec>,
    spec: GaitSpec,
    rooms: Vec<Room>,
    feet: Vec<Foot>,
    /// The body as the last update left it, to move on from in small steps and to measure its
    /// motion by.
    last: BodyPose,
}

/// Below this speed (metres a second) and turn (radians a second) the body counts as still.
const STILL_SPEED: f32 = 0.05;
const STILL_TURN: f32 = 0.05;

/// The longest piece of a frame the gait moves on by at once, seconds, and the most pieces.
const PIECE: f32 = 1.0 / 120.0;
const MOST_PIECES: f32 = 32.0;

/// The share of the planted feet's time left that a step may take: the rest is margin.
const STEP_SHARE: f32 = 0.8;

/// The share of its room a foot lands within, so it lands with room to spare on every side.
const LAND_SHARE: f32 = 0.9;

/// How far ahead the gait looks for a foot leaving its room, seconds.
const HORIZON: f32 = 1.0;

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
        let rooms = room::rooms(&legs, spec.clearance.max(0.0), spec.trigger);
        Gait {
            legs,
            spec,
            rooms,
            feet,
            last: *pose,
        }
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
    /// (`posture::Posture`) settles onto them. A long frame is taken in short pieces, the body
    /// carried between its last pose and this one.
    pub fn update_on(&mut self, dt: f32, pose: &BodyPose, ground: &dyn Fn(Vec2) -> f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let last = self.last;
        let turned = wrap(pose.yaw - last.yaw);
        let moved = (pose.position - last.position).truncate();
        // The motion as measured over the frame: a game may ease or lag the rates it reports.
        let measured = (dt > 0.0).then(|| (moved / dt, turned / dt));
        let pieces = (dt / PIECE).ceil().clamp(1.0, MOST_PIECES) as u32;
        let h = dt / pieces as f32;
        for k in 1..=pieces {
            let f = k as f32 / pieces as f32;
            let at = if k == pieces {
                *pose
            } else {
                BodyPose {
                    position: last.position.lerp(pose.position, f),
                    yaw: last.yaw + turned * f,
                    velocity: last.velocity.lerp(pose.velocity, f),
                    yaw_rate: last.yaw_rate + (pose.yaw_rate - last.yaw_rate) * f,
                }
            };
            self.step(h, &at, measured, ground);
        }
        self.last = *pose;
    }

    /// One short piece of an update: `h` seconds, the body now at `pose`.
    fn step(
        &mut self,
        h: f32,
        pose: &BodyPose,
        measured: Option<(Vec2, f32)>,
        ground: &dyn Fn(Vec2) -> f32,
    ) {
        let into_body = Vec2::from_angle(-pose.yaw);
        let told = Motion {
            velocity: into_body.rotate(pose.velocity),
            turn: pose.yaw_rate,
        };
        let mut motions = vec![told];
        if let Some((v, w)) = measured {
            motions.push(Motion {
                velocity: into_body.rotate(v),
                turn: w,
            });
        }
        // How long each foot has before it must be off the ground: the worse of what the body
        // says it is doing and what it was seen doing.
        let time_left = |room: &Room, at: Vec2| {
            motions
                .iter()
                .map(|m| room.time_left(at, m, HORIZON))
                .fold(HORIZON, f32::min)
        };
        let planted_left: Vec<f32> = self
            .rooms
            .iter()
            .zip(&self.feet)
            .map(|(room, foot)| match foot.swing {
                None => time_left(room, pose.seen_from(foot.at)),
                Some(_) => f32::INFINITY,
            })
            .collect();
        let standing_left = planted_left.iter().copied().fold(f32::INFINITY, f32::min);

        // Feet in the air move on toward where they will land, quickened if the planted feet
        // cannot stand through the rest of the step.
        let quickest = self.spec.min_step_time.max(1e-3);
        for ((leg, room), foot) in self.legs.iter().zip(&self.rooms).zip(self.feet.iter_mut()) {
            let Some(swing) = foot.swing.as_mut() else {
                continue;
            };
            let left = (1.0 - swing.t) * swing.duration;
            let allowed = standing_left * STEP_SHARE;
            if left > allowed && swing.t < 1.0 {
                let wanted = allowed / (1.0 - swing.t);
                swing.duration = wanted.max(quickest.min(swing.duration));
            }
            swing.t = (swing.t + h / swing.duration.max(1e-3)).min(1.0);
            let remaining = (1.0 - swing.t) * swing.duration;
            let target = if swing.home {
                leg.rest
            } else {
                landing(leg, room, &told, remaining, self.spec.lead * swing.duration)
            };
            let world = pose.flat_world(target);
            let land_z = ground(world);
            let s = smoothstep(swing.t);
            if swing.t >= 1.0 {
                foot.at = world.extend(land_z);
                foot.swing = None;
            } else {
                let flat = pose.flat_world(swing.from.lerp(target, s));
                let z = swing.from_z
                    + (land_z - swing.from_z) * s
                    + self.spec.step_height * (std::f32::consts::PI * swing.t).sin();
                foot.at = flat.extend(z);
            }
        }
        if self.feet.iter().any(|f| f.swing.is_some()) {
            return;
        }

        let errors: Vec<f32> = self
            .legs
            .iter()
            .zip(&self.feet)
            .map(|(leg, foot)| (pose.seen_from(foot.at) - leg.rest).length())
            .collect();
        let groups = self.legs.iter().map(|l| l.group + 1).max().unwrap_or(0);
        let moving = motions
            .iter()
            .any(|m| m.velocity.length() > STILL_SPEED || m.turn.abs() > STILL_TURN);
        let small = self.spec.settle * 0.5;
        if !moving {
            // Still: the group furthest out of place steps home, if it is out far enough.
            let worst = (0..groups).map(|g| (g, self.group_max(g, &errors))).fold(
                None::<(usize, f32)>,
                |best, (g, e)| match best {
                    Some((_, be)) if be >= e => best,
                    _ => Some((g, e)),
                },
            );
            if let Some((group, error)) = worst {
                if error > self.spec.settle {
                    self.raise(group, pose, &errors, small, self.spec.step_time, true);
                }
            }
            return;
        }

        // Moving: how long a foot standing where it would land could stand, for each leg; a step
        // takes a share of that, so the other group can stand through it.
        let fresh: Vec<f32> = self
            .legs
            .iter()
            .zip(&self.rooms)
            .map(|(leg, room)| {
                let land = landing(leg, room, &told, 0.0, self.spec.lead * self.spec.step_time);
                time_left(room, land)
            })
            .collect();
        // The group to step: the one whose feet must leave their rooms soonest, and of those
        // (a sudden reversal can leave both out) the one standing furthest out of place.
        let mut pick: Option<(usize, (f32, f32), f32)> = None;
        for g in 0..groups {
            let mine = |i: &usize| self.legs[*i].group == g;
            let own = (0..self.legs.len())
                .filter(mine)
                .map(|i| planted_left[i])
                .fold(f32::INFINITY, f32::min);
            let others = (0..self.legs.len())
                .filter(|i| !mine(i))
                .map(|i| planted_left[i])
                .fold(f32::INFINITY, f32::min);
            let others_fresh = (0..self.legs.len())
                .filter(|i| !mine(i))
                .map(|i| fresh[i])
                .fold(HORIZON, f32::min);
            let wanted =
                (others_fresh * STEP_SHARE).clamp(quickest, self.spec.step_time.max(quickest));
            // Step now if a foot of this group is about to leave its room, or if waiting any
            // longer would leave the others too little time to stand through the step.
            let due = own <= h.max(1e-4) || others <= wanted / STEP_SHARE + h;
            let lifts = (0..self.legs.len()).any(|i| mine(&i) && errors[i] > small);
            let urgency = (own, -self.group_max(g, &errors));
            if due && lifts && pick.is_none_or(|(_, best, _)| urgency < best) {
                let duration = (others * STEP_SHARE).clamp(quickest, wanted.max(quickest));
                pick = Some((g, urgency, duration));
            }
        }
        if let Some((group, _, duration)) = pick {
            // Every foot of the group steps, even one standing near its rest point, so the
            // group stays together and no foot is left behind to run out of room on its own.
            self.raise(group, pose, &errors, -1.0, duration, false);
        }
    }

    /// The furthest any foot of `group` stands from its rest point.
    fn group_max(&self, group: usize, errors: &[f32]) -> f32 {
        self.legs
            .iter()
            .zip(errors)
            .filter(|(l, _)| l.group == group)
            .map(|(_, e)| *e)
            .fold(0.0_f32, f32::max)
    }

    /// Lifts every foot of `group` further than `small` from its rest point, for a step of
    /// `duration` seconds.
    fn raise(
        &mut self,
        group: usize,
        pose: &BodyPose,
        errors: &[f32],
        small: f32,
        duration: f32,
        home: bool,
    ) {
        for ((leg, foot), e) in self.legs.iter().zip(self.feet.iter_mut()).zip(errors) {
            if leg.group == group && *e > small {
                foot.swing = Some(Swing {
                    from: pose.seen_from(foot.at),
                    from_z: foot.at.z,
                    t: 0.0,
                    duration,
                    home,
                });
            }
        }
    }

    /// Tells the gait where leg `leg`'s planted foot really stands, in the world. For a walker
    /// whose legs are physical: a foot stopped short by something in its way, or one that
    /// slipped, is not where the gait put it, and the gait must step from where it is. A foot
    /// in the air, or a leg that does not exist, is left alone. A foot moved out of its room
    /// steps at the next update.
    pub fn stand_at(&mut self, leg: usize, at: Vec3) {
        if let Some(foot) = self.feet.get_mut(leg) {
            if foot.swing.is_none() {
                foot.at = at;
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
                let knee = two_bone(hip, foot.at, leg.upper, leg.lower, bend(hip, centre));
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

/// The way a knee bends: up, and out from the body's centre.
fn bend(hip: Vec3, centre: Vec3) -> Vec3 {
    let mut out = hip - centre;
    out.z = 0.0;
    out.normalize_or_zero() + Vec3::Z * 1.5
}

/// Where a foot in the air lands, in the body's frame as it will be when it lands `remaining`
/// seconds from now: its rest point carried `ahead` seconds on by the body's motion (so it lands
/// ahead, and the body walks over it), kept inside its room.
fn landing(leg: &LegSpec, room: &Room, motion: &Motion, remaining: f32, ahead: f32) -> Vec2 {
    // The rest point `ahead` seconds after landing, seen from the body as it lands.
    let velocity = Vec2::from_angle(-motion.turn * remaining).rotate(motion.velocity);
    let at = Vec2::from_angle(motion.turn * ahead).rotate(leg.rest) + velocity * ahead;
    room.clamp(at, LAND_SHARE)
}

/// An angle brought into -pi..pi.
fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(t) - std::f32::consts::PI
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
