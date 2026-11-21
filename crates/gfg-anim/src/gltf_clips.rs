//! A file's animations read as clips (`gltf_read.rs` binds them to the rig's skeleton when
//! there is one). Each channel becomes one part of the track of the bone its node names; a clip
//! lasts until its latest key. An animation may state the ground a cycle of it travels in its
//! extras, `{"travel": metres}` (`stated_travel`, the rig's `travel`), and its named moments,
//! `{"events": {"hit": seconds}}` (`stated_events`, the rig's `events`), each within the clip,
//! and the handle a grip clip closes round, `{"handle": {...}}` (`gltf_handle.rs`, the rig's
//! `handles`).
//!
//! What it refuses, naming the animation and the node: a channel whose target node is past the
//! end of the node list or whose part is unknown (checked in the file's JSON, before the glTF
//! crate follows it), an animation with no name or a repeated name, CUBICSPLINE keys (export
//! it sampled), morph weights (not read yet), a node with no name, two channels for one part of
//! one node, key times or values whose accessors are not as
//! `read_keys` says, a key time that is not finite, an animation with no keys, one whose earliest
//! key is not at zero (export it starting at zero) and one with every key at one time, so no time
//! passes. In a skinned file a channel may move only the skin's joints: not the armature above
//! the root joint, whose frame the skeleton's root carries, nor any other node.

use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation as FileInterpolation, Property};
use gltf::json::validation::Checked;

use crate::clip::{Channel, Clip, Interpolation, Track};
use crate::error::AnimError;
use crate::gltf_read::{check_accessor, node_label, Expect, Integers};
use crate::gltf_skin::SkinLayout;

/// Each named animation's extras, a JSON object, where it has any: refuses extras that do not
/// read or are not an object, naming the animation.
pub(crate) fn extras_of(
    document: &gltf::Document,
) -> Result<Vec<(String, gltf::json::Value)>, AnimError> {
    let mut out = Vec::new();
    for animation in document.animations() {
        let (Some(name), Some(raw)) = (animation.name(), animation.extras()) else {
            continue;
        };
        let value: gltf::json::Value = gltf::json::deserialize::from_str(raw.get())
            .map_err(|e| AnimError(format!("animation \"{name}\": its extras do not read: {e}")))?;
        if !value.is_object() {
            return Err(AnimError(format!(
                "animation \"{name}\": its extras are {value}, not an object"
            )));
        }
        out.push((name.to_string(), value));
    }
    Ok(out)
}

/// The ground a cycle of each animation passes under the figure, by name, where the file states
/// it: the animation's extras `{"travel": metres}`. An animation with no extras, or extras
/// without `travel`, states none. Refuses extras that are not a JSON object and a travel that is
/// not a finite number above zero, naming the animation.
pub(crate) fn stated_travel(document: &gltf::Document) -> Result<BTreeMap<String, f32>, AnimError> {
    let mut out = BTreeMap::new();
    for (name, fields) in extras_of(document)? {
        let Some(travel) = fields.get("travel") else {
            continue;
        };
        match travel.as_f64() {
            Some(metres) if metres.is_finite() && metres > 0.0 => {
                out.insert(name, metres as f32);
            }
            _ => {
                return Err(AnimError(format!(
                    "animation \"{name}\" states its travel as {travel}: a cycle's travel is \
                     metres, a number above zero"
                )))
            }
        }
    }
    Ok(out)
}

/// The named moments of each animation, by clip name and then event name, in seconds from the
/// clip's start, where the file states them: the animation's extras `{"events": {"hit": 0.4}}`.
/// The names are free (the game reads the ones it knows, such as `hit`). Refuses, naming the
/// animation and the event, `events` that is not an object and a time that is not a finite
/// number within `clips`' clip of that name (0 to its duration).
pub(crate) fn stated_events(
    document: &gltf::Document,
    clips: &[Clip],
) -> Result<BTreeMap<String, BTreeMap<String, f32>>, AnimError> {
    let mut out = BTreeMap::new();
    for (name, fields) in extras_of(document)? {
        let Some(events) = fields.get("events") else {
            continue;
        };
        let Some(events) = events.as_object() else {
            return Err(AnimError(format!(
                "animation \"{name}\" states its events as {events}: events are an object of \
                 names to seconds from the clip's start"
            )));
        };
        let duration = clips
            .iter()
            .find(|clip| clip.name == name)
            .map_or(0.0, |clip| clip.duration);
        let mut times = BTreeMap::new();
        for (event, at) in events {
            match at.as_f64() {
                Some(seconds)
                    if seconds.is_finite() && (0.0..=f64::from(duration)).contains(&seconds) =>
                {
                    times.insert(event.clone(), seconds as f32);
                }
                _ => {
                    return Err(AnimError(format!(
                        "animation \"{name}\" puts its event \"{event}\" at {at}: an event's \
                         time is seconds from the clip's start, within its {duration} seconds"
                    )))
                }
            }
        }
        out.insert(name, times);
    }
    Ok(out)
}

