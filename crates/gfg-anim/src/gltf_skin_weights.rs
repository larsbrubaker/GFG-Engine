//! A skinned primitive's bones and weights: for each vertex, the four bones (`JOINTS_0`) that
//! move it and how much each does (`WEIGHTS_0`). One reader for the renderer's loader, which
//! keeps them for the skinning pass, and the art bake, which holds a mesh to what the game
//! loads; it does not link the renderer, so the reading lives here.
//!
//! A vertex's bone comes back as its index in the skeleton, not the file's: the file numbers
//! its bones in the skin's order, and `Rig::joint_remap` (`gltf_read.rs`) takes that order to
//! the skeleton's, the order every skin matrix comes in. Weights come back scaled to sum to one
//! (summed in `f64`, so even the largest finite weights add up), so a vertex an exporter left
//! summing to 0.98 is not drawn shrunk toward the skeleton's root. A bone of weight zero is
//! unused and comes back as bone 0, whatever the file held there.
//!
//! What it refuses, naming the attribute or the vertex: a missing `JOINTS_0` or `WEIGHTS_0`, a
//! `JOINTS_1` or `WEIGHTS_1` (more than four bones on a vertex, which the skinning does not
//! read), attributes that `check_accessor` refuses (bones: four plain `u8` or `u16`; weights:
//! four floats or normalised `u8` or `u16`; never sparse, one per vertex, inside their buffer),
//! a bone past the skin's, a weight that is negative or not a number, and a vertex whose
//! weights are all zero (no bone holds it, so it would fall to the skeleton's origin).

use gltf::accessor::{DataType, Dimensions};
use gltf::mesh::Semantic;

use crate::error::AnimError;
use crate::gltf_read::{check_accessor, Expect, Integers};

/// One vertex's bones (indices into the skeleton) and their weights, summing to one.
pub type BoneWeights = ([u16; 4], [f32; 4]);

/// The bones and weights of each of `primitive`'s `vertices` vertices (its positions' count),
/// each bone taken through `remap` from the skin's order to the skeleton's
/// (`Rig::joint_remap`). `buffers[i]` holds the bytes of the document's buffer `i`
/// (`glb_buffers`); the document is one `parse_glb` made.
pub fn read_skin_weights(
    primitive: &gltf::Primitive,
    buffers: &[&[u8]],
    remap: &[u16],
    vertices: usize,
) -> Result<Vec<BoneWeights>, AnimError> {
    let refuse = |why: String| Err(AnimError(why));
    for semantic in [Semantic::Joints(1), Semantic::Weights(1)] {
        if primitive.get(&semantic).is_some() {
            return refuse(format!(
                "a skinned primitive has {}: more than four bones move a vertex, and at most \
                 four are read; export with at most four influences",
                semantic.to_string()
            ));
        }
    }
    let Some(joints) = primitive.get(&Semantic::Joints(0)) else {
        return refuse(
            "a skinned primitive has no JOINTS_0: each vertex names the bones that move it".into(),
        );
    };
    let Some(weights) = primitive.get(&Semantic::Weights(0)) else {
        return refuse(
            "a skinned primitive has no WEIGHTS_0: each vertex says how much each bone moves it"
                .into(),
        );
    };
    let bones = Expect {
        dimensions: Dimensions::Vec4,
        types: &[DataType::U8, DataType::U16],
        integers: Integers::Plain,
        count: Some(vertices),
    };
    check_accessor(&joints, "a skinned primitive's JOINTS_0", &bones, buffers)?;
    let shares = Expect {
        dimensions: Dimensions::Vec4,
        types: &[DataType::F32, DataType::U8, DataType::U16],
        integers: Integers::Normalised,
        count: Some(vertices),
    };
    check_accessor(
        &weights,
        "a skinned primitive's WEIGHTS_0",
        &shares,
        buffers,
    )?;
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).copied());
    let joints: Vec<[u16; 4]> = match reader.read_joints(0) {
        Some(joints) => joints.into_u16().collect(),
        None => return refuse("a skinned primitive's JOINTS_0 cannot be read".into()),
    };
    let weights: Vec<[f32; 4]> = match reader.read_weights(0) {
        Some(weights) => weights.into_f32().collect(),
        None => return refuse("a skinned primitive's WEIGHTS_0 cannot be read".into()),
    };
    if joints.len() != vertices || weights.len() != vertices {
        return refuse(format!(
            "a skinned primitive has {} JOINTS_0 and {} WEIGHTS_0 for its {vertices} vertices",
            joints.len(),
            weights.len()
        ));
    }
    joints
        .into_iter()
        .zip(weights)
        .enumerate()
        .map(|(vertex, (joints, weights))| bone_weights(vertex, joints, weights, remap))
        .collect()
}

/// One vertex's bones taken to the skeleton's order and its weights scaled to sum to one.
fn bone_weights(
    vertex: usize,
    file_joints: [u16; 4],
    file_weights: [f32; 4],
    remap: &[u16],
) -> Result<BoneWeights, AnimError> {
    if let Some(bad) = file_weights.iter().find(|w| !w.is_finite() || **w < 0.0) {
        return Err(AnimError(format!(
            "vertex {vertex} of a skinned primitive has the weight {bad}: a weight is a number \
             from zero up"
        )));
    }
    let sum = file_weights.iter().map(|&w| f64::from(w)).sum::<f64>();
    if !(sum.is_finite() && sum > 0.0) {
        return Err(AnimError(format!(
            "vertex {vertex} of a skinned primitive has no weight on any bone, so nothing moves \
             it: weight every vertex to at least one bone"
        )));
    }
    let mut joints = [0u16; 4];
    for (slot, (&file_joint, &weight)) in file_joints.iter().zip(&file_weights).enumerate() {
        // A bone with no weight is unused: exporters write 0 there, and any index is harmless.
        if weight == 0.0 {
            continue;
        }
        let Some(&joint) = remap.get(usize::from(file_joint)) else {
            return Err(AnimError(format!(
                "vertex {vertex} of a skinned primitive names bone {file_joint}, but its skin has \
                 {} bones",
                remap.len()
            )));
        };
        joints[slot] = joint;
    }
    Ok((joints, file_weights.map(|w| (f64::from(w) / sum) as f32)))
}
