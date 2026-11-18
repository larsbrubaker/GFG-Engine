//! A pose, every bone's placement relative to its parent, and what is computed from one: two
//! poses blended (a walk easing into a run), the bones' placements in the skeleton's own space
//! (`model_matrices`) and the skin matrices a skinned mesh is drawn with (`skin_matrices`),
//! with the check that a mesh is bound at its skeleton's rest (`check_bound_at_rest`), which the
//! renderer's loader and the art bake both make, so they refuse one file in one message.
//! A pose comes from `Skeleton::rest_pose` or from sampling a clip (`clip.rs`); the
//! interpolation helpers here are the ones sampling uses between two keys, so a blend and a
//! keyframe step turn a bone the same way.
//!
//! A pose holds every bone of its skeleton or only the far tier, the prefix `0..far_len()`
//! (`skeleton.rs`). Everything here walks the bones in order and stops where the pose does, and
//! no far bone hangs under a near one, so a far pose's matrices are the first `far_len()` of the
//! whole pose's, computed in the same operations: bit for bit the same, and a figure that
//! changes tier never jumps. `Pose::fit` turns a pose of one tier into one of the other.

use glam::{Mat4, Quat, Vec3};

use crate::error::AnimError;
use crate::skeleton::{check_tier, Skeleton, Transform};

/// Every bone's placement relative to its parent, in the skeleton's bone order.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pose {
    pub locals: Vec<Transform>,
}

impl Pose {
    /// `a` moved `t` of the way towards `b` (0 is `a`, 1 is `b`), into `out`: translation and
    /// scale straight between the two, rotation by a normalised blend along the shorter arc, so
    /// a bone never swings the long way round. `t` is held to 0..=1 (a `t` that is not a number
    /// is 0): a blend never carries a bone past either pose, so no translation or scale passes
    /// the clips' keys and the reach found from them (`reach.rs`) holds for every blend. Refuses
    /// two poses of different bone counts: of two skeletons, or of one skeleton's two tiers,
    /// which `Pose::fit` brings to one length first.
    /// `out` is a pose of its own, never `a` or `b` (the borrows refuse it), so blending one
    /// layer over another takes two buffers used in turn.
    pub fn blend(a: &Pose, b: &Pose, t: f32, out: &mut Pose) -> Result<(), AnimError> {
        if a.locals.len() != b.locals.len() {
            return Err(AnimError(format!(
                "cannot blend a pose of {} bones with one of {}: they are poses of different tiers \
                 or different skeletons; Pose::fit brings a pose of one tier to the other's length",
                a.locals.len(),
                b.locals.len()
            )));
        }
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        out.locals.clear();
        out.locals
            .extend(a.locals.iter().zip(&b.locals).map(|(a, b)| Transform {
                translation: lerp_vec3(a.translation, b.translation, t),
                rotation: nlerp_quat(a.rotation, b.rotation, t),
                scale: lerp_vec3(a.scale, b.scale, t),
            }));
        Ok(())
    }

    /// This pose, of `skeleton`, made a pose of `bones` bones in place: cut to the far tier
    /// (`Skeleton::far_len`), or grown to every bone with each near bone at its rest. A blend
    /// whose earlier pose was taken at the other tier (a death's last pose, held as a figure
    /// comes near) fits it first, since two poses of different lengths never blend. Refuses a
    /// pose that does not fit `skeleton` and a `bones` that is neither tier's length. Grows the
    /// pose's buffer at most once, so fitting every frame allocates nothing after.
    pub fn fit(&mut self, skeleton: &Skeleton, bones: usize) -> Result<(), AnimError> {
        check_tier(
            skeleton.name(),
            || format!("fitting a pose to {bones} bones: the pose"),
            self.locals.len(),
            skeleton.far_len(),
            skeleton.len(),
        )?;
        check_tier(
            skeleton.name(),
            || "fitting a pose: the length asked for, a pose".to_string(),
            bones,
            skeleton.far_len(),
            skeleton.len(),
        )?;
        let have = self.locals.len();
        if bones <= have {
            self.locals.truncate(bones);
        } else {
            let near = skeleton.joints().get(have..bones).unwrap_or_default();
            self.locals.extend(near.iter().map(|joint| joint.rest));
        }
        Ok(())
    }
}

