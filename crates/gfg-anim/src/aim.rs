//! Aim: a chain of bones (the neck, then the head) turned after the clip so that a point fixed
//! in the chain's last bone (the eyes' midpoint) looks along its forward axis at a target in the
//! skeleton's space (Docs/Technical/ANIMATION.md, the layers' *Aim*). It is presentation: a
//! layer laid on a sampled pose, never read by a rule.
//!
//! An `Aim` names its bones, root-most first, each with a share of the turn and its limits, and
//! gives the eyes' point and the forward and up axes in the last bone's own frame; `Aim::bind`
//! resolves it against one skeleton and checks it once (as `Face::bind` does, `face.rs`), so
//! `BoundAim::apply` walks indices with nothing left to fail but the pose's length.
//!
//! How a turn is shared. Every turn is measured in one frame: the eyes' at the clip (forward,
//! up, and the side between), held fixed, in which the chain's turns so far are a yaw about up
//! after a pitch about the side. At each bone in order the target's direction is measured from
//! where the bones before it left the eyes, and the bone takes its share of what is left,
//! `share / (1 - shares before it)`, so the first bone turns exactly its share of the whole and a
//! chain whose shares sum to 1 ends looking at the target (a bone that takes all that is left
//! re-measures `REFINE` times, since turning it carries the eyes round its pivot). Each is held
//! within its own yaw and pitch limits, so what a held bone cannot take is left to the bones
//! after it and, past the last, to the eyes (`AimReading::left_yaw`, `left_pitch`). A bone's turn
//! is a yaw about the fixed up after a pitch about the side as the yaw so far left it, carried
//! into the bone's own frame through its placement, so the turns add up to one yaw after one
//! pitch and no bone ever rolls. A target behind is measured by `atan2`, a yaw of at most half a
//! turn on the target's own side that the limits hold, and its pitch against the level distance,
//! so the head never tips over to reach it; a target at the eyes (closer than `AT_EYES`) turns
//! nothing.
//!
//! A weight lays the layer on from 0 (the clip, bit for bit: nothing is touched) to 1 (the whole
//! turn): each bone's yaw and pitch are found at the whole, then scaled by the weight and the
//! chain built again from the clip in order, as the solve built it, so the eased turns are one
//! yaw after one pitch too (never a roll) and the head eases along the same path in and out. The target and the weight are checked
//! where they are set (`Look::new`), never clamped. The math is `f32` in one order, with no
//! `mul_add`, and a call allocates nothing: the chain's placements are walked up the parents
//! each time, and the chain is at most `MAX_AIM_BONES` long, held on the stack.

use glam::{Mat4, Quat, Vec3};

use crate::error::AnimError;
use crate::pose::Pose;
use crate::skeleton::Skeleton;

/// The most bones a chain may turn.
pub const MAX_AIM_BONES: usize = 8;

/// A target nearer the eyes than this, in the skeleton's units, turns nothing: there is no
/// direction to look in.
pub const AT_EYES: f32 = 1e-4;

/// One bone of a chain, by name: its share of the turn (0..=1) and how far it may yaw and pitch
/// either way, in radians.
#[derive(Clone, PartialEq, Debug)]
pub struct AimBone {
    pub bone: String,
    pub share: f32,
    pub yaw_limit: f32,
    pub pitch_limit: f32,
}

/// A chain by names, and the eyes in its last bone's own frame: their point, the axis they look
/// along and the axis that is up for them.
#[derive(Clone, PartialEq, Debug)]
pub struct Aim {
    /// What it was read from, named in every refusal.
    pub file: String,
    pub bones: Vec<AimBone>,
    pub eyes: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Link {
    bone: usize,
    share: f32,
    yaw_limit: f32,
    pitch_limit: f32,
}

/// An aim bound to one skeleton by `Aim::bind`.
#[derive(Clone, PartialEq, Debug)]
pub struct BoundAim {
    skeleton: String,
    links: Vec<Link>,
    eyes: Vec3,
    forward: Vec3,
    up: Vec3,
}

/// Where to look and how much: a point in the skeleton's space and a weight in 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    target: Vec3,
    weight: f32,
}

impl Look {
    /// A look at `target` at `weight`. Refuses a target that is not finite and a weight that is
    /// not a number in 0..=1.
    pub fn new(target: Vec3, weight: f32) -> Result<Look, AnimError> {
        if !target.is_finite() {
            return Err(AnimError(format!(
                "a look's target must be a finite point, not {target}"
            )));
        }
        if !(0.0..=1.0).contains(&weight) {
            return Err(AnimError(format!(
                "a look's weight must be a number from 0 to 1, not {weight}"
            )));
        }
        Ok(Look { target, weight })
    }

