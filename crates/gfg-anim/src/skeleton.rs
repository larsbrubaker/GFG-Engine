//! A skeleton: named bones, each placed relative to its parent, with the inverse bind matrix
//! that takes a mesh vertex from the model's space into the bone's own. `Skeleton::new` checks
//! the bones once, so everything after (sampling in `clip.rs`, the matrices in `pose.rs`) can
//! walk them by index without checking again: a parent always comes before its children, names
//! are unique, there are at most `MAX_JOINTS` and exactly one inverse bind matrix per bone.

use std::collections::BTreeMap;

use glam::{Mat4, Quat, Vec3};

use crate::error::AnimError;
use crate::pose::Pose;

/// The most bones one skeleton may have. A bone's parent is a `u16`, and a skinned vertex names
/// its bones by index, so the count is bounded where the renderer's buffers are sized.
pub const MAX_JOINTS: usize = 256;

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
    inverse_bind: Vec<Mat4>,
    root: Mat4,
}

impl Skeleton {
    /// A skeleton from its bones, parents listed before their children, and one inverse bind
    /// matrix per bone in the same order. Refuses, naming the bone, a child listed before its
    /// parent, a parent index past the end, a repeated name, more than `MAX_JOINTS` bones and an
    /// inverse bind count that differs from the bone count.
    pub fn new(
        name: impl Into<String>,
        joints: Vec<Joint>,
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
        Ok(Skeleton {
            name,
            joints,
            inverse_bind,
            root,
        })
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
