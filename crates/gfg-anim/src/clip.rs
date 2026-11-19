//! A clip: how some bones move over time. A `Clip` names its bones (`Track::joint`), so one
//! clip can play on any skeleton with those bones; `Clip::bind` resolves the names against one
//! `Skeleton` (`skeleton.rs`) and checks every channel's keys, and the `BoundClip` it gives
//! samples into a `Pose` (`pose.rs`) by index, with nothing left to fail. Between two keys a
//! channel blends with the same helpers a pose blend uses. A clip samples every bone
//! (`BoundClip::sample`) or the far tier alone (`BoundClip::sample_bones`), each far bone by the
//! same operations either way, so a far pose is the whole pose's prefix bit for bit.

use glam::{Quat, Vec3};

use crate::error::AnimError;
use crate::pose::{lerp_vec3, nlerp_quat, Pose};
use crate::skeleton::{check_tier, scale_problem, Skeleton, Transform};

mod kept;

/// How a channel moves between two keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Interpolation {
    /// It holds each key's value until the next key's time.
    Step,
    /// It blends from each key's value to the next's.
    Linear,
}

/// Keyed values of one part of a bone's placement: `values[i]` at `times[i]` seconds. Checked
/// when its clip is bound: as many values as times, at least one key, times finite and never
/// going back, none later than the clip's duration, values finite, a rotation of a length that
/// is neither zero nor too large to measure (it is bound at unit length), and a scale neither
/// negative nor uneven between axes.
#[derive(Clone, PartialEq, Debug)]
pub struct Channel<T> {
    pub times: Vec<f32>,
    pub values: Vec<T>,
    pub interpolation: Interpolation,
}

/// What one bone does in a clip. A part with no channel stays at the bone's rest.
#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub joint: String,
    pub translation: Option<Channel<Vec3>>,
    pub rotation: Option<Channel<Quat>>,
    pub scale: Option<Channel<Vec3>>,
}

/// A named motion `duration` seconds long, made of one track per bone it moves.
#[derive(Clone, PartialEq, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

impl Clip {
    /// This clip resolved against `skeleton`. Refuses, naming the clip and the bone, a track for
    /// a bone the skeleton lacks, two tracks for one bone, a channel whose keys are not as
    /// `Channel` says (a key value that is not a finite number, a rotation key with no usable
    /// length, a scale key that is negative or uneven between axes, a key later than the clip's
    /// end), a duration that is negative or not a number, and keys large enough that a skin
    /// matrix could pass what an `f32` holds (`Skeleton::skin_out_of_reach`). Rotation keys are
    /// bound at unit length.
    pub fn bind(&self, skeleton: &Skeleton) -> Result<BoundClip, AnimError> {
        let clip = &self.name;
        if !self.duration.is_finite() || self.duration < 0.0 {
            return Err(AnimError(format!(
                "clip \"{clip}\" lasts {} seconds: a duration is a number of seconds, zero or more",
                self.duration
            )));
        }
        let mut tracks: Vec<BoundTrack> = Vec::with_capacity(self.tracks.len());
        for track in &self.tracks {
            let bone = &track.joint;
            let joint = skeleton.joint_index(bone).ok_or_else(|| {
                AnimError(format!(
                    "clip \"{clip}\" moves bone \"{bone}\", which skeleton \"{}\" does not have",
                    skeleton.name()
                ))
            })?;
            if tracks.iter().any(|bound| bound.joint == joint) {
                return Err(AnimError(format!(
                    "clip \"{clip}\" has two tracks for bone \"{bone}\": one bone, one track"
                )));
            }
            let in_part = |part: &'static str| {
                move |why: String| {
                    AnimError(format!("clip \"{clip}\", bone \"{bone}\", {part}: {why}"))
                }
            };
            tracks.push(BoundTrack {
                joint,
                translation: bind_channel(track.translation.as_ref(), self.duration, finite_vec3)
                    .map_err(in_part("translation"))?,
                rotation: bind_channel(track.rotation.as_ref(), self.duration, unit_quat)
                    .map_err(in_part("rotation"))?,
                scale: bind_channel(track.scale.as_ref(), self.duration, even_scale)
                    .map_err(in_part("scale"))?,
            });
        }
        let rest = skeleton.rest_pose().locals;
        // The farthest each bone's placement reaches anywhere in the clip (`Skeleton::extents`).
        let extents = skeleton.extents(track_keys(&tracks), Vec3::ZERO);
        if let Some((bone, why)) = skeleton.skin_out_of_reach(&extents) {
            return Err(AnimError(format!(
                "clip \"{clip}\", bone \"{bone}\": in this clip {why}, past what the renderer's \
                 numbers hold: a key is out of all proportion"
            )));
        }
        Ok(BoundClip {
            name: self.name.clone(),
            duration: self.duration,
            skeleton: skeleton.name().to_string(),
            far_len: skeleton.far_len(),
            rest,
            tracks,
        })
    }
}