    pub fn target(&self) -> Vec3 {
        self.target
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }
}

/// What one `apply` did: the whole turn the target asked of the eyes at the clip (yaw, pitch),
/// what the chain took at the whole weight, and what its limits left for the eyes, in radians
/// (yaw positive to the eyes' left, pitch positive up).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AimReading {
    pub yaw: f32,
    pub pitch: f32,
    pub turned_yaw: f32,
    pub turned_pitch: f32,
    pub left_yaw: f32,
    pub left_pitch: f32,
}

impl Aim {
    /// The aim resolved against `skeleton`. Refuses, naming the file and the bone: no bones, or
    /// more than `MAX_AIM_BONES`; a bone the skeleton lacks or a near bone (the chain turns at
    /// both tiers, so a far figure's head turns as a near one's does); a bone that is not under
    /// the one before it; a share outside 0..=1 or shares summing past 1; a limit that is not a
    /// number from 0 to half a turn; eyes, forward or up not finite, forward or up of no length,
    /// or the two along one line.
    pub fn bind(&self, skeleton: &Skeleton) -> Result<BoundAim, AnimError> {
        let file = &self.file;
        let refuse = |why: String| AnimError(format!("aim \"{file}\": {why}"));
        if self.bones.is_empty() || self.bones.len() > MAX_AIM_BONES {
            return Err(refuse(format!(
                "turns {} bones; a chain turns 1 to {MAX_AIM_BONES}",
                self.bones.len()
            )));
        }
        let mut links = Vec::with_capacity(self.bones.len());
        let mut shares = 0.0f32;
        for aim_bone in &self.bones {
            let name = &aim_bone.bone;
            let bone = (skeleton.joint_index(name)).ok_or_else(|| {
                refuse(format!(
                    "bone \"{name}\" is not in skeleton \"{}\"",
                    skeleton.name()
                ))
            })?;
            if bone >= skeleton.far_len() {
                return Err(refuse(format!(
                    "bone \"{name}\" is a near bone; a chain turns far bones, so it turns at both \
                     tiers"
                )));
            }
            if let Some(previous) = links.last().map(|link: &Link| link.bone) {
                if !is_under(skeleton, bone, previous) {
                    return Err(refuse(format!(
                        "bone \"{name}\" is not under \"{}\", the bone before it",
                        skeleton.joints()[previous].name
                    )));
                }
            }
            if !(0.0..=1.0).contains(&aim_bone.share) {
                return Err(refuse(format!(
                    "bone \"{name}\"'s share is {}; a share is from 0 to 1",
                    aim_bone.share
                )));
            }
            for (what, limit) in [("yaw", aim_bone.yaw_limit), ("pitch", aim_bone.pitch_limit)] {
                if !(0.0..=std::f32::consts::PI).contains(&limit) {
                    return Err(refuse(format!(
                        "bone \"{name}\"'s {what} limit is {limit} rad; a limit is from 0 to \
                         half a turn"
                    )));
                }
            }
            shares += aim_bone.share;
            links.push(Link {
                bone,
                share: aim_bone.share,
                yaw_limit: aim_bone.yaw_limit,
                pitch_limit: aim_bone.pitch_limit,
            });
        }
        if shares > 1.0 + 1e-4 {
            return Err(refuse(format!(
                "the shares sum to {shares}; they share one turn, so they sum to 1 at most"
            )));
        }
        if !(self.eyes.is_finite() && self.forward.is_finite() && self.up.is_finite()) {
            return Err(refuse(
                "the eyes, forward and up must be finite".to_string(),
            ));
        }
        let forward = self.forward.normalize_or_zero();
        let up = self.up.normalize_or_zero();
        if forward == Vec3::ZERO || up == Vec3::ZERO || forward.cross(up).length() < 1e-3 {
            return Err(refuse(
                "forward and up must have length and point different ways".to_string(),
            ));
        }
        // Up made square to forward, so the eyes' frame is a true frame.
        let up = (up - forward * up.dot(forward)).normalize();
        Ok(BoundAim {
            skeleton: skeleton.name().to_string(),
            links,
            eyes: self.eyes,
            forward,
            up,
        })
    }
}

/// Whether `bone` hangs under `ancestor`, somewhere up its parents.
pub(crate) fn is_under(skeleton: &Skeleton, bone: usize, ancestor: usize) -> bool {
    let joints = skeleton.joints();
    let mut at = joints.get(bone).and_then(|joint| joint.parent);
    while let Some(parent) = at {
        let parent = usize::from(parent);
        if parent == ancestor {
            return true;
        }
        at = joints.get(parent).and_then(|joint| joint.parent);
    }
    false
}

