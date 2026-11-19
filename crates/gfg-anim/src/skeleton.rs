//! A skeleton: named bones, each placed relative to its parent, with the inverse bind matrix
//! that takes a mesh vertex from the model's space into the bone's own. `Skeleton::new` checks
//! the bones once, so everything after (sampling in `clip.rs`, the matrices in `pose.rs`) can
//! walk them by index without checking again: a parent always comes before its children, names
//! are unique, there are at most `MAX_JOINTS` and exactly one inverse bind matrix per bone, the
//! root frame and every inverse bind are finite, affine matrices, the matrices a skin matrix is
//! made of at rest stay far inside what an `f32` holds (`skin_out_of_reach`), and
//! every rest is finite, turned by a unit rotation and scaled the same along every axis, never
//! negatively, however the skeleton was made (in code or read from a file).
//!
//! The bones are in two tiers (Docs/Technical/SKELETONS.md, "One skeleton, in layers"): the far
//! tier, the bones every clip may key and a figure seen from afar is posed by, and the near tier
//! (twists, helpers, the face), posed only on a figure seen close. The far bones come first:
//! bones `0..far_len()` are the far tier and the rest the near, and no far bone hangs under a
//! near one. So a far figure poses and sends only that prefix, and a figure that goes near keeps
//! the very same matrices for it. `Skeleton::new` makes every bone far; `Skeleton::tiered` names
//! where the far tier ends, and both check the rule. A pose of a skeleton holds either every
//! bone or the far tier alone (`check_tier`, which sampling and posing both go through).

use std::collections::BTreeMap;

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::error::AnimError;
use crate::pose::Pose;

pub(crate) mod kept;

/// The most bones one skeleton may have: room for a near tier with a full face and loose things
/// (a cloak, long hair) beside the far tier. A bone's parent and a skinned vertex's bones are
/// `u16`s, which hold far more; the renderer's palette is a storage buffer of any length.
pub const MAX_JOINTS: usize = 512;

/// How far a bone's scale may differ between its axes and still count as one scale.
pub(crate) const UNIFORM_SCALE_TOLERANCE: f32 = 1e-4;

/// What is wrong with a bone's scale, as the words "negative scale (…)" or "uneven scale (…)",
/// or nothing when it is the same along every axis (within `UNIFORM_SCALE_TOLERANCE`) and not
/// negative. A bone keeps to this at rest (`gltf_skin.rs`) and in every scale key (`clip.rs`),
/// so placements compose without shear and no bone mirrors.
pub(crate) fn scale_problem(scale: Vec3) -> Option<String> {
    if scale.min_element() < 0.0 {
        Some(format!("negative scale {scale}: a bone may not mirror"))
    } else if scale.max_element() - scale.min_element() > UNIFORM_SCALE_TOLERANCE {
        Some(format!(
            "uneven scale {scale}: a bone scales the same along every axis"
        ))
    } else {
        None
    }
}

/// The largest size (Frobenius norm) any matrix on the way to a skin matrix may reach: a bone's
/// placement in the skeleton's space, that times the root frame, and that times the bone's
/// inverse bind. Far past any figure's, and far enough below the largest `f32` (about 3.4e38)
/// that the placement in the world and the camera's view and projection matrices the renderer
/// applies after still give finite numbers.
const SKIN_LIMIT: f64 = 1e30;

/// How far a root frame's or an inverse bind's last row may be from (0, 0, 0, 1) and still count
/// as an affine matrix (a placement, with no projection in it).
const AFFINE_TOLERANCE: f32 = 1e-6;

/// Whether `matrix` is affine: its last row (0, 0, 0, 1) within `AFFINE_TOLERANCE`. glam keeps
/// columns, so that row is each column's fourth component.
fn is_affine(matrix: Mat4) -> bool {
    let row = Vec4::new(
        matrix.x_axis.w,
        matrix.y_axis.w,
        matrix.z_axis.w,
        matrix.w_axis.w,
    );
    row.abs_diff_eq(Vec4::W, AFFINE_TOLERANCE)
}

/// How far one bone's placement reaches, relative to its parent: the longest its translation
/// gets and the largest its (uniform, non-negative) scale gets, over its rest and any keys.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Extent {
    pub translation: f32,
    pub scale: f32,
}

/// The size (Frobenius norm) of a matrix, in `f64` so that it cannot overflow.
fn norm(matrix: Mat4) -> f64 {
    matrix
        .to_cols_array()
        .iter()
        .map(|&entry| f64::from(entry) * f64::from(entry))
        .sum::<f64>()
        .sqrt()
}

/// A placement: scale first, then rotation, then translation, relative to the parent bone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    /// No move, no turn, unit scale.
    pub const IDENTITY: Transform = Transform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// The matrix that applies this placement to a point.
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