/// A copy of `channel` with its keys checked and each value passed through `value`, which
/// refuses a value that cannot be sampled or puts it in the form sampling needs. Nothing when
/// there is no channel.
fn bind_channel<T: Copy>(
    channel: Option<&Channel<T>>,
    duration: f32,
    value: fn(T) -> Result<T, String>,
) -> Result<Option<Channel<T>>, String> {
    let Some(channel) = channel else {
        return Ok(None);
    };
    check_keys(&channel.times, channel.values.len(), duration)?;
    let values = channel
        .values
        .iter()
        .enumerate()
        .map(|(index, &v)| value(v).map_err(|why| format!("key {index} {why}")))
        .collect::<Result<Vec<T>, String>>()?;
    Ok(Some(Channel {
        times: channel.times.clone(),
        values,
        interpolation: channel.interpolation,
    }))
}

/// A translation or scale key as it is, when every part of it is a finite number.
fn finite_vec3(value: Vec3) -> Result<Vec3, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("holds {value}, which is not a finite number"))
    }
}

/// A scale key as it is, when it is finite, not negative and the same along every axis (within
/// `UNIFORM_SCALE_TOLERANCE`), the rule a bone's rest scale keeps too: placements then compose
/// without shear.
fn even_scale(value: Vec3) -> Result<Vec3, String> {
    let value = finite_vec3(value)?;
    match scale_problem(value) {
        None => Ok(value),
        Some(why) => Err(format!("holds the {why}")),
    }
}

/// A rotation key at unit length, so a held key (a step channel, a single key, the ends of a
/// one-shot) reaches the bone's matrix as a pure turn, never a turn mixed with a stretch.
/// Refuses one that is not finite, one that has no length and so is no turn at all, and one
/// whose components are finite but whose length is too large for an `f32` to hold.
fn unit_quat(value: Quat) -> Result<Quat, String> {
    if !value.is_finite() {
        return Err(format!("holds {value}, which is not a finite number"));
    }
    let length = value.length();
    if length.is_infinite() {
        // Every component is finite but the sum of their squares is not: no direction can be
        // read from it in this precision.
        Err(format!(
            "holds {value}, whose length is too large to measure, so no rotation can be read \
             from it"
        ))
    } else if length > 0.0 {
        Ok(value / length)
    } else {
        Err(format!(
            "holds {value}, which has no length and so is no rotation"
        ))
    }
}

/// Why a channel's keys cannot be sampled within a clip `duration` seconds long, or nothing
/// when they can.
fn check_keys(times: &[f32], values: usize, duration: f32) -> Result<(), String> {
    if times.len() != values {
        return Err(format!("{} key times but {values} values", times.len()));
    }
    if times.is_empty() {
        return Err("no keys".to_string());
    }
    if let Some(time) = times.iter().find(|time| !time.is_finite()) {
        return Err(format!("a key at {time} seconds"));
    }
    if let Some(pair) = times.windows(2).find(|pair| pair[1] < pair[0]) {
        return Err(format!(
            "a key at {} seconds follows one at {}: key times never go back",
            pair[1], pair[0]
        ));
    }
    // Times never go back, so the last key is the latest.
    if let Some(last) = times.last().filter(|&&last| last > duration) {
        return Err(format!(
            "a key at {last} seconds, after the clip's end at {duration}: a clip lasts at least \
             until its latest key"
        ));
    }
    Ok(())
}

/// Each of `tracks`' bones (by index) with its translation keys and its scale keys, empty for a
/// part it leaves at rest.
fn track_keys(tracks: &[BoundTrack]) -> impl Iterator<Item = (usize, &[Vec3], &[Vec3])> {
    fn values(channel: &Option<Channel<Vec3>>) -> &[Vec3] {
        channel.as_ref().map_or(&[][..], |c| &c.values[..])
    }
    (tracks.iter()).map(|track| {
        (
            track.joint,
            values(&track.translation),
            values(&track.scale),
        )
    })
}

/// One track with its bone found.
#[derive(Clone, PartialEq, Debug)]
struct BoundTrack {
    joint: usize,
    translation: Option<Channel<Vec3>>,
    rotation: Option<Channel<Quat>>,
    scale: Option<Channel<Vec3>>,
}

/// A clip bound to one skeleton (`Clip::bind`): sampling it cannot fail.
#[derive(Clone, PartialEq, Debug)]
pub struct BoundClip {
    name: String,
    duration: f32,
    /// The name of the skeleton it was bound to, for a refusal.
    skeleton: String,
    /// How many of that skeleton's bones are its far tier (`Skeleton::far_len`).
    far_len: usize,
    /// The skeleton's rest placements, which every bone and part with no channel keeps.
    rest: Vec<Transform>,
    tracks: Vec<BoundTrack>,
}

impl BoundClip {
    /// The clip's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How long the clip lasts, in seconds.
    pub fn duration(&self) -> f32 {
        self.duration
    }