/// `a` moved `t` of the way towards `b`, as `a + (b - a) * t`.
pub(crate) fn lerp_vec3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}

/// `a` turned `t` of the way towards `b` along the shorter arc: `b` is negated when the two
/// point into opposite half-spaces (a quaternion and its negation are the same turn), the four
/// components are blended straight and the result normalised. Where the blend has no length
/// (never, for unit quaternions on the shorter arc) `a` is kept.
pub(crate) fn nlerp_quat(a: Quat, b: Quat, t: f32) -> Quat {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    let blended = Quat::from_xyzw(
        a.x + (b.x - a.x) * t,
        a.y + (b.y - a.y) * t,
        a.z + (b.z - a.z) * t,
        a.w + (b.w - a.w) * t,
    );
    let length = blended.length();
    if length > 0.0 && length.is_finite() {
        blended / length
    } else {
        a
    }
}

/// Refuses a pose that holds neither every bone of `skeleton` nor its far tier alone.
fn check_fits(skeleton: &Skeleton, pose: &Pose) -> Result<(), AnimError> {
    check_tier(
        skeleton.name(),
        || "a pose".to_string(),
        pose.locals.len(),
        skeleton.far_len(),
        skeleton.len(),
    )
}

/// Each bone's placement in the skeleton's own space (its parent's placement times its own),
/// into `out`, in the bones' order, one per bone of the pose: every bone, or the far tier alone
/// (the file header). The skeleton's root frame is not applied.
pub fn model_matrices(
    skeleton: &Skeleton,
    pose: &Pose,
    out: &mut Vec<Mat4>,
) -> Result<(), AnimError> {
    check_fits(skeleton, pose)?;
    out.clear();
    for (joint, local) in skeleton.joints().iter().zip(&pose.locals) {
        let local = local.to_mat4();
        // `Skeleton::new` put every parent before its children, so the parent is already here.
        let world = match joint.parent.and_then(|parent| out.get(usize::from(parent))) {
            Some(parent) => *parent * local,
            None => local,
        };
        out.push(world);
    }
    Ok(())
}

/// The matrix each bone moves its vertices by, into `out`, in the bones' order, one per bone of
/// the pose (every bone, or the far tier alone): the root frame, times the bone's placement in
/// the skeleton's space, times its inverse bind matrix. At the pose the mesh was bound in, every
/// one is the root frame.
pub fn skin_matrices(
    skeleton: &Skeleton,
    pose: &Pose,
    out: &mut Vec<Mat4>,
) -> Result<(), AnimError> {
    model_matrices(skeleton, pose, out)?;
    let root = skeleton.root();
    for (matrix, inverse_bind) in out.iter_mut().zip(skeleton.inverse_bind()) {
        *matrix = root * *matrix * *inverse_bind;
    }
    Ok(())
}

/// How far, entry by entry, a skin matrix at the skeleton's rest may be from the identity: a
/// tenth of a millimetre in its translation.
pub const REST_TOLERANCE: f32 = 1e-4;

/// Refuses a skeleton whose skin matrices at its rest pose are not the identity within
/// `REST_TOLERANCE`, naming the first bone (in the skeleton's order) that moves its vertices at
/// rest. A mesh drawn at rest must be where its bones put it, so a mesh bound in another pose
/// than its skeleton's rest, or a skeleton whose root frame and inverse binds do not undo each
/// other, is refused.
pub fn check_bound_at_rest(skeleton: &Skeleton) -> Result<(), AnimError> {
    let mut at_rest = Vec::new();
    skin_matrices(skeleton, &skeleton.rest_pose(), &mut at_rest)?;
    let identity = Mat4::IDENTITY.to_cols_array();
    let moved = skeleton.joints().iter().zip(&at_rest).find(|(_, m)| {
        m.to_cols_array()
            .iter()
            .zip(&identity)
            .any(|(a, b)| (a - b).abs() > REST_TOLERANCE)
    });
    match moved {
        Some((joint, _)) => Err(AnimError(format!(
            "the skin of \"{}\" is bound in another pose than its skeleton's rest (the bone \
             \"{}\" moves its vertices at rest): export it at the rest position",
            skeleton.name(),
            joint.name
        ))),
        None => Ok(()),
    }
}
