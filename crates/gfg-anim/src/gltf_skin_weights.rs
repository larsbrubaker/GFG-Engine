//! A skinned primitive's bones and weights: for each vertex, the up to eight bones that move it
//! (`JOINTS_0`, and `JOINTS_1` for the fifth to eighth) and how much each does (`WEIGHTS_0`,
//! `WEIGHTS_1`). One reader for the renderer's loader, which keeps them for the skinning pass,
//! and the art bake, which holds a mesh to what the game loads; it does not link the renderer,
//! so the reading lives here. A play figure's mesh has four bones a vertex; a close view's mesh
//! has up to eight where lips and knuckles need them.
//!
//! A vertex's bone comes back as its index in the skeleton, not the file's: the file numbers
//! its bones in the skin's order, and `Rig::joint_remap` (`gltf_read.rs`) takes that order to
//! the skeleton's, the order every skin matrix comes in. Weights come back scaled to sum to one
//! over all eight (summed in `f64`, so even the largest finite weights add up), so a vertex an
//! exporter left summing to 0.98 is not drawn shrunk toward the skeleton's root. The bones that
//! hold a vertex (a weight above zero) come back packed to the front, in the file's order of
//! slots, so a vertex `n` bones move uses exactly its first `n` slots whichever slots of the two
//! sets the file put them in: four or fewer always fit the first four. The slots past them have
//! weight zero and bone 0, whatever the file held there.
//!
//! What it refuses, naming the attribute or the vertex: a missing `JOINTS_0` or `WEIGHTS_0`, a
//! `JOINTS_1` without its `WEIGHTS_1` or the other way round, a `JOINTS_2` or `WEIGHTS_2` (more
//! than eight bones on a vertex, which the skinning does not read), attributes of either set that
//! `check_accessor` refuses (bones: four plain `u8` or `u16`; weights: four floats or normalised
//! `u8` or `u16`; never sparse, one per vertex, inside their buffer), a bone past the skin's, a
//! weight that is negative or not a number, and a vertex whose weights are all zero (no bone
//! holds it, so it would fall to the skeleton's origin).

use gltf::accessor::{DataType, Dimensions};
use gltf::mesh::Semantic;

use crate::error::AnimError;
use crate::gltf_read::{check_accessor, Expect, Integers};

/// The most bones that move one vertex.
pub const MAX_BONES: usize = 8;

/// One vertex's bones (indices into the skeleton) and their weights, summing to one, the bones
/// that hold it first (see the header) and the rest of weight zero.
pub type BoneWeights = ([u16; MAX_BONES], [f32; MAX_BONES]);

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
    for semantic in [Semantic::Joints(2), Semantic::Weights(2)] {
        if primitive.get(&semantic).is_some() {
            return refuse(format!(
                "a skinned primitive has {}: more than eight bones move a vertex, and at most \
                 eight are read; export with at most eight influences",
                semantic.to_string()
            ));
        }
    }
    let second =
        match (
            primitive.get(&Semantic::Joints(1)).is_some(),
            primitive.get(&Semantic::Weights(1)).is_some(),
        ) {
            (true, true) => true,
            (false, false) => false,
            (true, false) => {
                return refuse(
                    "a skinned primitive has JOINTS_1 but no WEIGHTS_1: the fifth to eighth bones \
                 of a vertex need their weights"
                        .into(),
                )
            }
            (false, true) => return refuse(
                "a skinned primitive has WEIGHTS_1 but no JOINTS_1: the fifth to eighth weights \
                 of a vertex need their bones"
                    .into(),
            ),
        };
    let first = read_set(primitive, buffers, vertices, 0)?;
    let second = match second {
        true => Some(read_set(primitive, buffers, vertices, 1)?),
        false => None,
    };
    (first.into_iter().enumerate())
        .map(|(vertex, (joints_low, weights_low))| {
            let (joints_high, weights_high) = match &second {
                Some(second) => second[vertex],
                None => ([0; 4], [0.0; 4]),
            };
            let mut file_joints = [0u16; MAX_BONES];
            let mut file_weights = [0f32; MAX_BONES];
            file_joints[..4].copy_from_slice(&joints_low);
            file_joints[4..].copy_from_slice(&joints_high);
            file_weights[..4].copy_from_slice(&weights_low);
            file_weights[4..].copy_from_slice(&weights_high);
            bone_weights(vertex, file_joints, file_weights, remap)
        })
        .collect()
}

/// Set `set`'s bones and weights (`JOINTS_<set>`, `WEIGHTS_<set>`) of `primitive`'s `vertices`
/// vertices as the file holds them, each attribute checked and refused by name.
#[allow(clippy::type_complexity)]
fn read_set(
    primitive: &gltf::Primitive,
    buffers: &[&[u8]],
    vertices: usize,
    set: u32,
) -> Result<Vec<([u16; 4], [f32; 4])>, AnimError> {
    let refuse = |why: String| Err(AnimError(why));
    let Some(joints) = primitive.get(&Semantic::Joints(set)) else {
        return refuse(format!(
            "a skinned primitive has no JOINTS_{set}: each vertex names the bones that move it"
        ));
    };
    let Some(weights) = primitive.get(&Semantic::Weights(set)) else {
        return refuse(format!(
            "a skinned primitive has no WEIGHTS_{set}: each vertex says how much each bone \
             moves it"
        ));
    };
    let bones = Expect {
        dimensions: Dimensions::Vec4,
        types: &[DataType::U8, DataType::U16],
        integers: Integers::Plain,
        count: Some(vertices),
    };
    let joints_name = format!("a skinned primitive's JOINTS_{set}");
    check_accessor(&joints, &joints_name, &bones, buffers)?;
    let shares = Expect {
        dimensions: Dimensions::Vec4,
        types: &[DataType::F32, DataType::U8, DataType::U16],
        integers: Integers::Normalised,
        count: Some(vertices),
    };
    let weights_name = format!("a skinned primitive's WEIGHTS_{set}");
    check_accessor(&weights, &weights_name, &shares, buffers)?;
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).copied());
    let joints: Vec<[u16; 4]> = match reader.read_joints(set) {
        Some(joints) => joints.into_u16().collect(),
        None => return refuse(format!("{joints_name} cannot be read")),
    };
    let weights: Vec<[f32; 4]> = match reader.read_weights(set) {
        Some(weights) => weights.into_f32().collect(),
        None => return refuse(format!("{weights_name} cannot be read")),
    };
    if joints.len() != vertices || weights.len() != vertices {
        return refuse(format!(
            "a skinned primitive has {} JOINTS_{set} and {} WEIGHTS_{set} for its {vertices} \
             vertices",
            joints.len(),
            weights.len()
        ));
    }
    Ok(joints.into_iter().zip(weights).collect())
}

/// One vertex's bones taken to the skeleton's order and packed to the front with its weights,
/// scaled to sum to one.
fn bone_weights(
    vertex: usize,
    file_joints: [u16; MAX_BONES],
    file_weights: [f32; MAX_BONES],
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
    // The bones that hold the vertex, packed to the front in the file's order, so the slots a
    // vertex uses are always its first `n` and a vertex of four or fewer fits the first set.
    let (mut joints, mut weights) = ([0u16; MAX_BONES], [0f32; MAX_BONES]);
    let mut used = 0;
    for (&file_joint, &weight) in file_joints.iter().zip(&file_weights) {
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
        (joints[used], weights[used]) = (joint, (f64::from(weight) / sum) as f32);
        used += 1;
    }
    Ok((joints, weights))
}