    /// How many bones the clip moves: one track each, since `Clip::bind` refuses two for a bone.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// The times the clip is keyed at, every channel's together, ascending with no repeats, the
    /// clip's end left out when its start is keyed too (a loop's last key is its first again):
    /// what a contact sheet counts as the clip's own frames.
    pub fn key_times(&self) -> Vec<f32> {
        let mut times: Vec<f32> = (self.tracks.iter())
            .flat_map(|track| {
                let t = track.translation.as_ref().map(|c| &c.times[..]);
                let r = track.rotation.as_ref().map(|c| &c.times[..]);
                let s = track.scale.as_ref().map(|c| &c.times[..]);
                [t, r, s].into_iter().flatten().flatten().copied()
            })
            .collect();
        times.sort_by(f32::total_cmp);
        times.dedup();
        if times.len() > 1 && times.first() == Some(&0.0) && times.last() == Some(&self.duration) {
            times.pop();
        }
        times
    }

    /// Each track's bone (by index) with its translation keys and its scale keys, empty for a
    /// part it leaves at rest: everything a sample of this clip can place that bone at
    /// (`reach.rs`).
    pub(crate) fn keys(&self) -> impl Iterator<Item = (usize, &[Vec3], &[Vec3])> {
        track_keys(&self.tracks)
    }

    /// The pose at `time` seconds into `out`, one placement per bone of the skeleton it was
    /// bound to. A looping clip wraps `time` into its duration (a negative time counts back from
    /// the end); a one-shot holds its first placement before the start and its last after the
    /// end, infinities included. A time that is not a number samples the start, and so does an
    /// infinite time on a loop, where no point in the cycle is more right than another.
    pub fn sample(&self, time: f32, looping: bool, out: &mut Pose) {
        self.fill(time, looping, self.rest.len(), out);
    }

    /// The pose at `time` seconds, as `sample` gives it, of only the first `bones` bones of the
    /// skeleton the clip was bound to: `bones` is that skeleton's far tier (`Skeleton::far_len`),
    /// for a figure seen from afar, or every bone (`Skeleton::len`). The clip's tracks for bones
    /// past them are skipped, and every bone sampled is placed exactly as `sample` places it.
    /// Refuses any other count, naming the clip, the skeleton and both tiers' lengths.
    pub fn sample_bones(
        &self,
        time: f32,
        looping: bool,
        bones: usize,
        out: &mut Pose,
    ) -> Result<(), AnimError> {
        let what = || format!("sampling clip \"{}\" into a pose", self.name);
        check_tier(&self.skeleton, what, bones, self.far_len, self.rest.len())?;
        self.fill(time, looping, bones, out);
        Ok(())
    }

    /// The pose at `time` of the first `bones` bones into `out`, `bones` no more than the
    /// skeleton has (the callers check it).
    fn fill(&self, time: f32, looping: bool, bones: usize, out: &mut Pose) {
        let time = if time.is_nan() || self.duration <= 0.0 {
            0.0
        } else if !looping {
            time.clamp(0.0, self.duration)
        } else if time.is_finite() {
            time.rem_euclid(self.duration)
        } else {
            0.0
        };
        out.locals.clear();
        out.locals
            .extend_from_slice(self.rest.get(..bones).unwrap_or(&self.rest));
        for track in &self.tracks {
            // `bind` found every track's bone in the skeleton the rest pose came from; a bone
            // past the pose (a near bone of a far pose) is not sampled.
            let Some(local) = out.locals.get_mut(track.joint) else {
                continue;
            };
            let channels = (&track.translation, &track.rotation, &track.scale);
            if let Some(value) = channels
                .0
                .as_ref()
                .and_then(|c| sample_channel(c, time, lerp_vec3))
            {
                local.translation = value;
            }
            if let Some(value) = channels
                .1
                .as_ref()
                .and_then(|c| sample_channel(c, time, nlerp_quat))
            {
                local.rotation = value;
            }
            if let Some(value) = channels
                .2
                .as_ref()
                .and_then(|c| sample_channel(c, time, lerp_vec3))
            {
                local.scale = value;
            }
        }
    }
}

/// A checked channel's value at `time`: its first key's before the first key, its last key's
/// after the last, and between two keys as its interpolation says. Where two keys share a time
/// the later one wins from that time on. `None` only for a channel with no keys, which `bind`
/// refuses, so the part keeps its rest.
fn sample_channel<T: Copy>(
    channel: &Channel<T>,
    time: f32,
    blend: fn(T, T, f32) -> T,
) -> Option<T> {
    let (times, values) = (&channel.times, &channel.values);
    let first = *values.first()?;
    // How many keys are at or before `time`: the key in force is the last of those.
    let after = times.partition_point(|&key| key <= time);
    let Some(before) = after.checked_sub(1) else {
        return Some(first);
    };
    let held = *values.get(before)?;
    let (Some(&next), Some(&t0), Some(&t1)) =
        (values.get(after), times.get(before), times.get(after))
    else {
        // Past the last key.
        return Some(held);
    };
    if channel.interpolation == Interpolation::Step {
        return Some(held);
    }
    // `after` is the first key later than `time`, so the span is above zero.
    let span = t1 - t0;
    let t = if span > 0.0 { (time - t0) / span } else { 1.0 };
    Some(blend(held, next, t))
}
