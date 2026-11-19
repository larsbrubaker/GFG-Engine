//! A bound clip's byte form (`crate::kept`): its name, duration and tracks, each track's bone by
//! index. The skeleton it was bound to is not written: a clip is read back against that
//! skeleton (`BoundClip::read_kept`), which gives it its rest placements, its far tier and its
//! skeleton's name, and reading makes every check `Clip::bind` makes, so sampling a kept clip
//! cannot fail either. A rotation key is kept as bound, at unit length; reading refuses one
//! whose length is not 1 within `KEPT_UNIT_TOLERANCE` and keeps its bits as written.

use glam::{Quat, Vec3};

use super::{
    bind_channel, even_scale, finite_vec3, track_keys, unit_quat, BoundClip, BoundTrack, Channel,
    Interpolation,
};
use crate::error::AnimError;
use crate::kept::{KeptReader, KeptWriter};
use crate::skeleton::kept::KEPT_UNIT_TOLERANCE;
use crate::skeleton::Skeleton;

/// The fewest bytes one kept track takes: its bone and three absent channels' tags.
const LEAST_TRACK_BYTES: usize = 8 + 3;

impl BoundClip {
    /// Appends this clip's byte form to `out` (see the file header).
    pub fn write_kept(&self, out: &mut KeptWriter) {
        let BoundClip {
            name,
            duration,
            skeleton: _,
            far_len: _,
            rest: _,
            tracks,
        } = self;
        out.str(name);
        out.f32(*duration);
        out.count(tracks.len());
        for track in tracks {
            let BoundTrack {
                joint,
                translation,
                rotation,
                scale,
            } = track;
            out.count(*joint);
            write_channel(out, translation.as_ref(), |out, v| out.vec3(v));
            write_channel(out, rotation.as_ref(), |out, v| out.quat(v));
            write_channel(out, scale.as_ref(), |out, v| out.vec3(v));
        }
    }

    /// A clip read back from its byte form as bound to `skeleton`, refused as `Clip::bind`
    /// refuses a clip (naming the clip and the bone) and for a bone past the skeleton's.
    pub fn read_kept(input: &mut KeptReader, skeleton: &Skeleton) -> Result<BoundClip, AnimError> {
        let name = input.string()?;
        let duration = input.f32()?;
        if !duration.is_finite() || duration < 0.0 {
            return Err(input.bad(format!("clip \"{name}\" lasts {duration} seconds")));
        }
        let count = input.count(LEAST_TRACK_BYTES)?;
        let mut tracks: Vec<BoundTrack> = Vec::with_capacity(count);
        for _ in 0..count {
            let joint = input.index()?;
            let Some(bone) = skeleton.joints().get(joint).map(|j| j.name.clone()) else {
                return Err(input.bad(format!(
                    "clip \"{name}\" moves bone {joint}, past skeleton \"{}\"'s {}",
                    skeleton.name(),
                    skeleton.len()
                )));
            };
            if tracks.iter().any(|bound| bound.joint == joint) {
                return Err(input.bad(format!("clip \"{name}\" has two tracks for \"{bone}\"")));
            }
            let in_part = |part: &str, why: String| {
                AnimError(format!(
                    "kept clip \"{name}\", bone \"{bone}\", {part}: {why}"
                ))
            };
            let translation = read_channel(input, |input| input.vec3())?;
            let rotation = read_channel(input, |input| input.quat())?;
            let scale = read_channel(input, |input| input.vec3())?;
            tracks.push(BoundTrack {
                joint,
                translation: bind_channel(translation.as_ref(), duration, finite_vec3)
                    .map_err(|why| in_part("translation", why))?,
                rotation: bind_channel(rotation.as_ref(), duration, kept_unit_quat)
                    .map_err(|why| in_part("rotation", why))?,
                scale: bind_channel(scale.as_ref(), duration, even_scale)
                    .map_err(|why| in_part("scale", why))?,
            });
        }
        let extents = skeleton.extents(track_keys(&tracks), Vec3::ZERO);
        if let Some((bone, why)) = skeleton.skin_out_of_reach(&extents) {
            return Err(AnimError(format!(
                "kept clip \"{name}\", bone \"{bone}\": {why}, past what the renderer's numbers \
                 hold"
            )));
        }
        Ok(BoundClip {
            name,
            duration,
            skeleton: skeleton.name().to_string(),
            far_len: skeleton.far_len(),
            rest: skeleton.rest_pose().locals,
            tracks,
        })
    }
}

/// A kept rotation key as written, when `Clip::bind`'s check would pass it and it is already at
/// unit length (see the file header).
fn kept_unit_quat(value: Quat) -> Result<Quat, String> {
    let unit = unit_quat(value)?;
    if (value.length() - 1.0).abs() > KEPT_UNIT_TOLERANCE {
        return Err(format!(
            "holds {value}, not of unit length as bound ({unit})"
        ));
    }
    Ok(value)
}

fn write_channel<T: Copy>(
    out: &mut KeptWriter,
    channel: Option<&Channel<T>>,
    value: fn(&mut KeptWriter, T),
) {
    let Some(Channel {
        times,
        values,
        interpolation,
    }) = channel
    else {
        out.u8(0);
        return;
    };
    out.u8(match interpolation {
        Interpolation::Step => 1,
        Interpolation::Linear => 2,
    });
    out.count(times.len());
    out.f32s(times);
    out.count(values.len());
    for &v in values {
        value(out, v);
    }
}

fn read_channel<T>(
    input: &mut KeptReader,
    value: fn(&mut KeptReader) -> Result<T, AnimError>,
) -> Result<Option<Channel<T>>, AnimError> {
    let interpolation = match input.u8()? {
        0 => return Ok(None),
        1 => Interpolation::Step,
        2 => Interpolation::Linear,
        tag => return Err(input.bad(format!("a channel tagged {tag}"))),
    };
    let count = input.count(4)?;
    let mut times = Vec::with_capacity(count);
    for _ in 0..count {
        times.push(input.f32()?);
    }
    // A vector or a rotation is at least three floats.
    let count = input.count(12)?;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        values.push(value(input)?);
    }
    Ok(Some(Channel {
        times,
        values,
        interpolation,
    }))
}
