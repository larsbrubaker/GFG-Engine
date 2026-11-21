// The two-bone reach on a small arm (a chest, the upper arm, the forearm bent forward, the hand
// and its held bone, a near twist bone and a stub of no length): a point within reach is reached
// by the held bone, with the turn asked of it when one is given; a point past reach leaves the
// arm at its least bend pointing at it, short by the rest, and the bend eases as a point crosses
// the arm's length, never snapping; weight 0 leaves the clip bit for bit; a point in the clip's
// arm plane keeps the elbow in it; a far pose reaches as the whole pose does; each bad limb, bad
// grasp and wrong pose is refused in words.

use glam::{Quat, Vec3};
use xrpg_anim::{bone_placement, Grasp, Limb, Pose, Skeleton};

use super::joint;

const UPPER: usize = 1;
const LOWER: usize = 2;
const HAND: usize = 3;
const HELD: usize = 4;
const FAR: usize = 8;

/// Z up, facing +Y: the shoulder at (0.2, 0, 1.4), the forearm angled forward of the upper arm
/// in the plane x = 0.2, and a near twist bone under the forearm.
fn body() -> Skeleton {
    let joints = vec![
        joint("chest", None, Vec3::ZERO),
        joint("upper", Some(0), Vec3::new(0.2, 0.0, 1.4)),
        joint("lower", Some(1), Vec3::new(0.0, 0.0, -0.3)),
        joint("hand", Some(2), Vec3::new(0.0, 0.1, -0.26)),
        joint("held", Some(3), Vec3::new(0.0, 0.03, -0.07)),
        joint("stub", Some(1), Vec3::ZERO),
        joint("stub_hand", Some(5), Vec3::new(0.0, 0.0, -0.3)),
        joint("stub_held", Some(6), Vec3::new(0.0, 0.0, -0.05)),
        joint("twist", Some(2), Vec3::new(0.0, 0.05, -0.13)),
    ];
    let inverse_bind = (0..joints.len())
        .map(|_| glam::Mat4::IDENTITY)
        .collect::<Vec<_>>();
    Skeleton::tiered("body", joints, FAR, inverse_bind, glam::Mat4::IDENTITY)
        .expect("the body is a valid skeleton")
}

fn limb() -> Limb {
    Limb {
        file: "reach.json".to_string(),
        upper: "upper".to_string(),
        lower: "lower".to_string(),
        hand: "hand".to_string(),
        held: "held".to_string(),
        soft: 0.97,
        elbow_deg: [8.0, 155.0],
    }
}

/// The body's rest with the upper arm swung a little forward and the hand turned, so no bone's
/// frame is the skeleton's.
fn clip(skeleton: &Skeleton) -> Pose {
    let mut pose = skeleton.rest_pose();
    pose.locals[UPPER].rotation = Quat::from_rotation_x(0.3);
    pose.locals[HAND].rotation = Quat::from_rotation_y(0.4) * Quat::from_rotation_x(-0.2);
    pose
}

fn at(skeleton: &Skeleton, pose: &Pose, bone: usize) -> Vec3 {
    bone_placement(skeleton, pose, bone).w_axis.truncate()
}

fn turn(skeleton: &Skeleton, pose: &Pose, bone: usize) -> Quat {
    bone_placement(skeleton, pose, bone)
        .to_scale_rotation_translation()
        .1
}

fn grasp(point: Vec3) -> Grasp {
    Grasp::new(point, None, None, 1.0).expect("a good grasp")
}

#[test]
fn a_point_within_reach_is_reached_by_the_held_bone() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    for point in [
        Vec3::new(0.2, 0.3, 1.1),
        Vec3::new(0.45, 0.25, 1.3),
        Vec3::new(-0.05, 0.2, 1.2),
        Vec3::new(0.3, 0.1, 1.75),
    ] {
        let mut pose = clip(&skeleton);
        let wrist = pose.locals[HAND].rotation;
        let reading = bound
            .apply(&skeleton, &mut pose, &grasp(point))
            .expect("fits");
        let landed = at(&skeleton, &pose, HELD);
        assert!(
            (landed - point).length() < 1e-5,
            "{point}: the held bone lands at {landed}"
        );
        assert!(reading.reached, "{point}: {reading:?}");
        assert!(reading.short_by < 1e-5, "{point}: {reading:?}");
        assert!((8.0..=155.0).contains(&reading.elbow_deg), "{reading:?}");
        // With no turn given the hand keeps the clip's wrist: it rides the forearm unbroken.
        let kept = pose.locals[HAND].rotation;
        assert!(
            kept.dot(wrist).abs() > 1.0 - 1e-6,
            "{point}: the wrist broke"
        );
    }
}

