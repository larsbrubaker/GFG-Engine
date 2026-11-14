// Skeletons: what `Skeleton::new` refuses, in words that name the bone, and what a valid one
// answers (a bone by name, the rest pose).

use glam::{Mat4, Vec3};
use xrpg_anim::{Joint, Skeleton, MAX_JOINTS};

use super::{arm, joint};

fn refusal(joints: Vec<Joint>, binds: usize) -> String {
    match Skeleton::new("rig", joints, vec![Mat4::IDENTITY; binds], Mat4::IDENTITY) {
        Ok(_) => panic!("the skeleton should have been refused"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_skeleton_refuses_a_child_before_its_parent_and_a_repeated_bone() {
    let child_first = vec![
        joint("forearm", Some(1), Vec3::X),
        joint("upper_arm", None, Vec3::ZERO),
    ];
    let message = refusal(child_first, 2);
    assert!(
        message.contains("\"forearm\"") && message.contains("before its parent \"upper_arm\""),
        "{message}"
    );

    let repeated = vec![
        joint("spine", None, Vec3::ZERO),
        joint("neck", Some(0), Vec3::Z),
        joint("spine", Some(1), Vec3::Z),
    ];
    let message = refusal(repeated, 3);
    assert!(
        message.contains("two bones \"spine\"") && message.contains("bones 0 and 2"),
        "{message}"
    );
}

#[test]
fn a_skeleton_refuses_a_bad_parent_index_and_its_own_parent() {
    let message = refusal(vec![joint("hip", Some(7), Vec3::ZERO)], 1);
    assert!(
        message.contains("\"hip\"") && message.contains("names parent 7"),
        "{message}"
    );
    let message = refusal(vec![joint("hip", Some(0), Vec3::ZERO)], 1);
    assert!(message.contains("\"hip\" is its own parent"), "{message}");
}

#[test]
fn a_skeleton_refuses_a_bind_count_that_differs_and_too_many_bones() {
    let message = refusal(vec![joint("hip", None, Vec3::ZERO)], 2);
    assert!(
        message.contains("1 bones but 2 inverse bind matrices"),
        "{message}"
    );

    let many: Vec<Joint> = (0..=MAX_JOINTS)
        .map(|i| joint(&format!("bone{i}"), None, Vec3::ZERO))
        .collect();
    let message = refusal(many, MAX_JOINTS + 1);
    assert!(
        message.contains(&format!("{} bones", MAX_JOINTS + 1)),
        "{message}"
    );
    // Exactly the limit is allowed.
    let limit: Vec<Joint> = (0..MAX_JOINTS)
        .map(|i| joint(&format!("bone{i}"), None, Vec3::ZERO))
        .collect();
    assert!(Skeleton::new(
        "rig",
        limit,
        vec![Mat4::IDENTITY; MAX_JOINTS],
        Mat4::IDENTITY
    )
    .is_ok());
}

#[test]
fn a_skeleton_finds_its_bones_by_name_and_gives_its_rest_pose() {
    let skeleton = arm();
    assert_eq!(skeleton.name(), "arm");
    assert_eq!(skeleton.len(), 3);
    assert_eq!(skeleton.joint_index("elbow"), Some(1));
    assert_eq!(skeleton.joint_index("knee"), None);
    let rest = skeleton.rest_pose();
    let translations: Vec<Vec3> = rest.locals.iter().map(|t| t.translation).collect();
    assert_eq!(translations, [Vec3::ZERO, Vec3::X, Vec3::X]);
}
