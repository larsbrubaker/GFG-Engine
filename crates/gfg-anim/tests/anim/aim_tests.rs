// The aim layer on a small upright figure (spine, neck, head, and a near eye): a target to the
// side turns the neck by its share and the head by the rest, so the eyes end on it; limits hold
// each bone and leave the rest for the eyes; a target behind is held at the limit on its own
// side; a target at the eyes turns nothing; weight 0 leaves the clip bit for bit and a weight
// between eases each bone part way; no bone rolls; a bad look or a bad chain is refused.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{Aim, AimBone, Look, Pose, Skeleton};

use super::joint;

const NECK: usize = 1;
const HEAD: usize = 2;

/// Z up, facing +Y: a spine at the origin, the neck 1.5 m up, the head 0.1 m above it and a near
/// eye bone in front of the head.
fn figure() -> Skeleton {
    let joints = vec![
        joint("spine", None, Vec3::ZERO),
        joint("neck", Some(0), Vec3::new(0.0, 0.0, 1.5)),
        joint("head", Some(1), Vec3::new(0.0, 0.0, 0.1)),
        joint("eye", Some(2), Vec3::new(0.0, 0.1, 0.1)),
    ];
    let mut placed = Vec3::ZERO;
    let inverse_bind = (joints.iter())
        .map(|j| {
            placed += j.rest.translation;
            Mat4::from_translation(-placed)
        })
        .collect();
    Skeleton::tiered("figure", joints, 3, inverse_bind, Mat4::IDENTITY)
        .expect("the figure is a valid skeleton")
}

fn bone(name: &str, share: f32, limit_deg: f32) -> AimBone {
    AimBone {
        bone: name.to_string(),
        share,
        yaw_limit: limit_deg.to_radians(),
        pitch_limit: limit_deg.to_radians(),
    }
}

fn aim(neck_limit: f32, head_limit: f32) -> Aim {
    Aim {
        file: "acting/gaze.json".to_string(),
        bones: vec![bone("neck", 0.4, neck_limit), bone("head", 0.6, head_limit)],
        eyes: Vec3::new(0.0, 0.1, 0.1),
        forward: Vec3::Y,
        up: Vec3::Z,
    }
}

/// Where the eyes stand at rest.
const EYES: Vec3 = Vec3::new(0.0, 0.1, 1.7);

/// How far a bone's local rotation turns from the rest's, in degrees.
fn turned_deg(pose: &Pose, rest: &Pose, bone: usize) -> f32 {
    let turn = rest.locals[bone].rotation.inverse() * pose.locals[bone].rotation;
    turn.angle_between(Quat::IDENTITY).to_degrees()
}

#[test]
fn a_target_to_the_side_turns_the_neck_by_its_share_and_the_head_the_rest() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let rest = skeleton.rest_pose();
    let mut pose = rest.clone();
    // Up × forward is -X: the eyes' left, a yaw of +90°.
    let target = EYES + Vec3::new(-3.0, 0.0, 0.0);
    let reading = (bound.apply(
        &skeleton,
        &mut pose,
        Look::new(target, 1.0).expect("a look"),
    ))
    .expect("applies");
    assert!(
        (reading.yaw.to_degrees() - 90.0).abs() < 1e-3,
        "{reading:?}"
    );
    assert!((turned_deg(&pose, &rest, NECK) - 36.0).abs() < 1e-2);
    let (yaw, pitch) = bound
        .measure(&skeleton, &pose, target)
        .expect("a direction");
    assert!(yaw.abs() < 1e-3 && pitch.abs() < 1e-3, "{yaw} {pitch}");
    assert!(reading.left_yaw.abs() < 1e-3, "{reading:?}");
}

#[test]
fn limits_hold_each_bone_and_leave_the_rest_for_the_eyes() {
    let skeleton = figure();
    let bound = aim(20.0, 30.0).bind(&skeleton).expect("binds");
    let rest = skeleton.rest_pose();
    let mut pose = rest.clone();
    let target = EYES + Vec3::new(-3.0, 0.5, 0.0);
    let reading = (bound.apply(
        &skeleton,
        &mut pose,
        Look::new(target, 1.0).expect("a look"),
    ))
    .expect("applies");
    assert!(turned_deg(&pose, &rest, NECK) <= 20.0 + 1e-3);
    assert!(turned_deg(&pose, &rest, HEAD) <= 30.0 + 1e-3);
    assert!(
        (reading.turned_yaw.to_degrees() - 50.0).abs() < 1e-2,
        "{reading:?}"
    );
    assert!(reading.left_yaw.to_degrees() > 0.0, "{reading:?}");
}

#[test]
fn a_target_behind_is_held_at_the_limit_on_its_own_side() {
    let skeleton = figure();
    let bound = aim(30.0, 40.0).bind(&skeleton).expect("binds");
    for (side, sign) in [(-0.01, 1.0), (0.01, -1.0)] {
        let mut pose = skeleton.rest_pose();
        let target = EYES + Vec3::new(side, -3.0, 0.0);
        let reading = (bound.apply(&skeleton, &mut pose, Look::new(target, 1.0).expect("look")))
            .expect("applies");
        assert!(
            (reading.turned_yaw.to_degrees() - sign * 70.0).abs() < 1e-2,
            "{side}: {reading:?}"
        );
        assert!(reading.turned_pitch.abs() < 1e-4, "{reading:?}");
    }
}