impl Default for Transform {
    fn default() -> Self {
        Transform::IDENTITY
    }
}

/// One bone: its name, the index of its parent (none for a root bone) and its rest placement
/// relative to that parent.
#[derive(Clone, PartialEq, Debug)]
pub struct Joint {
    pub name: String,
    pub parent: Option<u16>,
    pub rest: Transform,
}

/// A checked list of bones (see the file header for what is checked), with each bone's inverse
/// bind matrix and the root frame every skin matrix is finally placed in (the transform of the
/// node that holds the skeleton in its model).
#[derive(Clone, PartialEq, Debug)]
pub struct Skeleton {
    name: String,
    joints: Vec<Joint>,
    far_len: usize,
    inverse_bind: Vec<Mat4>,
    root: Mat4,
}

impl Skeleton {
    /// A skeleton from its bones, parents listed before their children, and one inverse bind
    /// matrix per bone in the same order. Refuses, naming the bone, a child listed before its
    /// parent, a parent index past the end, a repeated name, more than `MAX_JOINTS` bones, an
    /// inverse bind count that differs from the bone count, a root frame or an inverse bind
    /// matrix that is not finite numbers or not affine (its last row (0, 0, 0, 1)), a matrix on
    /// the way to a skin matrix at rest that could grow past what an `f32` holds
    /// (`skin_out_of_reach`), and a rest placement that is not
    /// finite, whose rotation has no usable length, or whose scale is negative or uneven
    /// (`scale_problem`). Each rest rotation is kept at unit length. Every bone is in the far
    /// tier (`Skeleton::tiered` makes one with a near tier).
    pub fn new(
        name: impl Into<String>,
        joints: Vec<Joint>,
        inverse_bind: Vec<Mat4>,
        root: Mat4,
    ) -> Result<Skeleton, AnimError> {
        let far_len = joints.len();
        Skeleton::tiered(name, joints, far_len, inverse_bind, root)
    }

    /// A skeleton as `Skeleton::new` makes one, whose first `far_len` bones are the far tier and
    /// the rest the near (see the file header). Refuses as `new` does, and also a `far_len` past
    /// the bone count, a root bone in the near tier (a far figure would then pose nothing under
    /// it) and a far bone whose parent is near, naming both bones: a far figure does not pose its
    /// near bones, so a far bone under one would have no placement.
    pub fn tiered(
        name: impl Into<String>,
        joints: Vec<Joint>,
        far_len: usize,
        inverse_bind: Vec<Mat4>,
        root: Mat4,
    ) -> Result<Skeleton, AnimError> {
        let name = name.into();
        if joints.len() > MAX_JOINTS {
            return Err(AnimError(format!(
                "skeleton \"{name}\" has {} bones, more than the {MAX_JOINTS} a skeleton may have",
                joints.len()
            )));
        }
        if inverse_bind.len() != joints.len() {
            return Err(AnimError(format!(
                "skeleton \"{name}\" has {} bones but {} inverse bind matrices: it needs one per \
                 bone, in the bones' order",
                joints.len(),
                inverse_bind.len()
            )));
        }
        if !root.is_finite() {
            return Err(AnimError(format!(
                "skeleton \"{name}\" has a root frame that is not finite numbers: {root}"
            )));
        }
        if let Some((joint, _)) = joints
            .iter()
            .zip(&inverse_bind)
            .find(|(_, bind)| !bind.is_finite())
        {
            return Err(AnimError(format!(
                "skeleton \"{name}\", bone \"{}\": its inverse bind matrix is not finite \
                 numbers",
                joint.name
            )));
        }
        if !is_affine(root) {
            return Err(AnimError(format!(
                "skeleton \"{name}\" has a root frame that is not a placement: its last row is \
                 not (0, 0, 0, 1)"
            )));
        }
        if let Some((joint, _)) = joints
            .iter()
            .zip(&inverse_bind)
            .find(|(_, bind)| !is_affine(**bind))
        {
            return Err(AnimError(format!(
                "skeleton \"{name}\", bone \"{}\": its inverse bind matrix is not a placement: \
                 its last row is not (0, 0, 0, 1)",
                joint.name
            )));
        }
        if far_len > joints.len() {
            return Err(AnimError(format!(
                "skeleton \"{name}\" has {} bones, fewer than the {far_len} its far tier is said \
                 to hold",
                joints.len()
            )));
        }
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for (index, joint) in joints.iter().enumerate() {
            if let Some(first) = seen.insert(joint.name.as_str(), index) {
                return Err(AnimError(format!(
                    "skeleton \"{name}\" names two bones \"{}\" (bones {first} and {index}): a \
                     clip finds its bones by name, so each name must be unique",
                    joint.name
                )));
            }
            let Some(parent) = joint.parent.map(usize::from) else {
                if index >= far_len {
                    return Err(AnimError(format!(
                        "skeleton \"{name}\": root bone \"{}\" is in the near tier: a far \
                         figure is posed by its far bones alone, so every root bone is far",
                        joint.name
                    )));
                }
                continue;
            };
            if parent == index {
                return Err(AnimError(format!(
                    "skeleton \"{name}\": bone \"{}\" is its own parent",
                    joint.name
                )));
            }
            match joints.get(parent) {
                None => {
                    return Err(AnimError(format!(
                        "skeleton \"{name}\": bone \"{}\" names parent {parent}, but the skeleton \
                         has only {} bones",
                        joint.name,
                        joints.len()
                    )))
                }
                // Before the order's check: a near parent lies past every far bone, so a far
                // bone under one is also listed before it, and the tier is the mistake to name.
                Some(parent_joint) if index < far_len && parent >= far_len => {
                    return Err(AnimError(format!(
                        "skeleton \"{name}\": far bone \"{}\" hangs under near bone \"{}\": a \
                         far figure does not pose its near bones, so a far bone's parent must be \
                         far too",
                        joint.name, parent_joint.name
                    )))
                }
                Some(parent_joint) if parent > index => {
                    return Err(AnimError(format!(
                        "skeleton \"{name}\": bone \"{}\" is listed before its parent \"{}\": \
                         every parent must come before its children",
                        joint.name, parent_joint.name
                    )))
                }
                Some(_) => {}
            }
        }
        let joints = joints
            .into_iter()
            .map(|joint| checked_rest(&name, joint))
            .collect::<Result<Vec<Joint>, AnimError>>()?;
        let skeleton = Skeleton {
            name,
            joints,
            far_len,
            inverse_bind,
            root,
        };
        let rest = skeleton.extents([], Vec3::ZERO);
        if let Some((bone, why)) = skeleton.skin_out_of_reach(&rest) {
            return Err(AnimError(format!(
                "skeleton \"{}\", bone \"{bone}\": at rest {why}, past what the renderer's \
                 numbers hold, so a number in its root, its rests or its inverse binds is out of \
                 all proportion",
                skeleton.name
            )));
        }
        Ok(skeleton)
    }

