//! Limb: a two-bone reach laid on a finished pose (Docs/Technical/SKELETONS.md, "Hands
//! grasping"): the upper arm and the forearm turned, and the hand set, so that the hand's held
//! bone lands on a point in the skeleton's space. It is presentation, as the aim is (`aim.rs`): a
//! layer laid on a sampled pose, never read by a rule.
//!
//! A `Limb` names its four bones (upper, lower, hand, held, each under the one before it, any
//! depth down), how far toward full stretch the arm reaches before it is softened (`soft`) and
//! the least and the most its elbow bends (`elbow_deg`, 0 straight); `Limb::bind` resolves it
//! against one skeleton and checks it once, so `BoundLimb::apply` walks indices with nothing left
//! to fail but the pose's length. Every bone is a far bone, so a reach holds at both tiers, and a
//! far pose and a whole pose give the same arm bit for bit.
//!
//! How a reach is solved. The held bone, not the wrist, lands on the point. With a rotation
//! given, the held bone's frame is the grasp's, so the hand's frame is that times the inverse of
//! the held bone's offset from the hand, and the arm solves for the wrist. With none, the hand
//! keeps the clip's wrist (its local turn against the forearm, bit for bit), so the held bone is
//! a fixed point of the forearm and the arm's second segment is the line from the elbow to it:
//! the wrist never breaks to make a reach. The shoulder-to-wrist distance asked is softened past `soft` of the arm's longest
//! reach (the reach at the least bend), easing toward it and never reaching it, so the elbow
//! never snaps straight as a target crosses the arm's length; it is held from below by the
//! reach at the most bend (with no rotation given, "wrist" is the held bone and the bend limits
//! hold the line from the elbow to it, which runs off the forearm by the clip's set of the hand
//! at the wrist, a few degrees). The elbow's bend comes from that distance by the law of cosines,
//! held within `elbow_deg`, and the elbow goes the way it goes in the clip: toward the side of
//! the shoulder-to-wrist line the clip's elbow is on, so a target in the clip's own arm plane
//! keeps the elbow in it. A clip's arm held straight has no such side, so the grasp's pole (a
//! point the elbow goes toward) chooses it, else the clip's upper arm. The upper arm then turns
//! so that its line and the arm's plane move together (no roll is added at the shoulder), the
//! forearm hinges about the new plane's normal onto the wrist's point, and the hand takes the
//! frame asked of it in the skeleton's space, or keeps the clip's wrist.
//!
//! A known limit, for when a clip plays under a reach: the clip's arm counts as straight below
//! a bend of about 1e-4 rad, and there the elbow's side and the upper arm's turn switch (to the
//! pole's side, and to the shortest turn of its line), so a clip whose elbow animates through
//! dead straight can pop the elbow's side at that moment. A pole given on the clip's own side
//! (or none, letting the upper arm's line choose) keeps the two sides together.
//!
//! A weight lays the layer on from 0 (the clip, bit for bit: nothing is touched) to 1 (the whole
//! reach): each of the three bones' local turns is moved from the clip's toward the solved one
//! by the weight. The grasp is checked where it is made (`Grasp::new`), never clamped. The math
//! is `f32` in one order, with no `mul_add`, and a call allocates nothing: the bones' placements
//! are walked up the parents (`bone_placement`).

use glam::{Mat3, Mat4, Quat, Vec3};

use crate::aim::{bone_placement, is_under};
use crate::error::AnimError;
use crate::pose::Pose;
use crate::skeleton::Skeleton;

/// The shortest a bone of the arm may be, in the skeleton's units: a bone of no length has no
/// line to turn.
pub const SHORTEST_BONE: f32 = 1e-5;

/// How near the held bone lands to the point, as a share of the arm's length, for the reach to
/// read as reached.
pub const REACHED: f32 = 1e-4;

/// An arm by its bones' names, with how it reaches (the file header).
#[derive(Clone, PartialEq, Debug)]
pub struct Limb {
    /// What it was read from, named in every refusal.
    pub file: String,
    pub upper: String,
    pub lower: String,
    pub hand: String,
    /// The bone that lands on the point: under the hand, where a haft crosses the palm.
    pub held: String,
    /// The share of the arm's longest reach past which the reach is softened, more than 0 and
    /// at most 1 (1: never softened).
    pub soft: f32,
    /// The least and the most the elbow bends, in degrees from straight, the least first.
    pub elbow_deg: [f32; 2],
}

/// A limb bound to one skeleton by `Limb::bind`.
#[derive(Clone, PartialEq, Debug)]
pub struct BoundLimb {
    skeleton: String,
    upper: usize,
    lower: usize,
    hand: usize,
    held: usize,
    soft: f32,
    /// The least and the most bend, in radians.
    bend: [f32; 2],
}

