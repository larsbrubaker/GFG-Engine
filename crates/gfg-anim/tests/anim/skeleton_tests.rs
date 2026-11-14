// Skeletons: what `Skeleton::new` refuses, in words that name the bone (its place in the list,
// its rest), and what a valid one answers (a bone by name, the rest pose at unit turns).

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{skin_matrices, Joint, Skeleton, Transform, MAX_JOINTS};

use super::{arm, chain, joint};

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

#[test]
fn a_skeleton_refuses_a_rest_that_mirrors_stretches_or_has_no_turn() {
    let refused = |rest: Transform| {
        let mut bone = joint("hip", None, Vec3::ZERO);
        bone.rest = rest;
        match Skeleton::new("legs", vec![bone], vec![Mat4::IDENTITY], Mat4::IDENTITY) {
            Ok(_) => panic!("the rest {rest:?} should have been refused"),
            Err(error) => error.to_string(),
        }
    };
    let cases = [
        (
            Transform {
                scale: Vec3::splat(-1.0),
                ..Transform::IDENTITY
            },
            "skeleton \"legs\", bone \"hip\" rests at the negative scale",
        ),
        (
            Transform {
                scale: Vec3::new(1.0, 1.2, 1.0),
                ..Transform::IDENTITY
            },
            "skeleton \"legs\", bone \"hip\" rests at the uneven scale",
        ),
        (
            Transform {
                rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                ..Transform::IDENTITY
            },
            "has no usable length",
        ),
        (
            Transform {
                rotation: Quat::from_xyzw(0.0, 0.0, f32::MAX, f32::MAX),
                ..Transform::IDENTITY
            },
            "has no usable length",
        ),
        (
            Transform {
                translation: Vec3::new(f32::NAN, 0.0, 0.0),
                ..Transform::IDENTITY
            },
            "which is not finite numbers",
        ),
    ];
    for (rest, words) in cases {
        let message = refused(rest);
        assert!(message.contains(words), "{message:?} lacks {words:?}");
    }
}

#[test]
fn a_skeleton_keeps_each_rest_turn_at_unit_length() {
    let mut bone = joint("hip", None, Vec3::ZERO);
    bone.rest.rotation = Quat::from_rotation_z(0.5) * 3.0;
    let skeleton = Skeleton::new("legs", vec![bone], vec![Mat4::IDENTITY], Mat4::IDENTITY)
        .expect("a long rotation is still a turn");
    let rotation = skeleton.joints()[0].rest.rotation;
    assert!((rotation.length() - 1.0).abs() < 1e-6, "{rotation:?}");
    assert!(rotation.abs_diff_eq(Quat::from_rotation_z(0.5), 1e-6));
}

#[test]
fn a_skeleton_refuses_a_root_or_inverse_bind_it_cannot_draw() {
    let hip = || vec![joint("hip", None, Vec3::ZERO)];
    let refused = |joints: Vec<Joint>, binds: Vec<Mat4>, root: Mat4| match Skeleton::new(
        "legs", joints, binds, root,
    ) {
        Ok(_) => panic!("the skeleton should have been refused"),
        Err(error) => error.to_string(),
    };
    let infinite_root = Mat4::from_scale(Vec3::new(f32::INFINITY, 1.0, 1.0));
    let message = refused(hip(), vec![Mat4::IDENTITY], infinite_root);
    assert!(
        message.contains("skeleton \"legs\" has a root frame that is not finite numbers"),
        "{message}"
    );
    let message = refused(
        hip(),
        vec![Mat4::from_translation(Vec3::NAN)],
        Mat4::IDENTITY,
    );
    assert!(
        message.contains("skeleton \"legs\", bone \"hip\": its inverse bind matrix is not finite"),
        "{message}"
    );
    let mut projecting = Mat4::IDENTITY;
    projecting.x_axis.w = 0.5;
    let message = refused(hip(), vec![projecting], Mat4::IDENTITY);
    assert!(
        message.contains("bone \"hip\": its inverse bind matrix is not a placement"),
        "{message}"
    );
}

/// Four bones in a line, each at rest scale `scale` (uniform).
fn scaled_four(scale: f32) -> Vec<Joint> {
    (0..4u16)
        .map(|bone| {
            let mut joint = joint(&format!("b{bone}"), bone.checked_sub(1), Vec3::ZERO);
            joint.rest.scale = Vec3::splat(scale);
            joint
        })
        .collect()
}

#[test]
fn a_skeleton_whose_rest_could_overflow_its_numbers_is_refused() {
    // A root of all 1e-35, with bones of scale 1e10, would shrink the skin matrices back to
    // ordinary size, but it is no placement (its last row is not (0, 0, 0, 1)), so it is refused
    // before any size is measured: products against a matrix like that bound nothing.
    let message = match Skeleton::new(
        "tiny",
        scaled_four(1e10),
        vec![Mat4::IDENTITY; 4],
        Mat4::from_cols_array(&[1e-35; 16]),
    ) {
        Ok(_) => panic!("a root that is no placement should have been refused"),
        Err(error) => error.to_string(),
    };
    assert!(
        message.contains("skeleton \"tiny\" has a root frame that is not a placement"),
        "{message}"
    );
    // The same with an affine root of uniform scale 1e-35: the affinity rule passes it, but the
    // bones' own placements reach 1e10 to the fourth, 1e40, past what an f32 holds, before the
    // root ever shrinks them, so the size rule refuses it (at the bone that first passes its
    // limit, a step short of overflowing).
    let message = match Skeleton::new(
        "tiny",
        scaled_four(1e10),
        vec![Mat4::IDENTITY; 4],
        Mat4::from_scale(Vec3::splat(1e-35)),
    ) {
        Ok(_) => panic!("bones that overflow should have been refused"),
        Err(error) => error.to_string(),
    };
    assert!(
        message.contains("skeleton \"tiny\", bone \"b")
            && message.contains("at rest its placement in the skeleton's space could reach"),
        "{message}"
    );
}

#[test]
fn long_chains_and_centimetre_rigs_read_and_draw() {
    // A chain of a metre per bone as long as a skeleton may be, a long chain of 10 cm bones,
    // and a rig in centimetres (an armature scaled 0.01, bones of 50 units) as an FBX round
    // trip leaves one.
    for (bones, length, armature) in [(256, 1.0, 1.0), (200, 0.1, 1.0), (100, 50.0, 0.01)] {
        let skeleton = chain(bones, length, armature);
        let mut skin = Vec::new();
        skin_matrices(&skeleton, &skeleton.rest_pose(), &mut skin).expect("the rest pose fits");
        assert!(
            skin.iter().all(|m| m.is_finite()),
            "{bones} bones of {length}: a skin matrix at rest is not finite"
        );
    }
}
