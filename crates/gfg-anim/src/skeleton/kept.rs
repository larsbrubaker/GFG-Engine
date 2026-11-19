//! A skeleton's byte form (`crate::kept`): its name, far tier, bones, inverse binds and root
//! frame, written as they are and read back through `Skeleton::tiered`, so a kept skeleton
//! passes every check a freshly made one does. `tiered` keeps each rest rotation at unit length
//! by dividing it by its length, which can move the last bit of a rotation already at unit
//! length; reading keeps the written bits instead, once they are unit length within
//! `KEPT_UNIT_TOLERANCE`, so a kept skeleton is the written one bit for bit.

use glam::Mat4;

use super::{Joint, Skeleton, Transform};
use crate::error::AnimError;
use crate::kept::{KeptReader, KeptWriter};

/// How far from 1 a kept rotation's length may be: a rotation divided by its own length is
/// within a few units in the last place of it, far inside this.
pub(crate) const KEPT_UNIT_TOLERANCE: f32 = 1e-5;

/// The fewest bytes one kept bone takes: an empty name's length, the parent's tag and its rest.
const LEAST_JOINT_BYTES: usize = 8 + 1 + 10 * 4;

impl Skeleton {
    /// Appends this skeleton's byte form to `out` (see the file header).
    pub fn write_kept(&self, out: &mut KeptWriter) {
        let Skeleton {
            name,
            joints,
            far_len,
            inverse_bind,
            root,
        } = self;
        out.str(name);
        out.count(*far_len);
        out.count(joints.len());
        for joint in joints {
            let Joint { name, parent, rest } = joint;
            out.str(name);
            match parent {
                Some(parent) => {
                    out.u8(1);
                    out.u16(*parent);
                }
                None => out.u8(0),
            }
            write_transform(out, rest);
        }
        for bind in inverse_bind {
            out.mat4(bind);
        }
        out.mat4(root);
    }

    /// A skeleton read back from its byte form, refused as `Skeleton::tiered` refuses one, and
    /// for a rest rotation whose length is not 1 within `KEPT_UNIT_TOLERANCE`.
    pub fn read_kept(input: &mut KeptReader) -> Result<Skeleton, AnimError> {
        let name = input.string()?;
        let far_len = input.index()?;
        let count = input.count(LEAST_JOINT_BYTES)?;
        let mut joints = Vec::with_capacity(count);
        for _ in 0..count {
            let name = input.string()?;
            let parent = match input.u8()? {
                0 => None,
                1 => Some(input.u16()?),
                tag => return Err(input.bad(format!("a bone's parent tagged {tag}"))),
            };
            let rest = read_transform(input)?;
            joints.push(Joint { name, parent, rest });
        }
        // Sixteen floats a matrix, one a bone: `count` already fits what is left.
        let mut inverse_bind = Vec::with_capacity(count);
        for _ in 0..count {
            inverse_bind.push(input.mat4()?);
        }
        let root: Mat4 = input.mat4()?;
        let rotations: Vec<_> = joints.iter().map(|joint| joint.rest.rotation).collect();
        let mut skeleton = Skeleton::tiered(name, joints, far_len, inverse_bind, root)?;
        for (joint, rotation) in skeleton.joints.iter_mut().zip(rotations) {
            if (rotation.length() - 1.0).abs() > KEPT_UNIT_TOLERANCE {
                return Err(input.bad(format!(
                    "bone \"{}\" rests turned by {rotation}, which is not of unit length",
                    joint.name
                )));
            }
            joint.rest.rotation = rotation;
        }
        Ok(skeleton)
    }
}

fn write_transform(out: &mut KeptWriter, transform: &Transform) {
    let Transform {
        translation,
        rotation,
        scale,
    } = transform;
    out.vec3(*translation);
    out.quat(*rotation);
    out.vec3(*scale);
}

fn read_transform(input: &mut KeptReader) -> Result<Transform, AnimError> {
    Ok(Transform {
        translation: input.vec3()?,
        rotation: input.quat()?,
        scale: input.vec3()?,
    })
}
