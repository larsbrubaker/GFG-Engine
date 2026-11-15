//! How far any pose of a skeleton's clips can carry a skinned vertex from the skeleton's root
//! joint, found once from the skeleton and its bound clips (`joint_reach`), with no pose sampled.
//! The renderer fits its shadow map to it, so a striding or reaching figure never leaves the fit.
//!
//! The argument, down the bones (parents first, `skeleton.rs`). A bone's placement in the
//! skeleton's space is its parent's times its own: its joint stands at its parent's joint plus
//! its own translation, turned and scaled by the parent's placement. A turn changes no length,
//! and every scale is uniform and never negative (`Skeleton::new`, `Clip::bind`), so the joint
//! stands no further from the root joint's rest position than the parent's joint does plus the
//! parent's scale times the bone's translation, and the bone's scale is its parent's times its
//! own. A clip's channel is held or blended linearly between its keys, and a blend of two poses
//! blends their placements the same way (`Pose::blend` holds its `t` to 0..=1), so no
//! translation is longer and no scale larger than the longest and the largest of the bone's rest
//! and keys: those bound every pose of the clips. A straight blend of two translations no longer
//! than a length is no longer than it, and of two scales no larger than a bound no larger, so a
//! blend of two such blends keeps within the bounds too, and so on: a figure's idle blended with
//! two of its gaits blended together is bounded as a single clip's pose is. A root bone's joint
//! is measured from the first root's rest position, keys included, so a clip that lifts the
//! figure a metre lifts the bound by that metre.
//!
//! A vertex a bone carries lies, in the bone's own space, where its inverse bind puts it, and the
//! bone's placement takes it there to its joint plus its scale times that distance, at most: so
//! `Reach::of_point` is the bone's joint reach plus its scale bound times that distance, then
//! carried through the root frame by the most it stretches a length. A skinned vertex blends its
//! bones' results with weights that are not negative and sum to one, which lands it within the
//! furthest of them, so its bound is the largest over the bones that hold it.
//!
//! What this does not bound: a pose made outside the clips' keys (turned by inverse kinematics,
//! set by a tool, or a clip added after the bound was found), whose translations or scales pass
//! the keys'. A turn alone never does.

use glam::{Mat3, Mat4, Vec3};

use crate::clip::BoundClip;
use crate::skeleton::Skeleton;

/// How far one bone's joint can stand from the root joint's rest position, in the skeleton's
/// space, and the largest its scale in that space can be, over every pose of the clips.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct JointReach {
    pub offset: f32,
    pub scale: f32,
}

/// A skeleton's joint reaches over its clips, and where they are measured from.
#[derive(Clone, PartialEq, Debug)]
pub struct Reach {
    /// The first root bone's rest position, in the skeleton's space.
    centre: Vec3,
    joints: Vec<JointReach>,
    /// The root frame, and the most its linear part stretches a length.
    root: Mat4,
    stretch: f32,
}

/// Each bone's reach over its rest and every key of `clips`, which must be bound to `skeleton`
/// (a track whose bone is not in it is passed over).
pub fn joint_reach<'a>(
    skeleton: &Skeleton,
    clips: impl IntoIterator<Item = &'a BoundClip>,
) -> Reach {
    let centre = (skeleton.joints().first()).map_or(Vec3::ZERO, |j| j.rest.translation);
    // The bones' extents and the walk down them are the ones `Clip::bind` checks a clip with
    // (`Skeleton::extents`, `chain_reach`), measured here from the first root bone at rest.
    let keys = clips.into_iter().flat_map(BoundClip::keys);
    let extents = skeleton.extents(keys, centre);
    let reach: Vec<JointReach> = (skeleton.chain_reach(&extents).into_iter())
        .map(|(scale, offset)| JointReach {
            offset: offset as f32,
            scale: scale as f32,
        })
        .collect();
    let root = skeleton.root();
    Reach {
        centre,
        joints: reach,
        root,
        stretch: stretch(Mat3::from_mat4(root)),
    }
}

/// The most `linear` stretches a length: exactly its columns' length for a turn scaled the same
/// every way (a root frame's usual form), else its Frobenius norm, which is never less.
fn stretch(linear: Mat3) -> f32 {
    let [x, y, z] = [linear.x_axis, linear.y_axis, linear.z_axis];
    let length = x.length();
    let tolerance = 1e-5 * length.max(1.0);
    let even = (y.length() - length).abs() < tolerance && (z.length() - length).abs() < tolerance;
    let square =
        x.dot(y).abs() < tolerance && y.dot(z).abs() < tolerance && z.dot(x).abs() < tolerance;
    if even && square {
        length
    } else {
        (x.length_squared() + y.length_squared() + z.length_squared()).sqrt()
    }
}

impl Reach {
    /// Each bone's reach, in the skeleton's order.
    pub fn joints(&self) -> &[JointReach] {
        &self.joints
    }

    /// Where the reach is measured from, in the model's space: the first root bone's rest
    /// position carried by the root frame.
    pub fn centre(&self) -> Vec3 {
        self.root.transform_point3(self.centre)
    }

    /// How far from `centre` any pose of the clips can carry `point` (in the model's space, at
    /// rest) when bone `bone` holds it, or None for a bone the skeleton lacks.
    pub fn of_point(&self, skeleton: &Skeleton, bone: usize, point: Vec3) -> Option<f32> {
        let joint = self.joints.get(bone)?;
        let local = skeleton.inverse_bind().get(bone)?.transform_point3(point);
        Some(self.stretch * (joint.offset + joint.scale * local.length()))
    }
}
