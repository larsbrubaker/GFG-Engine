//! A face clip: curves of a face's controls over time (`jawOpen`, `mouthFunnel`, ...), the same
//! for every body with a face, read from a glb of its own (`read_face_clip`). The file holds
//! one animation whose channels key glTF morph weights (path `weights`) on a node whose mesh
//! names its morph targets in `extras.targetNames`, each name a face control. That is what
//! Blender's glTF exporter writes for a shape-key action on a mesh whose shape keys are named
//! by the controls, so a face clip needs no tool of ours between the animator and the game.
//! Every morph target of such a mesh is a curve: the clip keys exactly the controls its mesh
//! has shape keys for, and a control it does not key is left to the layers under it.
//!
//! Keys interpolate as glTF says for weights: STEP holds a key until the next, LINEAR runs
//! straight between keys, CUBICSPLINE runs the Hermite curve through each key's value with its
//! in and out tangents (each key's outputs stored in-tangents, values, out-tangents). Before
//! the first key and after the last a curve holds its end value. A cubic curve may overshoot
//! between keys; the face holds every value within 0..1 where it is laid (`BoundFace::set_at`).
//!
//! What it refuses, in words naming the file: not exactly one animation; a channel keying any
//! part but weights, or on a node with no mesh; a mesh with no `extras.targetNames`, a target
//! with no name (or an empty one), names not as many as the mesh's morph targets, or a control
//! keyed twice; key values not as many as the key times times the targets (three times as many
//! for CUBICSPLINE); a key time that is not finite or not later than the one before (glTF's keys
//! rise strictly, and sampling finds a key by its time), keys not starting at zero or never
//! passing time; a key value (not a tangent) that is not finite or lies outside 0..1.
//! `FaceClip::check` refuses a control a given face does not have. Every accessor is checked
//! (`check_accessor`) before it is read, so no file panics the reader.

use gltf::accessor::{DataType, Dimensions};
use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation as FileInterpolation, Property};

use crate::error::AnimError;
use crate::face::{BoundFace, FaceValues};
use crate::gltf_clips::check_target;
use crate::gltf_parse::{glb_buffers, parse_glb};
use crate::gltf_read::{check_accessor, node_label, Expect, Integers};

/// How a curve runs between its keys, with the keys in the shape each needs.
#[derive(Clone, PartialEq, Debug)]
pub enum CurveKeys {
    /// Each key's value held until the next key.
    Step(Vec<f32>),
    /// Straight from each key's value to the next.
    Linear(Vec<f32>),
    /// Each key's in-tangent, value and out-tangent, the Hermite curve between.
    Cubic(Vec<[f32; 3]>),
}

/// One control's curve: its key times, in seconds from the clip's start, and its keys.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceCurve {
    pub control: String,
    pub times: Vec<f32>,
    pub keys: CurveKeys,
}

impl FaceCurve {
    /// The curve's value at `time` seconds, its end values held outside its keys.
    pub fn sample(&self, time: f32) -> f32 {
        let times = &self.times;
        let Some(&first) = times.first() else {
            return 0.0;
        };
        let last = times.len() - 1;
        let value_at = |k: usize| match &self.keys {
            CurveKeys::Step(v) | CurveKeys::Linear(v) => v[k],
            CurveKeys::Cubic(v) => v[k][1],
        };
        if time.is_nan() || time <= first {
            return value_at(0);
        }
        if time >= times[last] {
            return value_at(last);
        }
        // The key at or before `time`: times[k] <= time < times[k + 1].
        let k = times.partition_point(|&t| t <= time) - 1;
        let span = times[k + 1] - times[k];
        let s = (time - times[k]) / span;
        match &self.keys {
            CurveKeys::Step(v) => v[k],
            CurveKeys::Linear(v) => v[k] + (v[k + 1] - v[k]) * s,
            CurveKeys::Cubic(v) => {
                let (s2, s3) = (s * s, s * s * s);
                let from = (2.0 * s3 - 3.0 * s2 + 1.0) * v[k][1];
                let leave = span * (s3 - 2.0 * s2 + s) * v[k][2];
                let to = (-2.0 * s3 + 3.0 * s2) * v[k + 1][1];
                let arrive = span * (s3 - s2) * v[k + 1][0];
                from + leave + to + arrive
            }
        }
    }
}

/// A face clip as its file holds it: its curves by control name, in the file's order, and how
/// long it lasts (its latest key).
#[derive(Clone, PartialEq, Debug)]
pub struct FaceClip {
    pub file: String,
    pub duration: f32,
    pub curves: Vec<FaceCurve>,
}