/// Where the held bone goes and how much: a point in the skeleton's space, the held bone's
/// rotation there (None keeps the clip's), a point the elbow goes toward when the clip's arm is
/// straight, and a weight in 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grasp {
    at: Vec3,
    rotation: Option<Quat>,
    pole: Option<Vec3>,
    weight: f32,
}

impl Grasp {
    /// A grasp of `at` at `weight`. Refuses a point or a pole that is not finite, a rotation
    /// that is not finite or not of unit length, and a weight that is not a number in 0..=1.
    pub fn new(
        at: Vec3,
        rotation: Option<Quat>,
        pole: Option<Vec3>,
        weight: f32,
    ) -> Result<Grasp, AnimError> {
        if !at.is_finite() {
            return Err(AnimError(format!(
                "a grasp's point must be finite, not {at}"
            )));
        }
        if let Some(rotation) = rotation {
            if !rotation.is_finite() || (rotation.length() - 1.0).abs() > 1e-3 {
                return Err(AnimError(format!(
                    "a grasp's rotation must be a finite turn of unit length, not {rotation}"
                )));
            }
        }
        if let Some(pole) = pole.filter(|pole| !pole.is_finite()) {
            return Err(AnimError(format!(
                "a grasp's pole must be a finite point, not {pole}"
            )));
        }
        if !(0.0..=1.0).contains(&weight) {
            return Err(AnimError(format!(
                "a grasp's weight must be a number from 0 to 1, not {weight}"
            )));
        }
        Ok(Grasp {
            at,
            rotation: rotation.map(Quat::normalize),
            pole,
            weight,
        })
    }

    pub fn at(&self) -> Vec3 {
        self.at
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }
}

/// What one `apply` did, at the whole weight: whether the held bone lands on the point (within
/// `REACHED` of the arm's length), how far short of it it stops and how far the elbow bends (the
/// upper arm against the forearm to the wrist), in degrees from straight, and the arm's length
/// as posed (the upper arm, then the elbow to the wrist, or to the held bone when no rotation is
/// given), both lengths in the skeleton's units.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct LimbReading {
    pub reached: bool,
    pub short_by: f32,
    pub elbow_deg: f32,
    pub length: f32,
}

impl Limb {
    /// The limb resolved against `skeleton`. Refuses, naming the file and the bone: a bone the
    /// skeleton lacks or a near bone (a reach holds at both tiers); a lower bone not under the
    /// upper, a hand not under the lower or a held bone not under the hand; an upper arm or a
    /// forearm of no length at rest; a `soft` that is not more than 0 and at most 1; and an
    /// `elbow_deg` that is not two numbers from 0 to 180, the least first and smaller.
    pub fn bind(&self, skeleton: &Skeleton) -> Result<BoundLimb, AnimError> {
        let file = &self.file;
        let refuse = |why: String| AnimError(format!("limb \"{file}\": {why}"));
        let find = |name: &str, what: &str| -> Result<usize, AnimError> {
            let bone = skeleton.joint_index(name).ok_or_else(|| {
                refuse(format!(
                    "the {what} bone \"{name}\" is not in skeleton \"{}\"",
                    skeleton.name()
                ))
            })?;
            if bone >= skeleton.far_len() {
                return Err(refuse(format!(
                    "the {what} bone \"{name}\" is a near bone; a reach turns far bones, so it \
                     holds at both tiers"
                )));
            }
            Ok(bone)
        };
        let upper = find(&self.upper, "upper")?;
        let lower = find(&self.lower, "lower")?;
        let hand = find(&self.hand, "hand")?;
        let held = find(&self.held, "held")?;
        let links = [
            (lower, upper, &self.lower, &self.upper),
            (hand, lower, &self.hand, &self.lower),
            (held, hand, &self.held, &self.hand),
        ];
        for (child, parent, child_name, parent_name) in links {
            if !is_under(skeleton, child, parent) {
                return Err(refuse(format!(
                    "the bone \"{child_name}\" is not under \"{parent_name}\"; an arm is a chain"
                )));
            }
        }
        let rest = skeleton.rest_pose();
        let joint = |bone: usize| bone_placement(skeleton, &rest, bone).w_axis.truncate();
        for (from, to, from_name, to_name) in [
            (upper, lower, &self.upper, &self.lower),
            (lower, hand, &self.lower, &self.hand),
        ] {
            if (joint(to) - joint(from)).length() < SHORTEST_BONE {
                return Err(refuse(format!(
                    "\"{from_name}\" to \"{to_name}\" is a bone of no length at rest, so it has \
                     no line to turn"
                )));
            }
        }
        if !(self.soft > 0.0 && self.soft <= 1.0) {
            return Err(refuse(format!(
                "soft is {}; it is a share of the arm's reach, more than 0 and at most 1",
                self.soft
            )));
        }
        let [least, most] = self.elbow_deg;
        if !(0.0 <= least && least < most && most <= 180.0) {
            return Err(refuse(format!(
                "elbow_deg is [{least}, {most}]; the elbow bends from a least to a most within 0 \
                 to 180 degrees, the least first"
            )));
        }
        Ok(BoundLimb {
            skeleton: skeleton.name().to_string(),
            upper,
            lower,
            hand,
            held,
            soft: self.soft,
            bend: [least.to_radians(), most.to_radians()],
        })
    }
}

