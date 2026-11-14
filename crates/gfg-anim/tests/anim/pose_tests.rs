// Poses: two blended into one, the bones' placements and skin matrices computed from one, and the
// check that a mesh is bound at its skeleton's rest.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{
    check_bound_at_rest, model_matrices, skin_matrices, Pose, Skeleton, Transform, REST_TOLERANCE,
};

use super::{arm, joint, near, same_turn, yaw};

fn matrices_near(a: Mat4, b: Mat4) -> bool {
    a.to_cols_array()
        .iter()
        .zip(b.to_cols_array())
        .all(|(x, y)| (x - y).abs() < 1e-5)
}

#[test]
fn skin_matrices_at_rest_are_the_root_frame_for_matching_binds() {
    let root = Mat4::from_scale_rotation_translation(
        Vec3::splat(0.5),
        Quat::from_rotation_x(0.3),
        Vec3::new(1.0, 2.0, 3.0),
    );
    // Inverse binds that match a turned, scaled rest pose, worked out from that pose.
    let joints = vec![
        joint("hips", None, Vec3::new(0.0, 0.0, 1.0)),
        xrpg_anim::Joint {
            name: "spine".to_string(),
            parent: Some(0),
            rest: Transform {
                translation: Vec3::new(0.0, 0.2, 0.4),
                rotation: yaw(30.0),
                scale: Vec3::splat(1.25),
            },
        },
        joint("head", Some(1), Vec3::new(0.0, 0.0, 0.6)),
    ];
    let unbound = Skeleton::new(
        "body",
        joints.clone(),
        vec![Mat4::IDENTITY; 3],
        Mat4::IDENTITY,
    )
    .expect("valid skeleton");
    let mut world = Vec::new();
    model_matrices(&unbound, &unbound.rest_pose(), &mut world).expect("the rest pose fits");
    let inverse_bind: Vec<Mat4> = world.iter().map(Mat4::inverse).collect();
    let skeleton = Skeleton::new("body", joints, inverse_bind, root).expect("valid skeleton");

    let mut skin = Vec::new();
    skin_matrices(&skeleton, &skeleton.rest_pose(), &mut skin).expect("the rest pose fits");
    assert_eq!(skin.len(), 3);
    for matrix in skin {
        assert!(matrices_near(matrix, root), "{matrix:?}");
    }
}

#[test]
fn a_child_follows_its_parents_turn() {
    let skeleton = arm();
    let mut pose = skeleton.rest_pose();
    // The shoulder turns a quarter left: the elbow and hand swing from +X to +Y.
    pose.locals[0].rotation = yaw(90.0);
    let mut world = Vec::new();
    model_matrices(&skeleton, &pose, &mut world).expect("the pose fits");
    let at = |i: usize| world[i].transform_point3(Vec3::ZERO);
    assert!(near(at(1), Vec3::Y), "{:?}", at(1));
    assert!(near(at(2), 2.0 * Vec3::Y), "{:?}", at(2));
    // The skin matrix carries a vertex bound at the hand to where the hand is now.
    let mut skin = Vec::new();
    skin_matrices(&skeleton, &pose, &mut skin).expect("the pose fits");
    let vertex_at_hand = Vec3::new(2.0, 0.0, 0.0);
    assert!(near(
        skin[2].transform_point3(vertex_at_hand),
        2.0 * Vec3::Y
    ));
}

#[test]
fn blending_takes_the_shorter_arc() {
    let a = Pose {
        locals: vec![Transform {
            rotation: yaw(170.0),
            ..Transform::IDENTITY
        }],
    };
    // -170 degrees is 20 degrees past 170 the short way, through 180. The two quaternions as
    // made point into opposite half-spaces, so blending them straight would swing 340 degrees
    // the long way, through 0.
    assert!(yaw(170.0).dot(yaw(-170.0)) < 0.0);
    let b = Pose {
        locals: vec![Transform {
            translation: Vec3::new(2.0, 0.0, 0.0),
            rotation: yaw(-170.0),
            scale: Vec3::splat(3.0),
        }],
    };
    let mut out = Pose::default();
    Pose::blend(&a, &b, 0.5, &mut out).expect("same bone counts");
    assert!(
        same_turn(out.locals[0].rotation, yaw(180.0)),
        "{:?}",
        out.locals[0].rotation
    );
    assert!(near(out.locals[0].translation, Vec3::new(1.0, 0.0, 0.0)));
    assert!(near(out.locals[0].scale, Vec3::splat(2.0)));
    // The ends are the poses themselves.
    Pose::blend(&a, &b, 0.0, &mut out).expect("same bone counts");
    assert!(same_turn(out.locals[0].rotation, yaw(170.0)));
    Pose::blend(&a, &b, 1.0, &mut out).expect("same bone counts");
    assert!(same_turn(out.locals[0].rotation, yaw(-170.0)));
}

