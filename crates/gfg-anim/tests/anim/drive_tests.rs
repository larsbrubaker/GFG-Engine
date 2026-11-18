// Driven bones: a limb's twist bone takes its share of the twist of the joint it follows, about the
// limb's axis, on a small limb built here and on the hero's 138-bone body with its sixteen limb
// twists; a quaternion and its negation drive alike, a roll past a half turn reads the short way, a
// swing alone gives no twist, the driven bone keeps its length, no far bone moves by a bit and a
// far pose is untouched; each malformed twist is refused in words naming the bone and why.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{
    model_matrices, read_rig, DrivenReading, Drivers, Joint, Pose, Skeleton, SourceReading,
    Transform, Twist, TwistSource,
};

use super::{joint, near, same_turn};

/// Where the small limb's hand rests from its forearm: the limb's axis, along no one axis, and
/// with no part along Y, so a half turn about Y is a swing with exactly no twist in it.
pub(super) const HAND_AT: Vec3 = Vec3::new(0.8, 0.0, -0.45);

/// A small limb: a shoulder (the root), a forearm under it turned at rest, a hand (at rest
/// unturned) and a finger under that, a knob resting on the forearm's origin, and two near bones
/// under the forearm: `twist` off the limb's axis and turned at rest, and `elbow_twist`.
pub(super) fn limb() -> Skeleton {
    let turned = |name: &str, parent: u16, translation: Vec3, rotation: Quat| Joint {
        name: name.to_string(),
        parent: Some(parent),
        rest: Transform {
            translation,
            rotation,
            scale: Vec3::ONE,
        },
    };
    let joints = vec![
        joint("shoulder", None, Vec3::ZERO),
        turned("forearm", 0, Vec3::X, Quat::from_rotation_z(0.6)),
        joint("hand", Some(1), HAND_AT),
        joint("finger", Some(2), Vec3::new(0.1, 0.0, 0.0)),
        joint("knob", Some(1), Vec3::ZERO),
        turned(
            "twist",
            1,
            Vec3::new(0.4, 0.25, 0.1),
            Quat::from_rotation_x(0.3),
        ),
        turned("elbow_twist", 1, Vec3::new(0.1, 0.0, 0.05), Quat::IDENTITY),
    ];
    let binds = vec![Mat4::IDENTITY; joints.len()];
    Skeleton::tiered("limb", joints, 5, binds, Mat4::IDENTITY).expect("the limb is a skeleton")
}

/// A twist of `bone` following one bone, `twist_of`, by `share`.
pub(super) fn twist(bone: &str, twist_of: &str, along: &str, share: f32) -> Twist {
    twist_of_all(bone, along, &[(twist_of, share)])
}

/// A twist of `bone` following each of `follows`, a bone and its share, in that order.
pub(super) fn twist_of_all(bone: &str, along: &str, follows: &[(&str, f32)]) -> Twist {
    Twist {
        bone: bone.to_string(),
        along: along.to_string(),
        follows: (follows.iter())
            .map(|&(bone, share)| TwistSource {
                bone: bone.to_string(),
                share,
            })
            .collect(),
    }
}

/// The one bone a one-source twist's reading follows.
pub(super) fn only(reading: &DrivenReading) -> &SourceReading {
    assert_eq!(reading.sources.len(), 1, "{reading:?}");
    &reading.sources[0]
}

/// A turn of `degrees` about the unit `axis`.
pub(super) fn about(axis: Vec3, degrees: f32) -> Quat {
    Quat::from_axis_angle(axis, degrees.to_radians())
}

/// The bone's rest placement.
pub(super) fn rest(skeleton: &Skeleton, bone: usize) -> Transform {
    skeleton.joints()[bone].rest
}

pub(super) fn index(skeleton: &Skeleton, name: &str) -> usize {
    (skeleton.joint_index(name)).unwrap_or_else(|| panic!("no bone \"{name}\""))
}

/// The axis of a limb: the rest translation of `along`, as a unit vector.
pub(super) fn axis_of(skeleton: &Skeleton, along: &str) -> Vec3 {
    rest(skeleton, index(skeleton, along))
        .translation
        .normalize()
}