/// Every animation as a clip, under the skin's rules when there is one.
pub(crate) fn clips_of(
    document: &gltf::Document,
    buffers: &[&[u8]],
    skin: Option<&SkinLayout>,
) -> Result<Vec<Clip>, AnimError> {
    let mut clips: Vec<Clip> = Vec::new();
    for animation in document.animations() {
        let Some(name) = animation.name() else {
            return Err(AnimError(format!(
                "animation {} has no name: a clip is found by its name",
                animation.index()
            )));
        };
        if clips.iter().any(|clip| clip.name == name) {
            return Err(AnimError(format!(
                "two animations are named \"{name}\": a clip is found by its name, so each name \
                 must be unique"
            )));
        }
        let mut tracks: Vec<Track> = Vec::new();
        // Key times are checked finite as they are read, so these end finite once any is.
        let (mut earliest, mut latest) = (f32::INFINITY, f32::NEG_INFINITY);
        for channel in animation.channels() {
            check_target(document, &animation, &channel)?;
            let node = channel.target().node();
            let at = format!("animation \"{name}\", {}", node_label(&node));
            if channel.target().property() == Property::MorphTargetWeights {
                return Err(AnimError(format!(
                    "{at}: keys morph weights, which are not read yet"
                )));
            }
            let interpolation = match channel.sampler().interpolation() {
                FileInterpolation::Step => Interpolation::Step,
                FileInterpolation::Linear => Interpolation::Linear,
                FileInterpolation::CubicSpline => {
                    return Err(AnimError(format!(
                        "{at}: keys use CUBICSPLINE interpolation, which is not read: export it \
                         sampled (a linear key at every frame)"
                    )))
                }
            };
            if let Some(skin) = skin {
                check_moves_a_joint(&at, &node, skin)?;
            }
            let bone = node.name().ok_or_else(|| {
                AnimError(format!(
                    "{at}: a clip finds its bones by name, so the node needs one"
                ))
            })?;
            let (times, outputs) = read_keys(&at, &channel, buffers)?;
            for &time in &times {
                earliest = earliest.min(time);
                latest = latest.max(time);
            }
            let track = track_for(&mut tracks, bone);
            let twice = |part: &str| {
                AnimError(format!(
                    "{at}: two channels key its {part}: one part, one channel"
                ))
            };
            match outputs {
                ReadOutputs::Translations(values) => {
                    if track.translation.is_some() {
                        return Err(twice("translation"));
                    }
                    let values = values.map(Vec3::from_array).collect();
                    track.translation = Some(Channel {
                        times,
                        values,
                        interpolation,
                    });
                }
                ReadOutputs::Rotations(values) => {
                    if track.rotation.is_some() {
                        return Err(twice("rotation"));
                    }
                    let values = values.into_f32().map(Quat::from_array).collect();
                    track.rotation = Some(Channel {
                        times,
                        values,
                        interpolation,
                    });
                }
                ReadOutputs::Scales(values) => {
                    if track.scale.is_some() {
                        return Err(twice("scale"));
                    }
                    let values = values.map(Vec3::from_array).collect();
                    track.scale = Some(Channel {
                        times,
                        values,
                        interpolation,
                    });
                }
                ReadOutputs::MorphTargetWeights(_) => {
                    return Err(AnimError(format!(
                        "{at}: keys morph weights, which are not read yet"
                    )))
                }
            }
        }
        if !earliest.is_finite() {
            return Err(AnimError(format!(
                "animation \"{name}\" has no keys: a clip moves at least one bone"
            )));
        }
        if earliest != 0.0 {
            return Err(AnimError(format!(
                "animation \"{name}\" starts at {earliest} seconds: export it starting at zero, \
                 where a clip begins"
            )));
        }
        if latest == earliest {
            return Err(AnimError(format!(
                "animation \"{name}\" has every key at {latest} seconds, so no time passes in it"
            )));
        }
        clips.push(Clip {
            name: name.to_string(),
            duration: latest,
            tracks,
        });
    }
    Ok(clips)
}