/// The placement of `bone` relative to `ancestor`, one of its parents, under `pose`: the locals
/// between them multiplied down, allocating nothing.
fn offset_under(skeleton: &Skeleton, pose: &Pose, bone: usize, ancestor: usize) -> Mat4 {
    let joints = skeleton.joints();
    let local = |at: usize| pose.locals.get(at).map_or(Mat4::IDENTITY, |l| l.to_mat4());
    let mut matrix = local(bone);
    let mut at = joints.get(bone).and_then(|joint| joint.parent);
    while let Some(parent) = at {
        let parent = usize::from(parent);
        if parent == ancestor {
            break;
        }
        matrix = local(parent) * matrix;
        at = joints.get(parent).and_then(|joint| joint.parent);
    }
    matrix
}

/// `v` with its part along the unit `along` taken out, made unit length; None when what is left
/// is shorter than `least`.
fn square_to(v: Vec3, along: Vec3, least: f32) -> Option<Vec3> {
    let left = v - along * v.dot(along);
    (left.length() > least).then(|| left.normalize())
}

impl BoundLimb {
    /// The bone indices of the arm: upper, lower, hand and held.
    pub fn bones(&self) -> [usize; 4] {
        [self.upper, self.lower, self.hand, self.held]
    }

    /// The arm of `pose` (every bone of `skeleton`, or its far tier) reaching for `grasp` at its
    /// weight (the file header). At weight 0 the pose is left bit for bit as it was. Refuses a
    /// pose that does not fit the skeleton the limb was bound to.
    pub fn apply(
        &self,
        skeleton: &Skeleton,
        pose: &mut Pose,
        grasp: &Grasp,
    ) -> Result<LimbReading, AnimError> {
        let bones = pose.locals.len();
        if skeleton.name() != self.skeleton
            || (bones != skeleton.len() && bones != skeleton.far_len())
        {
            return Err(AnimError(format!(
                "a limb bound to skeleton \"{}\" cannot reach with a pose of {bones} bones of \"{}\"",
                self.skeleton,
                skeleton.name()
            )));
        }
        let local_rotation = |pose: &Pose, bone: usize| {
            pose.locals
                .get(bone)
                .map_or(Quat::IDENTITY, |local| local.rotation)
        };
        let upper_m = bone_placement(skeleton, pose, self.upper);
        let lower_m = bone_placement(skeleton, pose, self.lower);
        let hand_m = bone_placement(skeleton, pose, self.hand);
        let (_, upper_r, s) = upper_m.to_scale_rotation_translation();
        let (_, lower_r, e) = lower_m.to_scale_rotation_translation();
        let (hand_scale, hand_r, h) = hand_m.to_scale_rotation_translation();
        let held = offset_under(skeleton, pose, self.held, self.hand);
        let (_, held_turn, held_offset) = held.to_scale_rotation_translation();
        // What lands, and where (the file header). With a turn given, the hand's frame is the
        // held bone's times the inverse of its offset from the hand, so the wrist goes to the
        // point less that offset. With none, the hand keeps the clip's wrist and rides the
        // forearm, so the held bone is a fixed point of the forearm and lands itself.
        let hand_want = grasp
            .rotation
            .map(|rotation| (rotation * held_turn.inverse()).normalize());
        let (tip, goal) = match hand_want {
            Some(want) => (h, grasp.at - want * (hand_scale * held_offset)),
            None => (hand_m.transform_point3(held_offset), grasp.at),
        };
        let (a, b) = ((e - s).length(), (tip - e).length());
        let mut reading = LimbReading {
            length: a + b,
            ..LimbReading::default()
        };
        let clip_normal = (e - s).cross(tip - e);
        if a < SHORTEST_BONE || b < SHORTEST_BONE {
            // A bone shrunk to nothing (a death clip's vanishing) has no line to turn.
            reading.short_by = (goal - tip).length();
            return Ok(reading);
        }
        let reach_at = |bend: f32| {
            let squared = a * a + b * b + 2.0 * a * b * bend.cos();
            squared.max(0.0).sqrt()
        };
        let (longest, shortest) = (reach_at(self.bend[0]), reach_at(self.bend[1]));
        let to = goal - s;
        let d = to.length();
        let dir = match d > SHORTEST_BONE {
            true => to / d,
            false => (e - s) / a,
        };
        let soft_from = self.soft * longest;
        let asked = if d > soft_from && longest > soft_from {
            let span = longest - soft_from;
            soft_from + span * (1.0 - (-(d - soft_from) / span).exp())
        } else {
            d.min(longest)
        };
        let asked = asked.max(shortest);
        let cos_bend = ((asked * asked - a * a - b * b) / (2.0 * a * b)).clamp(-1.0, 1.0);
        let bend = cos_bend.acos().clamp(self.bend[0], self.bend[1]);
        let reach = reach_at(bend).max(SHORTEST_BONE);
        reading.short_by = (goal - (s + dir * reach)).length();
        reading.reached = reading.short_by <= REACHED * reading.length;
        // Which way the elbow goes (the file header): the clip's elbow's side of its
        // shoulder-to-wrist line, or for a straight arm the pole's, else the upper arm's.
        let straight = clip_normal.length() <= 1e-4 * a * b;
        let side = match straight {
            true => grasp.pole.map(|pole| pole - s),
            false => {
                let line = (tip - s).normalize_or_zero();
                Some(e - (s + line * (e - s).dot(line)))
            }
        };
        let least = 1e-6 * a;
        let out = (side.and_then(|side| square_to(side, dir, least)))
            .or_else(|| square_to(e - s, dir, least))
            .unwrap_or_else(|| dir.any_orthonormal_vector());
        let cos_shoulder = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
        let sin_shoulder = (1.0 - cos_shoulder * cos_shoulder).max(0.0).sqrt();
        let elbow = s + (dir * cos_shoulder + out * sin_shoulder) * a;
        let wrist_at = s + dir * reach;
        // `wrist_at` is where `tip` lands: the wrist with a turn given, else the held bone.
        let (u_old, u_new) = ((e - s) / a, (elbow - s) / a);
        let new_normal = (elbow - s).cross(wrist_at - elbow).normalize_or_zero();
        let upper_turn = if straight || new_normal == Vec3::ZERO {
            Quat::from_rotation_arc(u_old, u_new)
        } else {
            // The upper arm's line and the arm's plane carried together: no roll is added.
            let n_old = clip_normal.normalize();
            let old = Mat3::from_cols(u_old, n_old, u_old.cross(n_old));
            let new = Mat3::from_cols(u_new, new_normal, u_new.cross(new_normal));
            Quat::from_mat3(&(new * old.transpose())).normalize()
        };
        let elbow_now = s + upper_turn * (e - s);
        let tip_now = s + upper_turn * (tip - s);
        let forearm = (tip_now - elbow_now).normalize_or_zero();
        let wanted = (wrist_at - elbow_now).normalize_or_zero();
        let lower_turn = match forearm == Vec3::ZERO || wanted == Vec3::ZERO {
            true => Quat::IDENTITY,
            false => Quat::from_rotation_arc(forearm, wanted),
        };
        // The elbow's bend as drawn: the upper arm against the forearm to the wrist.
        let upper_now = upper_turn * (e - s);
        let forearm_now = lower_turn * (upper_turn * (h - e));
        reading.elbow_deg = upper_now.angle_between(forearm_now).to_degrees();
        if grasp.weight == 0.0 {
            return Ok(reading);
        }
        // Each bone's parent's rotation in the skeleton's space, from its own and its local.
        let clip = [
            local_rotation(pose, self.upper),
            local_rotation(pose, self.lower),
            local_rotation(pose, self.hand),
        ];
        let upper_parent = (upper_r * clip[0].inverse()).normalize();
        let lower_parent = (lower_r * clip[1].inverse()).normalize();
        let hand_parent = (hand_r * clip[2].inverse()).normalize();
        let both = (lower_turn * upper_turn).normalize();
        let solved = [
            (upper_parent.inverse() * upper_turn * upper_r).normalize(),
            ((upper_turn * lower_parent).inverse() * both * lower_r).normalize(),
            match hand_want {
                Some(want) => ((both * hand_parent).inverse() * want).normalize(),
                None => clip[2],
            },
        ];
        for (index, bone) in [self.upper, self.lower, self.hand].into_iter().enumerate() {
            if let Some(local) = pose.locals.get_mut(bone) {
                local.rotation = match grasp.weight < 1.0 {
                    true => clip[index].slerp(solved[index], grasp.weight).normalize(),
                    false => solved[index],
                };
            }
        }
        Ok(reading)
    }
}