impl FaceClip {
    /// Refuses, naming the clip's file, the face's and the control, a clip keying a control
    /// `face` does not have: what a caller checks before it plays the clip on that face.
    pub fn check(&self, face: &BoundFace) -> Result<(), AnimError> {
        match (self.curves.iter()).find(|curve| face.index_of(&curve.control).is_none()) {
            Some(curve) => Err(AnimError(format!(
                "face clip \"{}\" keys the control \"{}\", which face file \"{}\" does not have",
                self.file,
                curve.control,
                face.file()
            ))),
            None => Ok(()),
        }
    }

    /// Each control the clip keys moved from its value in `values` toward the clip's value at
    /// `time` by `weight` (0 leaves it, 1 replaces it), found by name in `face` (a binary
    /// search, no allocation), so it lays on whichever face a figure has now; a control the clip
    /// does not key is left as it is, and one `face` lacks (`check` refuses it before a play) is
    /// passed over. `weight` is held within 0..1.
    pub fn lay(&self, face: &BoundFace, time: f32, weight: f32, values: &mut FaceValues) {
        let weight = if weight.is_nan() {
            0.0
        } else {
            weight.clamp(0.0, 1.0)
        };
        for curve in &self.curves {
            let Some(slot) = face.index_of(&curve.control) else {
                continue;
            };
            let under = values.values().get(slot).copied().unwrap_or(0.0);
            face.set_at(values, slot, under + (curve.sample(time) - under) * weight);
        }
    }
}

/// The face clip in a glb's bytes, `file` naming it in every refusal (the file header).
pub fn read_face_clip(file: &str, bytes: &[u8]) -> Result<FaceClip, AnimError> {
    let refuse = |why: String| AnimError(format!("face clip \"{file}\": {why}"));
    let gltf = parse_glb(bytes).map_err(|e| refuse(e.0))?;
    let buffers = glb_buffers(&gltf).map_err(|e| refuse(e.0))?;
    let document = &gltf.document;
    let animations: Vec<gltf::Animation> = document.animations().collect();
    let [animation] = animations.as_slice() else {
        return Err(refuse(format!(
            "holds {} animations: a face clip file holds one",
            animations.len()
        )));
    };
    let mut curves: Vec<FaceCurve> = Vec::new();
    let (mut earliest, mut latest) = (f32::INFINITY, f32::NEG_INFINITY);
    for channel in animation.channels() {
        check_target(document, animation, &channel).map_err(|e| refuse(e.0))?;
        let node = channel.target().node();
        let at = node_label(&node);
        if channel.target().property() != Property::MorphTargetWeights {
            return Err(refuse(format!(
                "{at}: a channel keys its {:?}, where a face clip keys only morph weights",
                channel.target().property()
            )));
        }
        let names = target_names(&node).map_err(|why| refuse(format!("{at}: {why}")))?;
        let (times, values) =
            read_weights(&at, &channel, names.len(), &buffers).map_err(|e| refuse(e.0))?;
        for &time in &times {
            earliest = earliest.min(time);
            latest = latest.max(time);
        }
        let cubic = channel.sampler().interpolation() == FileInterpolation::CubicSpline;
        let width = if cubic { 3 * names.len() } else { names.len() };
        for (target, control) in names.iter().enumerate() {
            if curves.iter().any(|curve| &curve.control == control) {
                return Err(refuse(format!(
                    "{at}: the control \"{control}\" is keyed twice: one control, one curve"
                )));
            }
            let value_of = |key: usize, part: usize| values[key * width + part];
            let mut held = Vec::with_capacity(times.len());
            for (key, time) in times.iter().enumerate() {
                let value = value_of(key, if cubic { names.len() + target } else { target });
                if !(value.is_finite() && (0.0..=1.0).contains(&value)) {
                    return Err(refuse(format!(
                        "{at}: the control \"{control}\" is {value} at {time} seconds, where a \
                         control is from 0 to 1"
                    )));
                }
                held.push(value);
            }
            let keys = match channel.sampler().interpolation() {
                FileInterpolation::Step => CurveKeys::Step(held),
                FileInterpolation::Linear => CurveKeys::Linear(held),
                FileInterpolation::CubicSpline => {
                    let mut keys = Vec::with_capacity(times.len());
                    for (key, &value) in held.iter().enumerate() {
                        let tangent_in = value_of(key, target);
                        let tangent_out = value_of(key, 2 * names.len() + target);
                        if !(tangent_in.is_finite() && tangent_out.is_finite()) {
                            return Err(refuse(format!(
                                "{at}: the control \"{control}\" has a tangent that is not a \
                                 finite number at {} seconds",
                                times[key]
                            )));
                        }
                        keys.push([tangent_in, value, tangent_out]);
                    }
                    CurveKeys::Cubic(keys)
                }
            };
            curves.push(FaceCurve {
                control: control.clone(),
                times: times.clone(),
                keys,
            });
        }
    }
    if !earliest.is_finite() {
        return Err(refuse(
            "has no keys: a face clip keys at least one control".to_string(),
        ));
    }
    if earliest != 0.0 {
        return Err(refuse(format!(
            "starts at {earliest} seconds: export it starting at zero, where a clip begins"
        )));
    }
    if latest == earliest {
        return Err(refuse(format!(
            "has every key at {latest} seconds, so no time passes in it"
        )));
    }
    Ok(FaceClip {
        file: file.to_string(),
        duration: latest,
        curves,
    })
}