#[test]
fn a_target_at_the_eyes_turns_nothing() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let rest = skeleton.rest_pose();
    let mut pose = rest.clone();
    (bound.apply(&skeleton, &mut pose, Look::new(EYES, 1.0).expect("look"))).expect("applies");
    assert_eq!(pose, rest);
}

#[test]
fn weight_zero_is_the_clip_bit_for_bit_and_a_half_eases_part_way() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let mut clip = skeleton.rest_pose();
    clip.locals[NECK].rotation = Quat::from_rotation_x(0.1);
    let target = EYES + Vec3::new(-3.0, 1.0, 0.5);
    let mut pose = clip.clone();
    (bound.apply(&skeleton, &mut pose, Look::new(target, 0.0).expect("look"))).expect("applies");
    assert_eq!(pose, clip);
    let mut full = clip.clone();
    (bound.apply(&skeleton, &mut full, Look::new(target, 1.0).expect("look"))).expect("applies");
    let mut half = clip.clone();
    (bound.apply(&skeleton, &mut half, Look::new(target, 0.5).expect("look"))).expect("applies");
    let ratio = turned_deg(&half, &clip, NECK) / turned_deg(&full, &clip, NECK);
    assert!((ratio - 0.5).abs() < 1e-3, "{ratio}");
}

#[test]
fn no_bone_rolls() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let mut pose = skeleton.rest_pose();
    let target = EYES + Vec3::new(-2.0, 2.0, 1.5);
    (bound.apply(&skeleton, &mut pose, Look::new(target, 1.0).expect("look"))).expect("applies");
    let mut placed = Vec::new();
    xrpg_anim::model_matrices(&skeleton, &pose, &mut placed).expect("matrices");
    // The eyes' side axis (X) stays level: the turn is a pitch, then a yaw about up.
    let side = placed[HEAD].transform_vector3(Vec3::X);
    assert!(side.z.abs() < 1e-5, "{side}");
}

#[test]
fn the_far_tier_turns_as_the_whole_pose_does() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let target = EYES + Vec3::new(-2.0, 1.0, 0.3);
    let mut whole = skeleton.rest_pose();
    let mut far = skeleton.rest_pose();
    far.fit(&skeleton, skeleton.far_len()).expect("fits");
    for pose in [&mut whole, &mut far] {
        (bound.apply(&skeleton, pose, Look::new(target, 1.0).expect("look"))).expect("applies");
    }
    assert_eq!(&whole.locals[..3], &far.locals[..]);
}

#[test]
fn a_look_that_is_not_a_number_or_past_its_weight_is_refused() {
    assert!(Look::new(Vec3::new(f32::NAN, 0.0, 0.0), 1.0).is_err());
    assert!(Look::new(Vec3::new(f32::INFINITY, 0.0, 0.0), 1.0).is_err());
    assert!(Look::new(Vec3::ZERO, 1.5).is_err());
    assert!(Look::new(Vec3::ZERO, f32::NAN).is_err());
}

#[test]
fn a_bad_chain_is_refused_naming_the_bone() {
    let skeleton = figure();
    let refused = |aim: Aim| aim.bind(&skeleton).expect_err("refused").0;
    let mut near = aim(80.0, 80.0);
    near.bones[1].bone = "eye".to_string();
    assert!(refused(near).contains("\"eye\" is a near bone"));
    let mut over = aim(80.0, 80.0);
    over.bones[0].share = 0.6;
    assert!(refused(over).contains("sum"));
    let mut order = aim(80.0, 80.0);
    order.bones.swap(0, 1);
    assert!(refused(order).contains("not under"));
    let mut missing = aim(80.0, 80.0);
    missing.bones[0].bone = "jaw".to_string();
    assert!(refused(missing).contains("\"jaw\""));
}

#[test]
fn no_bone_rolls_while_a_pitched_look_eases_and_the_head_eases_part_way() {
    let skeleton = figure();
    let bound = aim(80.0, 80.0).bind(&skeleton).expect("binds");
    let rest = skeleton.rest_pose();
    let target = EYES + Vec3::new(-2.0, 1.0, 1.5);
    let mut full = rest.clone();
    (bound.apply(&skeleton, &mut full, Look::new(target, 1.0).expect("look"))).expect("applies");
    for weight in [0.25, 0.5, 0.75] {
        let mut pose = rest.clone();
        (bound.apply(
            &skeleton,
            &mut pose,
            Look::new(target, weight).expect("look"),
        ))
        .expect("applies");
        let mut placed = Vec::new();
        xrpg_anim::model_matrices(&skeleton, &pose, &mut placed).expect("matrices");
        for bone in [NECK, HEAD] {
            let side = placed[bone].transform_vector3(Vec3::X);
            assert!(
                side.z.abs() < 1e-4,
                "at {weight}, bone {bone} rolls: {side}"
            );
        }
        if weight == 0.5 {
            let ratio = turned_deg(&pose, &rest, HEAD) / turned_deg(&full, &rest, HEAD);
            assert!(
                ratio > 0.3 && ratio < 0.7,
                "the head eases part way: {ratio}"
            );
        }
    }
}