#[test]
fn a_pose_that_does_not_fit_is_refused() {
    let skeleton = arm();
    let short = Pose {
        locals: vec![Transform::IDENTITY; 2],
    };
    let mut out = Vec::new();
    let message = skin_matrices(&skeleton, &short, &mut out)
        .expect_err("two bones do not fit a three-bone skeleton")
        .to_string();
    assert!(
        message.contains("skeleton \"arm\", which has 3"),
        "{message}"
    );
    let mut blended = Pose::default();
    assert!(Pose::blend(&short, &skeleton.rest_pose(), 0.5, &mut blended).is_err());
}

#[test]
fn the_root_frame_places_a_posed_figure_last() {
    let arm = arm();
    // The model stands 5 m east and 1 m up, tipped a quarter turn about X.
    let root = Mat4::from_rotation_translation(
        Quat::from_rotation_x(90f32.to_radians()),
        Vec3::new(5.0, 0.0, 1.0),
    );
    let skeleton = Skeleton::new(
        "arm",
        arm.joints().to_vec(),
        arm.inverse_bind().to_vec(),
        root,
    )
    .expect("valid skeleton");
    let mut pose = skeleton.rest_pose();
    pose.locals[0].rotation = yaw(90.0);
    let mut skin = Vec::new();
    skin_matrices(&skeleton, &pose, &mut skin).expect("the pose fits");
    // A vertex bound at the hand: the turned shoulder carries it to 2 m north in the model,
    // and the root frame then tips that up and moves it: (5, 0, 1) + (0, 0, 2).
    let landed = skin[2].transform_point3(Vec3::new(2.0, 0.0, 0.0));
    assert!(near(landed, Vec3::new(5.0, 0.0, 3.0)), "{landed:?}");
}

/// A two-bone skeleton whose inverse binds undo its rest pose, the second's translation moved
/// `off` metres along X.
fn bound(off: f32) -> Skeleton {
    let joints = vec![
        joint("base", None, Vec3::new(0.0, 0.0, 1.0)),
        joint("top", Some(0), Vec3::new(0.0, 0.0, 0.5)),
    ];
    let unbound = Skeleton::new(
        "post",
        joints.clone(),
        vec![Mat4::IDENTITY; 2],
        Mat4::IDENTITY,
    )
    .expect("valid skeleton");
    let mut world = Vec::new();
    model_matrices(&unbound, &unbound.rest_pose(), &mut world).expect("the rest pose fits");
    let mut inverse_bind: Vec<Mat4> = world.iter().map(Mat4::inverse).collect();
    inverse_bind[1] = Mat4::from_translation(Vec3::new(off, 0.0, 0.0)) * inverse_bind[1];
    Skeleton::new("post", joints, inverse_bind, Mat4::IDENTITY).expect("valid skeleton")
}

#[test]
fn a_skeleton_whose_binds_undo_its_rest_is_bound_at_rest() {
    assert_eq!(check_bound_at_rest(&bound(0.0)), Ok(()));
    // Within the tolerance, as an f32 export rounds.
    assert_eq!(check_bound_at_rest(&bound(REST_TOLERANCE * 0.5)), Ok(()));
}

#[test]
fn a_bind_off_the_rest_is_refused_naming_the_bone() {
    let error = check_bound_at_rest(&bound(REST_TOLERANCE * 2.0)).expect_err("refused");
    assert_eq!(
        error.0,
        "the skin of \"post\" is bound in another pose than its skeleton's rest (the bone \
         \"top\" moves its vertices at rest): export it at the rest position"
    );
    // A root frame that its binds do not undo moves every bone: the first is named.
    let moved = Skeleton::new(
        "post",
        bound(0.0).joints().to_vec(),
        bound(0.0).inverse_bind().to_vec(),
        Mat4::from_translation(Vec3::new(0.0, 0.0, 1.0)),
    )
    .expect("valid skeleton");
    let error = check_bound_at_rest(&moved).expect_err("refused");
    assert!(error.0.contains("(the bone \"base\" moves"), "{error}");
}

/// A blend never carries a bone past either pose: `t` below 0 (or not a number) is the first,
/// above 1 the second, so a blend stays within the keys the reach of a pose is found from.
#[test]
fn a_blend_past_either_end_is_held_at_that_end() {
    let pose = |x: f32, scale: f32| Pose {
        locals: vec![Transform {
            translation: Vec3::new(x, 0.0, 0.0),
            rotation: yaw(x * 10.0),
            scale: Vec3::splat(scale),
        }],
    };
    let (a, b) = (pose(1.0, 1.0), pose(3.0, 2.0));
    let mut out = Pose::default();
    for (t, end) in [
        (-1.0, &a),
        (f32::NAN, &a),
        (f32::NEG_INFINITY, &a),
        (2.0, &b),
        (f32::INFINITY, &b),
    ] {
        Pose::blend(&a, &b, t, &mut out).expect("same bone counts");
        let got = out.locals[0];
        assert!(
            near(got.translation, end.locals[0].translation)
                && near(got.scale, end.locals[0].scale)
                && same_turn(got.rotation, end.locals[0].rotation),
            "a blend at {t} gave {got:?}"
        );
    }
}