/// Whether the driven bone rests turned by `degrees` about `axis` in its parent's frame: its
/// rotation and its translation turned, its scale its rest's.
pub(super) fn turned_by(
    skeleton: &Skeleton,
    pose: &Pose,
    bone: &str,
    axis: Vec3,
    degrees: f32,
) -> bool {
    let bone = index(skeleton, bone);
    let (rest, local) = (rest(skeleton, bone), pose.locals[bone]);
    let turn = about(axis, degrees);
    same_turn(local.rotation, turn * rest.rotation)
        && near(local.translation, turn * rest.translation)
        && local.scale == rest.scale
}

pub(super) fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_half_turn_of_the_hand_gives_the_wrist_twist_a_quarter_turn() {
    let skeleton = limb();
    let drivers = Drivers::bind(&skeleton, &[twist("twist", "hand", "hand", 0.5)]).unwrap();
    let axis = axis_of(&skeleton, "hand");
    let mut pose = skeleton.rest_pose();
    // A half turn exactly: no part left about any other axis, and `w` exactly zero.
    pose.locals[2].rotation = Quat::from_xyzw(axis.x, axis.y, axis.z, 0.0);
    drivers.drive(&mut pose);
    assert!(turned_by(&skeleton, &pose, "twist", axis, 90.0));
    let reading = &drivers.read(&pose)[0];
    assert_eq!(
        (reading.bone.as_str(), only(reading).bone.as_str()),
        ("twist", "hand")
    );
    assert!(close(only(reading).twist_degrees, 180.0), "{reading:?}");
    assert!(close(reading.turn_degrees, 90.0), "{reading:?}");
}

#[test]
fn the_parents_own_twist_is_counter_turned() {
    let skeleton = limb();
    let drivers =
        Drivers::bind(&skeleton, &[twist("elbow_twist", "forearm", "hand", -0.5)]).unwrap();
    let axis = axis_of(&skeleton, "hand");
    let mut pose = skeleton.rest_pose();
    // The forearm rolled 120 degrees about its own limb, from its (turned) rest.
    pose.locals[1].rotation = rest(&skeleton, 1).rotation * about(axis, 120.0);
    drivers.drive(&mut pose);
    assert!(turned_by(&skeleton, &pose, "elbow_twist", axis, -60.0));
    let reading = &drivers.read(&pose)[0];
    assert!(close(only(reading).twist_degrees, 120.0), "{reading:?}");
    assert!(close(reading.turn_degrees, -60.0), "{reading:?}");
}

#[test]
fn a_turn_and_its_negation_drive_alike() {
    let skeleton = limb();
    let drivers = Drivers::bind(&skeleton, &[twist("twist", "hand", "hand", 0.5)]).unwrap();
    let axis = axis_of(&skeleton, "hand");
    let turn = about(axis, 70.0) * about(Vec3::new(0.0, 0.6, 0.8), 25.0);
    let drive = |rotation: Quat| {
        let mut pose = skeleton.rest_pose();
        pose.locals[2].rotation = rotation;
        drivers.drive(&mut pose);
        pose.locals[5]
    };
    assert_eq!(drive(turn), drive(-turn));
    // A pure half turn and its negation (`w` of -0.0) too.
    let half = Quat::from_xyzw(axis.x, axis.y, axis.z, 0.0);
    assert_eq!(drive(half), drive(-half));
    assert!(turned_by(
        &skeleton,
        &Pose {
            locals: (0..7)
                .map(|bone| match bone {
                    5 => drive(-half),
                    _ => rest(&skeleton, bone),
                })
                .collect()
        },
        "twist",
        axis,
        90.0
    ));
}

#[test]
fn a_roll_past_a_half_turn_reads_the_short_way_round() {
    let skeleton = limb();
    let drivers = Drivers::bind(&skeleton, &[twist("twist", "hand", "hand", 0.5)]).unwrap();
    let axis = axis_of(&skeleton, "hand");
    let mut pose = skeleton.rest_pose();
    pose.locals[2].rotation = about(axis, 190.0);
    drivers.drive(&mut pose);
    let reading = &drivers.read(&pose)[0];
    assert!(close(only(reading).twist_degrees, -170.0), "{reading:?}");
    assert!(close(reading.turn_degrees, -85.0), "{reading:?}");
    assert!(turned_by(&skeleton, &pose, "twist", axis, -85.0));
}