/// A bone's placement in the skeleton's space under `pose` (every bone or the far tier), walked
/// up its parents, allocating nothing: for a reader of one or two bones of a pose (the gaze's
/// eyes) that need not place them all (`model_matrices`).
pub fn bone_placement(skeleton: &Skeleton, pose: &Pose, bone: usize) -> Mat4 {
    let joints = skeleton.joints();
    let local = |at: usize| pose.locals.get(at).map_or(Mat4::IDENTITY, |l| l.to_mat4());
    let mut matrix = local(bone);
    let mut at = joints.get(bone).and_then(|joint| joint.parent);
    while let Some(parent) = at {
        let parent = usize::from(parent);
        matrix = local(parent) * matrix;
        at = joints.get(parent).and_then(|joint| joint.parent);
    }
    matrix
}

/// The eyes' frame in the skeleton's space: their point, forward, up and side (up × forward,
/// to the left), each axis of unit length.
struct Eyes {
    point: Vec3,
    forward: Vec3,
    up: Vec3,
    side: Vec3,
}

impl BoundAim {
    /// The bone indices of the chain, root-most first.
    pub fn bones(&self) -> impl Iterator<Item = usize> + '_ {
        self.links.iter().map(|link| link.bone)
    }

    /// The axes the eyes look along and hold up, unit length, in the last bone's own frame.
    pub fn axes(&self) -> (Vec3, Vec3) {
        (self.forward, self.up)
    }

    /// The eyes' point in the last bone's own frame.
    pub fn eyes(&self) -> Vec3 {
        self.eyes
    }

    fn eyes_in(&self, skeleton: &Skeleton, pose: &Pose) -> Eyes {
        let last = self.links.last().map_or(0, |link| link.bone);
        let matrix = bone_placement(skeleton, pose, last);
        let forward = matrix.transform_vector3(self.forward).normalize_or_zero();
        let up = matrix.transform_vector3(self.up).normalize_or_zero();
        Eyes {
            point: matrix.transform_point3(self.eyes),
            forward,
            up,
            side: up.cross(forward),
        }
    }

    /// The yaw and pitch that would turn the eyes of `pose` to look at `target`, in radians, or
    /// None for a target at the eyes.
    pub fn measure(&self, skeleton: &Skeleton, pose: &Pose, target: Vec3) -> Option<(f32, f32)> {
        let eyes = self.eyes_in(skeleton, pose);
        yaw_pitch(&eyes, eyes.point, target)
    }

    /// The chain of `pose` (every bone of `skeleton`, or its far tier) turned toward `look`'s
    /// target at its weight (the file header). At weight 0 the pose is left bit for bit as it
    /// was. Refuses a pose that does not fit the skeleton the aim was bound to.
    pub fn apply(
        &self,
        skeleton: &Skeleton,
        pose: &mut Pose,
        look: Look,
    ) -> Result<AimReading, AnimError> {
        let bones = pose.locals.len();
        if skeleton.name() != self.skeleton
            || (bones != skeleton.len() && bones != skeleton.far_len())
        {
            return Err(AnimError(format!(
                "an aim bound to skeleton \"{}\" cannot turn a pose of {bones} bones of \"{}\"",
                self.skeleton,
                skeleton.name()
            )));
        }
        let mut reading = AimReading::default();
        // Every yaw and pitch is measured in the eyes' frame at the clip, which stays fixed:
        // the turns so far are a yaw about its up after a pitch about its side, and a bone's
        // turn adds to both without rolling (the file header).
        let frame = self.eyes_in(skeleton, pose);
        let Some((yaw, pitch)) = yaw_pitch(&frame, frame.point, look.target) else {
            return Ok(reading);
        };
        reading.yaw = yaw;
        reading.pitch = pitch;
        reading.left_yaw = yaw;
        reading.left_pitch = pitch;
        if look.weight == 0.0 {
            return Ok(reading);
        }
        let mut clip = [Quat::IDENTITY; MAX_AIM_BONES];
        let mut solved = [(0.0f32, 0.0f32); MAX_AIM_BONES];
        let mut shares_before = 0.0f32;
        let (mut turned_yaw, mut turned_pitch) = (0.0f32, 0.0f32);
        for (index, link) in self.links.iter().enumerate() {
            let Some(local) = pose.locals.get(link.bone) else {
                break;
            };
            clip[index] = local.rotation;
            let (_, placed_rotation, _) =
                bone_placement(skeleton, pose, link.bone).to_scale_rotation_translation();
            let part = if shares_before < 1.0 {
                (link.share / (1.0 - shares_before)).min(1.0)
            } else {
                0.0
            };
            shares_before += link.share;
            // A bone that takes all that is left is refined, since turning it moves the eyes off
            // its pivot; a bone taking a share turns its share of what it measures.
            let passes = if part >= 1.0 - 1e-4 { REFINE } else { 1 };
            let (mut bone_yaw, mut bone_pitch) = (0.0f32, 0.0f32);
            let lay = |pose: &mut Pose, yaw_so_far: f32, (bone_yaw, bone_pitch): (f32, f32)| {
                let side = Quat::from_axis_angle(frame.up, yaw_so_far) * -frame.side;
                let turn = Quat::from_axis_angle(frame.up, bone_yaw)
                    * Quat::from_axis_angle(side.normalize(), bone_pitch);
                let local_turn = (placed_rotation.inverse() * turn * placed_rotation).normalize();
                if let Some(local) = pose.locals.get_mut(link.bone) {
                    local.rotation = (clip[index] * local_turn).normalize();
                }
            };
            for _ in 0..passes {
                let eyes = self.eyes_in(skeleton, pose);
                let Some((want_yaw, want_pitch)) = yaw_pitch(&frame, eyes.point, look.target)
                else {
                    break;
                };
                let left_yaw = want_yaw - turned_yaw - bone_yaw;
                let left_pitch = want_pitch - turned_pitch - bone_pitch;
                bone_yaw = (bone_yaw + left_yaw * part).clamp(-link.yaw_limit, link.yaw_limit);
                bone_pitch =
                    (bone_pitch + left_pitch * part).clamp(-link.pitch_limit, link.pitch_limit);
                lay(pose, turned_yaw, (bone_yaw, bone_pitch));
            }
            solved[index] = (bone_yaw, bone_pitch);
            turned_yaw += bone_yaw;
            turned_pitch += bone_pitch;
        }
        reading.turned_yaw = turned_yaw;
        reading.turned_pitch = turned_pitch;
        let eyes = self.eyes_in(skeleton, pose);
        if let Some((want_yaw, want_pitch)) = yaw_pitch(&frame, eyes.point, look.target) {
            reading.left_yaw = want_yaw - turned_yaw;
            reading.left_pitch = want_pitch - turned_pitch;
        }
        if look.weight < 1.0 {
            // Each bone's solved yaw and pitch at the weight, the chain rebuilt from the clip in
            // order as the solve built it, each placement read again under the bones before it,
            // so the eased turns still add up to one yaw after one pitch and nothing rolls.
            for (index, link) in self.links.iter().enumerate() {
                if let Some(local) = pose.locals.get_mut(link.bone) {
                    local.rotation = clip[index];
                }
            }
            let mut yaw_so_far = 0.0f32;
            for (index, link) in self.links.iter().enumerate() {
                let (_, placed_rotation, _) =
                    bone_placement(skeleton, pose, link.bone).to_scale_rotation_translation();
                let (bone_yaw, bone_pitch) = solved[index];
                let (bone_yaw, bone_pitch) = (bone_yaw * look.weight, bone_pitch * look.weight);
                let side = Quat::from_axis_angle(frame.up, yaw_so_far) * -frame.side;
                let turn = Quat::from_axis_angle(frame.up, bone_yaw)
                    * Quat::from_axis_angle(side.normalize(), bone_pitch);
                let local_turn = (placed_rotation.inverse() * turn * placed_rotation).normalize();
                if let Some(local) = pose.locals.get_mut(link.bone) {
                    local.rotation = (clip[index] * local_turn).normalize();
                }
                yaw_so_far += bone_yaw;
            }
            let unturned = 1.0 - look.weight;
            reading.left_yaw += turned_yaw * unturned;
            reading.left_pitch += turned_pitch * unturned;
        }
        Ok(reading)
    }
}

/// How many times a bone that takes all that is left re-measures: each pass shrinks the miss by
/// about the eyes' distance from its pivot over the target's distance.
const REFINE: usize = 4;

/// The direction from `from` to `target` as a yaw about `frame`'s up (positive to its left) and
/// a pitch out of its level (positive up), or None for a target at `from`.
fn yaw_pitch(frame: &Eyes, from: Vec3, target: Vec3) -> Option<(f32, f32)> {
    let to = target - from;
    if to.length() < AT_EYES {
        return None;
    }
    let ahead = to.dot(frame.forward);
    let aside = to.dot(frame.side);
    let above = to.dot(frame.up);
    let level = (ahead * ahead + aside * aside).sqrt();
    Some((aside.atan2(ahead), above.atan2(level)))
}