/// A channel's key times and values, its accessors checked first (`check_accessor`): the times
/// single floats, finite, at least one; the values as many, three floats for a translation or a
/// scale, four floats or normalised integers for a rotation.
fn read_keys<'a, 's>(
    at: &str,
    channel: &gltf::animation::Channel<'a>,
    buffers: &'s [&'s [u8]],
) -> Result<(Vec<f32>, ReadOutputs<'s>), AnimError> {
    let input = channel.sampler().input();
    let times = Expect {
        dimensions: Dimensions::Scalar,
        types: &[DataType::F32],
        integers: Integers::Normalised,
        count: None,
    };
    check_accessor(&input, &format!("{at}: key times"), &times, buffers)?;
    let values = match channel.target().property() {
        Property::Rotation => Expect {
            dimensions: Dimensions::Vec4,
            types: &[
                DataType::F32,
                DataType::I8,
                DataType::U8,
                DataType::I16,
                DataType::U16,
            ],
            integers: Integers::Normalised,
            count: Some(input.count()),
        },
        Property::Translation | Property::Scale => Expect {
            dimensions: Dimensions::Vec3,
            types: &[DataType::F32],
            integers: Integers::Normalised,
            count: Some(input.count()),
        },
        Property::MorphTargetWeights => {
            return Err(AnimError(format!(
                "{at}: keys morph weights, which are not read yet"
            )))
        }
    };
    check_accessor(
        &channel.sampler().output(),
        &format!("{at}: key values"),
        &values,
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
    let outputs = reader
        .read_outputs()
        .ok_or_else(|| AnimError(format!("{at}: key values cannot be read")))?;
    Ok((times, outputs))
}

/// Refuses a channel whose target the glTF crate would follow blind: it never validates a
/// channel's target, and panics on a node index past the end or a part it does not know. Read
/// from the file's JSON, so nothing is followed before it is checked.
pub(crate) fn check_target(
    document: &gltf::Document,
    animation: &gltf::Animation,
    channel: &gltf::animation::Channel,
) -> Result<(), AnimError> {
    let named = animation.name().unwrap_or("with no name");
    let at = format!("animation \"{named}\", channel {}", channel.index());
    let missing = || AnimError(format!("{at} cannot be found in the file"));
    let raw_animation = document
        .as_json()
        .animations
        .get(animation.index())
        .ok_or_else(missing)?;
    let raw = raw_animation
        .channels
        .get(channel.index())
        .ok_or_else(missing)?;
    let samplers = raw_animation.samplers.len();
    let nodes = document.nodes().len();
    if raw.target.node.value() >= nodes {
        return Err(AnimError(format!(
            "{at} moves node {}, but the file has {nodes}",
            raw.target.node.value()
        )));
    }
    if raw.target.path == Checked::Invalid {
        return Err(AnimError(format!(
            "{at} keys a part that is none of translation, rotation, scale and weights"
        )));
    }
    if raw.sampler.value() >= samplers {
        return Err(AnimError(format!(
            "{at} names sampler {}, but the animation has {samplers}",
            raw.sampler.value()
        )));
    }
    Ok(())
}

/// Refuses a channel in a skinned file that moves anything but one of the skin's joints.
fn check_moves_a_joint(at: &str, node: &gltf::Node, skin: &SkinLayout) -> Result<(), AnimError> {
    if skin.joint_nodes.contains(&node.index()) {
        return Ok(());
    }
    if skin
        .armature
        .iter()
        .any(|above| above.index() == node.index())
    {
        return Err(AnimError(format!(
            "{at}: the node holds the root joint of {}, and the frame above the root joint \
             never moves: key the root joint instead",
            skin.label
        )));
    }
    Err(AnimError(format!(
        "{at}: the node is not a joint of {}, and in a skinned file an animation moves only \
         joints",
        skin.label
    )))
}

/// The track of `bone`, made empty if the clip has none yet.
fn track_for<'t>(tracks: &'t mut Vec<Track>, bone: &str) -> &'t mut Track {
    let index = match tracks.iter().position(|track| track.joint == bone) {
        Some(index) => index,
        None => {
            tracks.push(Track {
                joint: bone.to_string(),
                translation: None,
                rotation: None,
                scale: None,
            });
            tracks.len() - 1
        }
    };
    &mut tracks[index]
}