#[test]
fn a_swing_alone_gives_no_twist() {
    let skeleton = limb();
    let drivers = Drivers::bind(&skeleton, &[twist("twist", "hand", "hand", 0.5)]).unwrap();
    let across = axis_of(&skeleton, "hand")
        .cross(Vec3::new(0.2, 0.9, 0.1))
        .normalize();
    for swing in [
        about(across, 70.0),
        // A half turn about Y, square across the limb: no twist at all, and no NaN from the tie
        // at `w == 0` (a half turn across the limb but for a rounding reads any twist at all:
        // the twist of a half-turn swing is not defined).
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
    ] {
        let mut pose = skeleton.rest_pose();
        pose.locals[2].rotation = swing;
        drivers.drive(&mut pose);
        let reading = &drivers.read(&pose)[0];
        assert!(only(reading).twist_degrees.abs() < 1e-3, "{reading:?}");
        assert!(reading.turn_degrees.abs() < 1e-3, "{reading:?}");
        let (driven, rest) = (pose.locals[5], rest(&skeleton, 5));
        assert!(same_turn(driven.rotation, rest.rotation), "{driven:?}");
        assert!(near(driven.translation, rest.translation), "{driven:?}");
    }
}

#[test]
fn the_driven_bone_keeps_its_length() {
    let skeleton = limb();
    let drivers = Drivers::bind(&skeleton, &[twist("twist", "hand", "hand", 1.0)]).unwrap();
    let axis = axis_of(&skeleton, "hand");
    let length = rest(&skeleton, 5).translation.length();
    for degrees in [30.0, 95.0, 179.0] {
        let mut pose = skeleton.rest_pose();
        pose.locals[2].rotation = about(axis, degrees);
        drivers.drive(&mut pose);
        let moved = pose.locals[5].translation;
        assert!(
            (moved.length() - length).abs() < 1e-6,
            "{moved} at {degrees}"
        );
        // Off the axis, so it moves round it.
        assert!(
            !near(moved, rest(&skeleton, 5).translation),
            "{moved} at {degrees}"
        );
    }
}

/// The hero's body, its 138 bones in two tiers.
fn hero() -> Skeleton {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/meshes/body_human_heavy.glb"
    );
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let rig = read_rig(&bytes).expect("the hero reads").expect("a skin");
    rig.skeleton
}

/// The sixteen limb twists of a person-shaped body, two a limb, each following one bone here (the
/// body files' twists of several bones are drive's own tests' and the wrist test's).
fn hero_twists() -> Vec<Twist> {
    ["l", "r"]
        .iter()
        .flat_map(|side| {
            let bone = |name: &str| format!("{name}_{side}");
            [
                ("upperarm_twist_01", "upperarm", "lowerarm", -0.5),
                ("upperarm_twist_02", "upperarm", "lowerarm", -0.25),
                ("lowerarm_twist_01", "hand", "hand", 0.5),
                ("lowerarm_twist_02", "hand", "hand", 0.25),
                ("thigh_twist_01", "thigh", "calf", -0.5),
                ("thigh_twist_02", "thigh", "calf", -0.25),
                ("calf_twist_01", "foot", "foot", 0.5),
                ("calf_twist_02", "foot", "foot", 0.25),
            ]
            .map(|(driven, of, along, share)| twist(&bone(driven), &bone(of), &bone(along), share))
        })
        .collect()
}