    /// The first bone, by name, with what would grow too large, when each bone's placement
    /// relative to its parent stays within `extents[bone]`; nothing when no matrix on the way to
    /// any skin matrix passes `SKIN_LIMIT`.
    ///
    /// Every bone's scale is uniform and non-negative, so a bone's placement in the skeleton's
    /// space is `S` times a rotation plus an offset no longer than `T`, where down the bones
    /// (parents first, the root bone's parent at `S = 1`, `T = 0`) `S = S_parent * scale` and
    /// `T = T_parent + S_parent * translation`. Its size is then at most `√3·S + T + 1`. That
    /// bound, that times the root frame's size, and that times the inverse bind's size are each
    /// checked as they are multiplied in, in `f64`, so every product the skin matrix is made of
    /// stays inside the limit whatever the sizes of the root and the binds (which `new` holds
    /// affine). So a pose whose placements keep within `extents` gives finite skin matrices.
    pub(crate) fn skin_out_of_reach(&self, extents: &[Extent]) -> Option<(&str, String)> {
        let root = norm(self.root);
        let reach = self.chain_reach(extents);
        let joints = self.joints.iter().zip(&self.inverse_bind).zip(reach);
        for ((joint, bind), (scale, offset)) in joints {
            let placed = 3f64.sqrt() * scale + offset + 1.0;
            let rooted = root * placed;
            let skinned = rooted * norm(*bind);
            let checks = [
                (placed, "its placement in the skeleton's space could reach"),
                (rooted, "its placement in the root frame could reach"),
                (skinned, "its skin matrix could reach"),
            ];
            for (size, what) in checks {
                if !(size.is_finite() && size < SKIN_LIMIT) {
                    return Some((joint.name.as_str(), format!("{what} {size:e}")));
                }
            }
        }
        None
    }