#[test]
fn a_turn_given_is_the_held_bone_s_and_its_point_still_lands() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut pose = clip(&skeleton);
    let want = Quat::from_rotation_z(0.7) * Quat::from_rotation_x(-1.1);
    let point = Vec3::new(0.25, 0.35, 1.2);
    let grasp = Grasp::new(point, Some(want), None, 1.0).expect("a good grasp");
    bound.apply(&skeleton, &mut pose, &grasp).expect("fits");
    assert!((at(&skeleton, &pose, HELD) - point).length() < 1e-5);
    assert!(turn(&skeleton, &pose, HELD).dot(want).abs() > 1.0 - 1e-5);
}

#[test]
fn a_point_past_reach_leaves_the_arm_at_its_least_bend_pointing_at_it() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut pose = clip(&skeleton);
    let point = Vec3::new(0.2, 3.0, 1.6);
    let reading = bound
        .apply(&skeleton, &mut pose, &grasp(point))
        .expect("fits");
    assert!(!reading.reached, "{reading:?}");
    let bend = held_bend(&skeleton, &pose);
    assert!(
        (bend - 8.0).abs() < 1e-2,
        "softened toward the least bend: {bend}"
    );
    let shoulder = at(&skeleton, &pose, UPPER);
    let landed = at(&skeleton, &pose, HELD);
    assert!(reading.short_by > 2.0, "{reading:?}");
    assert!(((point - landed).length() - reading.short_by).abs() < 1e-4);
    // The held bone lies on the line from the shoulder to the point.
    let off_line = (landed - shoulder)
        .normalize()
        .cross((point - shoulder).normalize());
    assert!(off_line.length() < 1e-5, "off the line by {off_line}");
}

/// Degrees the line from the elbow to the held bone bends from the upper arm's in `pose`: the
/// bend the limits hold when no turn is given.
fn held_bend(skeleton: &Skeleton, pose: &Pose) -> f32 {
    let (s, e) = (at(skeleton, pose, UPPER), at(skeleton, pose, LOWER));
    let held = at(skeleton, pose, HELD);
    (e - s).angle_between(held - e).to_degrees()
}

#[test]
fn the_bend_eases_as_a_point_crosses_the_arm_s_length_never_snapping() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut last: Option<f32> = None;
    for step in 0..1000 {
        let point = Vec3::new(0.2, 0.2 + 0.001 * step as f32, 1.1);
        let mut pose = clip(&skeleton);
        bound
            .apply(&skeleton, &mut pose, &grasp(point))
            .expect("fits");
        let bend = held_bend(&skeleton, &pose);
        if let Some(last) = last {
            assert!(
                (bend - last).abs() < 1.5,
                "the bend jumps from {last} to {bend} at {point}"
            );
        }
        last = Some(bend);
    }
    assert!(last.is_some_and(|bend| bend < 9.0), "{last:?}");
}

#[test]
fn weight_zero_leaves_the_clip_bit_for_bit() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut pose = clip(&skeleton);
    let before = pose.clone();
    let grasp = Grasp::new(Vec3::new(0.2, 0.3, 1.1), None, None, 0.0).expect("good");
    bound.apply(&skeleton, &mut pose, &grasp).expect("fits");
    assert_eq!(pose, before);
    // And a weight between eases part way, the held bone between the clip's and the point.
    let point = Vec3::new(0.2, 0.3, 1.1);
    let half = Grasp::new(point, None, None, 0.5).expect("good");
    bound.apply(&skeleton, &mut pose, &half).expect("fits");
    let (from, landed) = (at(&skeleton, &before, HELD), at(&skeleton, &pose, HELD));
    assert!((landed - point).length() < (from - point).length() - 0.05);
    assert!((landed - point).length() > 0.01);
}

#[test]
fn a_point_in_the_clip_s_arm_plane_keeps_the_elbow_in_it() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    // The hand turned about X alone, so the held bone stays in the plane x = 0.2 with the arm.
    let mut in_plane = clip(&skeleton);
    in_plane.locals[HAND].rotation = Quat::from_rotation_x(-0.2);
    for point in [Vec3::new(0.2, 0.35, 1.0), Vec3::new(0.2, -0.2, 1.2)] {
        let mut pose = in_plane.clone();
        bound
            .apply(&skeleton, &mut pose, &grasp(point))
            .expect("fits");
        let elbow = at(&skeleton, &pose, LOWER);
        assert!((elbow.x - 0.2).abs() < 1e-5, "{point}: elbow at {elbow}");
        // On the clip's side: the clip's elbow is behind its shoulder-to-wrist line.
        let (s, h) = (at(&skeleton, &pose, UPPER), at(&skeleton, &pose, HAND));
        let clip_side = side_of(&skeleton, &in_plane);
        let line = (h - s).normalize();
        let now = elbow - (s + line * (elbow - s).dot(line));
        assert!(
            now.dot(clip_side) > 0.0,
            "{point}: the elbow crossed to {now}"
        );
    }
}

/// The clip's elbow's offset from its shoulder-to-wrist line.
fn side_of(skeleton: &Skeleton, pose: &Pose) -> Vec3 {
    let (s, e, h) = (
        at(skeleton, pose, UPPER),
        at(skeleton, pose, LOWER),
        at(skeleton, pose, HAND),
    );
    let line = (h - s).normalize();
    e - (s + line * (e - s).dot(line))
}

