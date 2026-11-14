// Clips: binding to a skeleton (and what it refuses, by name: bones, key times, key values) and
// sampling at a time: between keys, held keys, keys sharing a time, wrapping and holding at the
// ends (infinite and not-a-number times too), and bones the clip leaves alone.

use glam::{Quat, Vec3};
use xrpg_anim::{BoundClip, Clip, Interpolation, Pose, Track};

use super::{arm, channel, near, same_turn, yaw};

fn track(joint: &str) -> Track {
    Track {
        joint: joint.to_string(),
        translation: None,
        rotation: None,
        scale: None,
    }
}

fn bound(duration: f32, tracks: Vec<Track>) -> BoundClip {
    let clip = Clip {
        name: "test".to_string(),
        duration,
        tracks,
    };
    clip.bind(&arm()).expect("the clip binds to the arm")
}

fn sampled(clip: &BoundClip, time: f32, looping: bool) -> Pose {
    let mut pose = Pose::default();
    clip.sample(time, looping, &mut pose);
    pose
}

fn refusal(tracks: Vec<Track>, duration: f32) -> String {
    let clip = Clip {
        name: "wave".to_string(),
        duration,
        tracks,
    };
    match clip.bind(&arm()) {
        Ok(_) => panic!("the clip should have been refused"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_clip_sampled_between_two_keys_is_their_blend() {
    let mut hand = track("hand");
    hand.translation = Some(channel(
        &[(0.0, Vec3::X), (1.0, Vec3::new(3.0, 0.0, 0.0))],
        Interpolation::Linear,
    ));
    hand.rotation = Some(channel(
        &[(0.0, yaw(0.0)), (1.0, yaw(90.0))],
        Interpolation::Linear,
    ));
    let clip = bound(1.0, vec![hand]);
    let quarter = sampled(&clip, 0.25, false);
    assert!(near(
        quarter.locals[2].translation,
        Vec3::new(1.5, 0.0, 0.0)
    ));
    // Halfway between two turns is the turn halfway between them.
    let half = sampled(&clip, 0.5, false);
    assert!(
        same_turn(half.locals[2].rotation, yaw(45.0)),
        "{:?}",
        half.locals[2].rotation
    );
    assert!((half.locals[2].rotation.length() - 1.0).abs() < 1e-6);
}

#[test]
fn a_looping_clip_wraps_and_a_one_shot_holds_its_last_key() {
    let mut elbow = track("elbow");
    elbow.translation = Some(channel(
        &[(0.0, Vec3::ZERO), (2.0, Vec3::new(4.0, 0.0, 0.0))],
        Interpolation::Linear,
    ));
    let clip = bound(2.0, vec![elbow]);
    let at = |time: f32, looping: bool| sampled(&clip, time, looping).locals[1].translation;
    assert!(near(at(2.5, true), Vec3::new(1.0, 0.0, 0.0)));
    assert!(near(at(4.5, true), Vec3::new(1.0, 0.0, 0.0)));
    // A negative time counts back from the end.
    assert!(near(at(-0.5, true), Vec3::new(3.0, 0.0, 0.0)));
    assert!(near(at(2.5, false), Vec3::new(4.0, 0.0, 0.0)));
    assert!(near(at(100.0, false), Vec3::new(4.0, 0.0, 0.0)));
    assert!(near(at(-1.0, false), Vec3::ZERO));
    assert_eq!(clip.name(), "test");
    assert_eq!(clip.duration(), 2.0);
}

#[test]
fn a_joint_with_no_track_keeps_its_rest() {
    let mut elbow = track("elbow");
    elbow.rotation = Some(channel(
        &[(0.0, yaw(0.0)), (1.0, yaw(60.0))],
        Interpolation::Linear,
    ));
    let clip = bound(1.0, vec![elbow]);
    let pose = sampled(&clip, 1.0, false);
    let rest = arm().rest_pose();
    assert_eq!(pose.locals[0], rest.locals[0]);
    assert_eq!(pose.locals[2], rest.locals[2]);
    // The elbow turns, but its translation and scale, which have no channel, stay at rest.
    assert!(same_turn(pose.locals[1].rotation, yaw(60.0)));
    assert_eq!(pose.locals[1].translation, rest.locals[1].translation);
    assert_eq!(pose.locals[1].scale, rest.locals[1].scale);
}

#[test]
fn a_clip_naming_a_bone_the_skeleton_lacks_is_refused_by_name() {
    let mut tail = track("tail");
    tail.rotation = Some(channel(&[(0.0, Quat::IDENTITY)], Interpolation::Linear));
    let message = refusal(vec![tail], 1.0);
    assert!(
        message.contains("clip \"wave\"")
            && message.contains("bone \"tail\"")
            && message.contains("skeleton \"arm\""),
        "{message}"
    );
}

#[test]
fn a_step_channel_holds_each_key_until_the_next() {
    let mut hand = track("hand");
    hand.scale = Some(channel(
        &[
            (0.0, Vec3::ONE),
            (0.5, Vec3::splat(2.0)),
            (1.0, Vec3::splat(3.0)),
        ],
        Interpolation::Step,
    ));
    let clip = bound(1.0, vec![hand]);
    let scale = |time: f32| sampled(&clip, time, false).locals[2].scale;
    assert_eq!(scale(0.49), Vec3::ONE);
    assert_eq!(scale(0.5), Vec3::splat(2.0));
    assert_eq!(scale(0.99), Vec3::splat(2.0));
    assert_eq!(scale(1.0), Vec3::splat(3.0));
}

#[test]
fn a_single_key_holds_and_sampling_before_the_first_key_gives_it() {
    let mut shoulder = track("shoulder");
    shoulder.translation = Some(channel(&[(0.5, Vec3::Z)], Interpolation::Linear));
    let mut elbow = track("elbow");
    elbow.translation = Some(channel(
        &[(0.5, Vec3::Y), (1.0, Vec3::ZERO)],
        Interpolation::Linear,
    ));
    let clip = bound(1.0, vec![shoulder, elbow]);
    for time in [0.0, 0.25, 0.5, 0.9] {
        assert_eq!(sampled(&clip, time, false).locals[0].translation, Vec3::Z);
    }
    assert_eq!(sampled(&clip, 0.1, false).locals[1].translation, Vec3::Y);
    // Sampling into a pose that held another skeleton's bones leaves exactly this one's.
    let mut pose = Pose {
        locals: vec![Default::default(); 9],
    };
    clip.sample(0.75, true, &mut pose);
    assert_eq!(pose.locals.len(), 3);
    assert!(near(pose.locals[1].translation, Vec3::new(0.0, 0.5, 0.0)));
}

#[test]
fn a_clip_with_bad_keys_or_duration_is_refused_by_name() {
    let mut uneven = track("elbow");
    uneven.translation = Some(xrpg_anim::Channel {
        times: vec![0.0, 1.0],
        values: vec![Vec3::ZERO],
        interpolation: Interpolation::Linear,
    });
    let message = refusal(vec![uneven], 1.0);
    assert!(
        message.contains("clip \"wave\", bone \"elbow\", translation: 2 key times but 1 values"),
        "{message}"
    );

    let mut backwards = track("hand");
    backwards.rotation = Some(channel(
        &[(1.0, Quat::IDENTITY), (0.5, Quat::IDENTITY)],
        Interpolation::Linear,
    ));
    let message = refusal(vec![backwards], 1.0);
    assert!(message.contains("bone \"hand\", rotation:"), "{message}");

    let mut empty = track("hand");
    empty.scale = Some(channel::<Vec3>(&[], Interpolation::Step));
    assert!(refusal(vec![empty], 1.0).contains("scale: no keys"));

    let message = refusal(vec![track("hand"), track("hand")], 1.0);
    assert!(
        message.contains("two tracks for bone \"hand\""),
        "{message}"
    );

    let message = refusal(Vec::new(), -1.0);
    assert!(
        message.contains("clip \"wave\" lasts -1 seconds"),
        "{message}"
    );
}

#[test]
fn of_two_keys_at_one_time_the_later_wins() {
    let mut elbow = track("elbow");
    elbow.translation = Some(channel(
        &[
            (0.0, Vec3::ZERO),
            (1.0, Vec3::X),
            (1.0, Vec3::new(5.0, 0.0, 0.0)),
            (2.0, Vec3::new(6.0, 0.0, 0.0)),
        ],
        Interpolation::Linear,
    ));
    let clip = bound(2.0, vec![elbow]);
    let at = |time: f32| sampled(&clip, time, false).locals[1].translation;
    assert!(near(at(0.5), Vec3::new(0.5, 0.0, 0.0)));
    assert_eq!(at(1.0), Vec3::new(5.0, 0.0, 0.0));
    assert!(near(at(1.5), Vec3::new(5.5, 0.0, 0.0)));
}

#[test]
fn an_infinite_or_not_a_number_time_samples_a_sensible_end() {
    let mut elbow = track("elbow");
    elbow.translation = Some(channel(
        &[(0.0, Vec3::ZERO), (2.0, Vec3::new(4.0, 0.0, 0.0))],
        Interpolation::Linear,
    ));
    let clip = bound(2.0, vec![elbow]);
    let at = |time: f32, looping: bool| sampled(&clip, time, looping).locals[1].translation;
    // A one-shot holds its last pose for ever after, and its first before it starts.
    assert_eq!(at(f32::INFINITY, false), Vec3::new(4.0, 0.0, 0.0));
    assert_eq!(at(f32::NEG_INFINITY, false), Vec3::ZERO);
    assert_eq!(at(f32::NAN, false), Vec3::ZERO);
    // A loop has no meaningful place in its cycle at an infinite time: it shows the start.
    for time in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(at(time, true), Vec3::ZERO, "{time}");
    }
}

#[test]
fn a_key_value_that_cannot_be_sampled_is_refused_by_name() {
    let mut moved = track("elbow");
    moved.translation = Some(channel(
        &[(0.0, Vec3::ZERO), (1.0, Vec3::new(f32::NAN, 0.0, 0.0))],
        Interpolation::Linear,
    ));
    let message = refusal(vec![moved], 1.0);
    assert!(
        message.contains("clip \"wave\", bone \"elbow\", translation: key 1 holds")
            && message.contains("not a finite number"),
        "{message}"
    );

    let mut scaled = track("hand");
    scaled.scale = Some(channel(
        &[(0.0, Vec3::splat(f32::INFINITY))],
        Interpolation::Step,
    ));
    let message = refusal(vec![scaled], 1.0);
    assert!(
        message.contains("bone \"hand\", scale: key 0 holds") && message.contains("not a finite"),
        "{message}"
    );

    let mut turned = track("hand");
    turned.rotation = Some(channel(
        &[(0.0, Quat::from_xyzw(0.0, 0.0, f32::NAN, 1.0))],
        Interpolation::Linear,
    ));
    let message = refusal(vec![turned], 1.0);
    assert!(
        message.contains("bone \"hand\", rotation: key 0 holds")
            && message.contains("not a finite"),
        "{message}"
    );

    let mut nothing = track("shoulder");
    nothing.rotation = Some(channel(
        &[
            (0.0, Quat::IDENTITY),
            (0.5, Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
        ],
        Interpolation::Linear,
    ));
    let message = refusal(vec![nothing], 1.0);
    assert!(
        message.contains("bone \"shoulder\", rotation: key 1 holds")
            && message.contains("no length"),
        "{message}"
    );

    let mut timeless = track("elbow");
    timeless.translation = Some(channel(
        &[(0.0, Vec3::ZERO), (f32::INFINITY, Vec3::X)],
        Interpolation::Linear,
    ));
    let message = refusal(vec![timeless], 1.0);
    assert!(
        message.contains("clip \"wave\", bone \"elbow\", translation: a key at inf seconds"),
        "{message}"
    );
}

#[test]
fn a_rotation_key_of_any_length_is_bound_as_a_pure_turn() {
    // A quarter turn about Z written at twice unit length, held by a step channel and by a
    // single key: neither may reach the bone's matrix as a turn mixed with a stretch.
    let long = yaw(90.0) * 2.0;
    let mut stepped = track("elbow");
    stepped.rotation = Some(channel(
        &[(0.0, long), (1.0, Quat::IDENTITY)],
        Interpolation::Step,
    ));
    let mut single = track("hand");
    single.rotation = Some(channel(&[(0.0, long)], Interpolation::Linear));
    let clip = bound(1.0, vec![stepped, single]);
    let pose = sampled(&clip, 0.5, false);
    for bone in [1, 2] {
        let rotation = pose.locals[bone].rotation;
        assert!((rotation.length() - 1.0).abs() < 1e-6, "{rotation:?}");
        assert!(same_turn(rotation, yaw(90.0)), "{rotation:?}");
    }
}