    /// Each bone's extent (`Extent`) over its rest and `keys` (a bone by index, its translation
    /// keys and its scale keys; a bone the skeleton lacks is passed over), a root bone's
    /// translation measured from `centre`: what `Clip::bind` checks a clip by (from the origin)
    /// and `reach.rs` bounds a pose by (from the root bone at rest).
    pub(crate) fn extents<'a>(
        &self,
        keys: impl IntoIterator<Item = (usize, &'a [Vec3], &'a [Vec3])>,
        centre: Vec3,
    ) -> Vec<Extent> {
        let from = |joint: &Joint, at: Vec3| {
            if joint.parent.is_none() {
                at - centre
            } else {
                at
            }
        };
        let mut extents: Vec<Extent> = (self.joints.iter())
            .map(|joint| Extent {
                translation: from(joint, joint.rest.translation).length(),
                scale: joint.rest.scale.abs().max_element(),
            })
            .collect();
        for (bone, translations, scales) in keys {
            let (Some(joint), Some(extent)) = (self.joints.get(bone), extents.get_mut(bone)) else {
                continue;
            };
            for at in translations {
                extent.translation = extent.translation.max(from(joint, *at).length());
            }
            for scale in scales {
                extent.scale = extent.scale.max(scale.abs().max_element());
            }
        }
        extents
    }

    /// Each bone's (S, T) when each bone's placement relative to its parent stays within
    /// `extents[bone]`, in the bones' order (`skin_out_of_reach` says what they bound): `S` the
    /// largest its scale in the skeleton's space gets, `T` the furthest its joint stands from
    /// where its root's translation is measured from.
    pub(crate) fn chain_reach(&self, extents: &[Extent]) -> Vec<(f64, f64)> {
        let mut reach: Vec<(f64, f64)> = Vec::with_capacity(self.joints.len());
        for (joint, extent) in self.joints.iter().zip(extents) {
            let (parent_scale, parent_offset) = joint
                .parent
                .and_then(|parent| reach.get(usize::from(parent)).copied())
                .unwrap_or((1.0, 0.0));
            let scale = parent_scale * f64::from(extent.scale);
            let offset = parent_offset + parent_scale * f64::from(extent.translation);
            reach.push((scale, offset));
        }
        reach
    }

    /// The skeleton's name, as its file gives it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The bones, every parent before its children.
    pub fn joints(&self) -> &[Joint] {
        &self.joints
    }

    /// How many bones there are.
    pub fn len(&self) -> usize {
        self.joints.len()
    }

    /// How many bones the far tier holds: bones `0..far_len()` are far (every clip may key them,
    /// and a figure seen from afar is posed by them alone), the rest near.
    pub fn far_len(&self) -> usize {
        self.far_len
    }

    /// How many bones the near tier holds, after the far: `len() - far_len()`.
    pub fn near_len(&self) -> usize {
        self.joints.len() - self.far_len
    }

    /// Whether there are no bones at all.
    pub fn is_empty(&self) -> bool {
        self.joints.is_empty()
    }

    /// One inverse bind matrix per bone, in the bones' order.
    pub fn inverse_bind(&self) -> &[Mat4] {
        &self.inverse_bind
    }

    /// The frame every skin matrix is placed in last.
    pub fn root(&self) -> Mat4 {
        self.root
    }

    /// The index of the bone with this name.
    pub fn joint_index(&self, name: &str) -> Option<usize> {
        self.joints.iter().position(|joint| joint.name == name)
    }

    /// Every bone at its rest placement.
    pub fn rest_pose(&self) -> Pose {
        Pose {
            locals: self.joints.iter().map(|joint| joint.rest).collect(),
        }
    }
}

/// Refuses, as `what` (a pose, a sample) of skeleton `skeleton`, a bone count `bones` that is
/// neither the far tier's `far_len` nor every bone's `len`: a pose holds one tier or both, and
/// anything between would leave some far bone unposed or some near bone half there. `what` is
/// only asked for on a refusal, so a check every frame allocates nothing.
pub(crate) fn check_tier(
    skeleton: &str,
    what: impl FnOnce() -> String,
    bones: usize,
    far_len: usize,
    len: usize,
) -> Result<(), AnimError> {
    if bones == far_len || bones == len {
        return Ok(());
    }
    let holds = if far_len == len {
        format!("which has {len} bones, all far")
    } else {
        format!("whose far tier is {far_len} bones of {len}")
    };
    Err(AnimError(format!(
        "{} of {bones} bones does not fit skeleton \"{skeleton}\", {holds}: a pose holds the \
         far tier alone or every bone",
        what()
    )))
}

/// `joint` with its rest rotation at unit length, or why its rest cannot be a bone's.
fn checked_rest(skeleton: &str, mut joint: Joint) -> Result<Joint, AnimError> {
    let at = format!("skeleton \"{skeleton}\", bone \"{}\"", joint.name);
    let rest = &mut joint.rest;
    if !rest.translation.is_finite() || !rest.scale.is_finite() || !rest.rotation.is_finite() {
        return Err(AnimError(format!(
            "{at} rests at {:?}, which is not finite numbers",
            rest
        )));
    }
    let length = rest.rotation.length();
    if !(length > 0.0 && length.is_finite()) {
        return Err(AnimError(format!(
            "{at} rests turned by {}, which has no usable length and so is no rotation",
            rest.rotation
        )));
    }
    rest.rotation /= length;
    if let Some(why) = scale_problem(rest.scale) {
        return Err(AnimError(format!("{at} rests at the {why}")));
    }
    Ok(joint)
}