#[test]
fn a_far_pose_reaches_as_the_whole_pose_does() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut whole = clip(&skeleton);
    let mut far = whole.clone();
    far.fit(&skeleton, skeleton.far_len()).expect("fits");
    let point = Vec3::new(0.35, 0.3, 1.15);
    let a = bound
        .apply(&skeleton, &mut whole, &grasp(point))
        .expect("fits");
    let b = bound
        .apply(&skeleton, &mut far, &grasp(point))
        .expect("fits");
    assert_eq!(a, b);
    assert_eq!(whole.locals[..FAR], far.locals[..]);
}

#[test]
fn a_straight_clip_arm_bends_toward_the_pole() {
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut pose = skeleton.rest_pose();
    // Straighten the arm to the held bone (the hand's offset and its own, the hand at rest):
    // the held bone straight down from the elbow.
    let straight = Quat::from_rotation_arc(Vec3::new(0.0, 0.13, -0.33).normalize(), Vec3::NEG_Z);
    pose.locals[LOWER].rotation = straight;
    for (pole, sign) in [
        (Vec3::new(1.0, 0.0, 1.2), 1.0f32),
        (Vec3::new(-1.0, 0.0, 1.2), -1.0),
    ] {
        let mut posed = pose.clone();
        let point = Vec3::new(0.2, 0.25, 1.05);
        let grasp = Grasp::new(point, None, Some(pole), 1.0).expect("good");
        bound.apply(&skeleton, &mut posed, &grasp).expect("fits");
        let elbow = at(&skeleton, &posed, LOWER);
        assert!(
            (elbow.x - 0.2) * sign > 0.01,
            "toward {pole}: elbow at {elbow}"
        );
        assert!((at(&skeleton, &posed, HELD) - point).length() < 1e-5);
    }
}

#[test]
fn a_bad_limb_is_refused_in_words() {
    let skeleton = body();
    let with = |change: &dyn Fn(&mut Limb)| {
        let mut limb = limb();
        change(&mut limb);
        limb.bind(&skeleton).expect_err("refused").0
    };
    let why = with(&|l| l.hand = "paw".to_string());
    assert!(why.contains("\"paw\" is not in skeleton \"body\""), "{why}");
    let why = with(&|l| l.hand = "twist".to_string());
    assert!(why.contains("\"twist\" is a near bone"), "{why}");
    let why = with(&|l| l.hand = "stub_hand".to_string());
    assert!(
        why.contains("\"stub_hand\" is not under \"lower\""),
        "{why}"
    );
    let why = with(&|l| l.held = "lower".to_string());
    assert!(why.contains("\"lower\" is not under \"hand\""), "{why}");
    let why = with(&|l| {
        l.lower = "stub".to_string();
        l.hand = "stub_hand".to_string();
        l.held = "stub_held".to_string();
    });
    assert!(
        why.contains("\"upper\" to \"stub\" is a bone of no length"),
        "{why}"
    );
    for soft in [0.0, 1.5, f32::NAN] {
        let why = with(&|l| l.soft = soft);
        assert!(why.contains("soft is"), "{why}");
    }
    for elbow in [[90.0, 30.0], [0.0, 200.0], [-5.0, 90.0], [f32::NAN, 90.0]] {
        let why = with(&|l| l.elbow_deg = elbow);
        assert!(why.contains("elbow_deg is"), "{why}");
    }
    assert!(why_starts(&with(&|l| l.soft = 0.0)));
}

fn why_starts(why: &str) -> bool {
    why.starts_with("limb \"reach.json\": ")
}

#[test]
fn a_bad_grasp_or_a_pose_of_another_size_is_refused_in_words() {
    let point = Vec3::new(0.2, 0.3, 1.1);
    let why = Grasp::new(Vec3::new(f32::NAN, 0.0, 0.0), None, None, 1.0).expect_err("refused");
    assert!(why.0.contains("point must be finite"), "{why}");
    let why = Grasp::new(point, None, Some(Vec3::INFINITY), 1.0).expect_err("refused");
    assert!(why.0.contains("pole must be a finite point"), "{why}");
    let why = Grasp::new(point, Some(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0)), None, 1.0)
        .expect_err("refused");
    assert!(why.0.contains("rotation must be"), "{why}");
    for weight in [-0.1, 1.5, f32::NAN] {
        let why = Grasp::new(point, None, None, weight).expect_err("refused");
        assert!(why.0.contains("weight must be"), "{why}");
    }
    let skeleton = body();
    let bound = limb().bind(&skeleton).expect("the arm binds");
    let mut short = Pose {
        locals: skeleton.rest_pose().locals[..3].to_vec(),
    };
    let why = bound
        .apply(&skeleton, &mut short, &grasp(point))
        .expect_err("refused");
    assert!(
        why.0.contains("cannot reach with a pose of 3 bones"),
        "{why}"
    );
}