#[test]
fn the_heros_wrist_twist_follows_its_hand_and_its_shoulder_twist_turns_back() {
    let skeleton = hero();
    let drivers = Drivers::bind(&skeleton, &hero_twists()).expect("the sixteen twists bind");
    assert_eq!(drivers.len(), 16);
    let (hand, upperarm) = (index(&skeleton, "hand_l"), index(&skeleton, "upperarm_l"));
    let forearm = axis_of(&skeleton, "hand_l");
    let upper = axis_of(&skeleton, "lowerarm_l");
    // The foot rests turned well off the shin's axis, so its turn read in the shin's frame
    // (`q·rest⁻¹`) and in its own (`rest⁻¹·q`) differ.
    let (foot, shin) = (index(&skeleton, "foot_l"), axis_of(&skeleton, "foot_l"));

    let mut pose = skeleton.rest_pose();
    pose.locals[hand].rotation = about(forearm, 160.0) * rest(&skeleton, hand).rotation;
    pose.locals[upperarm].rotation = rest(&skeleton, upperarm).rotation * about(upper, 120.0);
    pose.locals[foot].rotation = about(shin, 80.0) * rest(&skeleton, foot).rotation;
    drivers.drive(&mut pose);
    assert!(turned_by(&skeleton, &pose, "calf_twist_01_l", shin, 40.0));
    assert!(turned_by(&skeleton, &pose, "calf_twist_02_l", shin, 20.0));
    assert!(turned_by(
        &skeleton,
        &pose,
        "lowerarm_twist_02_l",
        forearm,
        40.0
    ));
    assert!(turned_by(
        &skeleton,
        &pose,
        "upperarm_twist_02_l",
        upper,
        -30.0
    ));
    assert!(turned_by(
        &skeleton,
        &pose,
        "lowerarm_twist_01_l",
        forearm,
        80.0
    ));
    assert!(turned_by(
        &skeleton,
        &pose,
        "upperarm_twist_01_l",
        upper,
        -60.0
    ));
    let readings = drivers.read(&pose);
    let reading = |bone: &str| {
        (readings.iter().find(|reading| reading.bone == bone))
            .unwrap_or_else(|| panic!("no reading of \"{bone}\""))
    };
    let wrist = reading("lowerarm_twist_01_l");
    assert_eq!(only(wrist).bone, "hand_l");
    assert!(
        close(only(wrist).twist_degrees, 160.0) && close(wrist.turn_degrees, 80.0),
        "{wrist:?}"
    );
    let shoulder = reading("upperarm_twist_01_l");
    assert!(
        close(only(shoulder).twist_degrees, 120.0) && close(shoulder.turn_degrees, -60.0),
        "{shoulder:?}"
    );
    // The bones nothing turned read no twist.
    let still = reading("calf_twist_01_r");
    assert!(only(still).twist_degrees.abs() < 1e-3 && still.turn_degrees.abs() < 1e-3);

    // A half turn of the hand: a quarter turn of the wrist twist, whichever way the half turn
    // reads.
    let mut pose = skeleton.rest_pose();
    pose.locals[hand].rotation = about(forearm, 180.0) * rest(&skeleton, hand).rotation;
    drivers.drive(&mut pose);
    let readings = drivers.read(&pose);
    let wrist = (readings.iter())
        .find(|reading| reading.bone == "lowerarm_twist_01_l")
        .expect("the wrist twist reads");
    assert!(close(only(wrist).twist_degrees.abs(), 180.0), "{wrist:?}");
    assert!(
        close(wrist.turn_degrees, only(wrist).twist_degrees * 0.5),
        "{wrist:?}"
    );
    assert!(turned_by(
        &skeleton,
        &pose,
        "lowerarm_twist_01_l",
        forearm,
        wrist.turn_degrees
    ));
}