/// The controls a node's mesh names its morph targets by, from the mesh's
/// `extras.targetNames`, checked one name to a target, every name given.
fn target_names(node: &gltf::Node) -> Result<Vec<String>, String> {
    let Some(mesh) = node.mesh() else {
        return Err("has no mesh, so its weights name no controls".to_string());
    };
    let targets = mesh
        .primitives()
        .next()
        .map_or(0, |primitive| primitive.morph_targets().len());
    let extras = mesh.extras().as_ref().ok_or_else(|| {
        "its mesh has no extras.targetNames, which name the controls its weights key".to_string()
    })?;
    let fields: gltf::json::Value = gltf::json::deserialize::from_str(extras.get())
        .map_err(|e| format!("its mesh's extras do not read: {e}"))?;
    let Some(listed) = fields.get("targetNames").and_then(|names| names.as_array()) else {
        return Err(
            "its mesh has no extras.targetNames, which name the controls its weights key"
                .to_string(),
        );
    };
    if listed.len() != targets {
        return Err(format!(
            "its mesh names {} morph targets in extras.targetNames but has {targets}",
            listed.len()
        ));
    }
    let mut names = Vec::with_capacity(listed.len());
    for (index, name) in listed.iter().enumerate() {
        match name.as_str() {
            Some(name) if !name.is_empty() => names.push(name.to_string()),
            _ => {
                return Err(format!(
                    "its mesh's morph target {index} has no name, so it names no control"
                ))
            }
        }
    }
    Ok(names)
}

/// A weights channel's key times and every key's outputs as floats, the accessors checked
/// first: the times single floats, finite, at least one; the outputs single floats or
/// normalised integers, the key times' count times `targets` (times three for CUBICSPLINE).
fn read_weights(
    at: &str,
    channel: &gltf::animation::Channel,
    targets: usize,
    buffers: &[&[u8]],
) -> Result<(Vec<f32>, Vec<f32>), AnimError> {
    let input = channel.sampler().input();
    let times_expect = Expect {
        dimensions: Dimensions::Scalar,
        types: &[DataType::F32],
        integers: Integers::Normalised,
        count: None,
    };
    check_accessor(&input, &format!("{at}: key times"), &times_expect, buffers)?;
    let per_key = match channel.sampler().interpolation() {
        FileInterpolation::CubicSpline => 3 * targets,
        _ => targets,
    };
    let values_expect = Expect {
        dimensions: Dimensions::Scalar,
        types: &[
            DataType::F32,
            DataType::I8,
            DataType::U8,
            DataType::I16,
            DataType::U16,
        ],
        integers: Integers::Normalised,
        count: Some(input.count() * per_key),
    };
    check_accessor(
        &channel.sampler().output(),
        &format!("{at}: key values"),
        &values_expect,
        buffers,
    )?;
    let reader = channel.reader(|buffer| buffers.get(buffer.index()).copied());
    let times: Vec<f32> = reader
        .read_inputs()
        .ok_or_else(|| AnimError(format!("{at}: key times cannot be read")))?
        .collect();
    if let Some(time) = times.iter().find(|time| !time.is_finite()) {
        return Err(AnimError(format!(
            "{at}: a key at {time} seconds, which is not a finite number"
        )));
    }
    if let Some(pair) = times.windows(2).find(|pair| pair[1] <= pair[0]) {
        return Err(AnimError(format!(
            "{at}: a key at {} seconds follows one at {}: key times rise, each later than the last",
            pair[1], pair[0]
        )));
    }
    let Some(ReadOutputs::MorphTargetWeights(weights)) = reader.read_outputs() else {
        return Err(AnimError(format!("{at}: key values cannot be read")));
    };
    Ok((times, weights.into_f32().collect()))
}