#[test]
fn driving_moves_no_far_bone_by_a_bit_and_leaves_a_far_pose_untouched() {
    let skeleton = hero();
    let drivers = Drivers::bind(&skeleton, &hero_twists()).expect("the sixteen twists bind");
    let far = skeleton.far_len();
    let mut pose = skeleton.rest_pose();
    for (bone, degrees) in [("hand_l", 140.0), ("upperarm_r", -75.0), ("foot_r", 50.0)] {
        let bone = index(&skeleton, bone);
        let turn = about(Vec3::new(0.3, -0.5, 0.8).normalize(), degrees);
        pose.locals[bone].rotation = turn * pose.locals[bone].rotation;
    }
    let bits = |matrices: &[Mat4]| -> Vec<u32> {
        (matrices.iter())
            .flat_map(|m| m.to_cols_array().map(f32::to_bits))
            .collect()
    };
    let (mut before, mut after) = (Vec::new(), Vec::new());
    model_matrices(&skeleton, &pose, &mut before).unwrap();
    let undriven = pose.clone();
    drivers.drive(&mut pose);
    model_matrices(&skeleton, &pose, &mut after).unwrap();
    assert_eq!(bits(&before[..far]), bits(&after[..far]));
    let local_bits = |pose: &Pose| -> Vec<u32> {
        (pose.locals[..far].iter())
            .flat_map(|t| {
                let r = t.rotation;
                [t.translation.to_array(), t.scale.to_array()]
                    .concat()
                    .into_iter()
                    .chain([r.x, r.y, r.z, r.w])
                    .map(f32::to_bits)
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    assert_eq!(local_bits(&undriven), local_bits(&pose));
    // The near bones it drives did move.
    assert_ne!(undriven.locals[far..], pose.locals[far..]);

    let mut far_pose = Pose {
        locals: undriven.locals[..far].to_vec(),
    };
    let held = far_pose.clone();
    drivers.drive(&mut far_pose);
    assert_eq!(far_pose, held);
    assert!(drivers.read(&far_pose).is_empty());
}

#[test]
fn twists_apply_in_skeleton_order_and_a_full_share_either_way_binds() {
    let skeleton = limb();
    let drivers = Drivers::bind(
        &skeleton,
        &[
            twist("elbow_twist", "forearm", "hand", -1.0),
            twist("twist", "hand", "hand", 1.0),
        ],
    )
    .unwrap();
    let mut pose = skeleton.rest_pose();
    drivers.drive(&mut pose);
    let bones: Vec<String> = drivers.read(&pose).into_iter().map(|r| r.bone).collect();
    assert_eq!(bones, ["twist", "elbow_twist"]);
}

/// The refusal of binding `twist` to the small limb.
fn refusal(twist: Twist) -> String {
    match Drivers::bind(&limb(), &[twist]) {
        Ok(_) => panic!("the twist bound"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn each_malformed_twist_is_refused_in_words_naming_the_bone_and_why() {
    let cases = [
        (
            twist("cuff", "hand", "hand", 0.5),
            "the twist of bone \"cuff\": its driven bone \"cuff\" is no bone",
        ),
        (
            twist("twist", "glove", "hand", 0.5),
            "its followed bone \"glove\" is no bone",
        ),
        (
            twist("twist", "hand", "palm", 0.5),
            "its limb bone \"palm\" is no bone",
        ),
        (twist("shoulder", "forearm", "hand", 0.5), "is a root"),
        (
            twist("hand", "finger", "finger", 0.5),
            "the driven bone is far",
        ),
        (
            twist("twist", "twist", "hand", 0.5),
            "follows its own twist",
        ),
        (
            twist("twist", "finger", "hand", 0.5),
            "follows \"finger\", which is neither its parent \"forearm\" nor a child",
        ),
        (
            twist("twist", "hand", "finger", 0.5),
            "runs along \"finger\", which is not a child of its parent \"forearm\"",
        ),
        (
            twist("twist", "hand", "knob", 0.5),
            "\"knob\" rests 0 m from \"forearm\", too near",
        ),
        (
            twist("twist", "hand", "hand", 1.5),
            "its share 1.5 is not a number from -1 to 1",
        ),
        (
            twist("twist", "hand", "hand", f32::NAN),
            "its share NaN is not",
        ),
    ];
    for (twist, words) in cases {
        let refusal = refusal(twist.clone());
        assert!(refusal.contains(words), "{twist:?}: {refusal}");
        assert!(refusal.starts_with("skeleton \"limb\""), "{refusal}");
    }
    let twice = Drivers::bind(
        &limb(),
        &[
            twist("twist", "hand", "hand", 0.5),
            twist("twist", "forearm", "hand", -0.5),
        ],
    )
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(
        twice.contains("bone \"twist\": the bone is driven twice"),
        "{twice}"
    );
    let follows_a_driver = Drivers::bind(
        &limb(),
        &[
            twist("elbow_twist", "forearm", "hand", -0.5),
            twist("twist", "elbow_twist", "hand", 0.5),
        ],
    )
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(
        follows_a_driver
            .contains("bone \"twist\": it follows \"elbow_twist\", which is itself driven"),
        "{follows_a_driver}"
    );
}
