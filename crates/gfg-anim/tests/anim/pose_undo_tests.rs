// A palette undone back into its pose (`Pose::from_skin_matrices`): a pose of every bone and of
// the far tier alone, under a scaled and turned root frame and with a bone scaled unevenly, come
// back as posed, and so does one whose bones a death clip has shrunk evenly to a thousandth and a
// millionth, their turns and scales exact, down to the limit of about 2e-13 of a bone's size; a
// palette of neither tier's length, one with a bone at no size, one with a bone squashed flat and
// one that is not numbers are refused, naming why.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{model_matrices, skin_matrices, Pose, Skeleton, Transform};

use super::{joint, near, same_turn, yaw};

/// A four-bone chain, the last near, under a root frame scaled by a half and turned, with the
/// inverse binds of its rest.
fn chain() -> Skeleton {
    let joints = vec![
        joint("hips", None, Vec3::new(0.0, 0.0, 1.0)),
        joint("spine", Some(0), Vec3::new(0.0, 0.1, 0.4)),
        joint("arm", Some(1), Vec3::new(0.3, 0.0, 0.2)),
        joint("twist", Some(2), Vec3::new(0.25, 0.0, 0.0)),
    ];
    let unbound = Skeleton::tiered(
        "chain",
        joints.clone(),
        3,
        vec![Mat4::IDENTITY; 4],
        Mat4::IDENTITY,
    )
    .expect("valid skeleton");
    let mut world = Vec::new();
    model_matrices(&unbound, &unbound.rest_pose(), &mut world).expect("the rest pose fits");
    let inverse_bind: Vec<Mat4> = world.iter().map(Mat4::inverse).collect();
    let root = Mat4::from_scale_rotation_translation(
        Vec3::splat(0.5),
        Quat::from_rotation_x(1.2),
        Vec3::new(1.0, -2.0, 3.0),
    );
    Skeleton::tiered("chain", joints, 3, inverse_bind, root).expect("valid skeleton")
}

/// A pose of `chain` with every bone turned and moved, the arm scaled unevenly.
fn posed() -> Pose {
    let at = |translation: Vec3, rotation: Quat, scale: Vec3| Transform {
        translation,
        rotation,
        scale,
    };
    Pose {
        locals: vec![
            at(Vec3::new(0.2, 0.1, 1.0), yaw(40.0), Vec3::ONE),
            at(
                Vec3::new(0.0, 0.1, 0.4),
                Quat::from_rotation_x(0.7),
                Vec3::ONE,
            ),
            at(
                Vec3::new(0.3, 0.0, 0.2),
                Quat::from_rotation_y(-0.9) * yaw(15.0),
                Vec3::new(1.0, 1.3, 0.8),
            ),
            at(
                Vec3::new(0.25, 0.0, 0.0),
                Quat::from_rotation_x(2.1),
                Vec3::ONE,
            ),
        ],
    }
}

fn assert_undone(back: &Pose, pose: &Pose) {
    assert_eq!(back.locals.len(), pose.locals.len());
    for (k, (b, p)) in back.locals.iter().zip(&pose.locals).enumerate() {
        assert!(near(b.translation, p.translation), "bone {k}: {b:?} {p:?}");
        assert!(same_turn(b.rotation, p.rotation), "bone {k}: {b:?} {p:?}");
        assert!(near(b.scale, p.scale), "bone {k}: {b:?} {p:?}");
    }
}

#[test]
fn a_palette_undoes_to_the_pose_it_was_skinned_from_at_either_tier() {
    let skeleton = chain();
    let pose = posed();
    let mut palette = Vec::new();
    skin_matrices(&skeleton, &pose, &mut palette).expect("the pose fits");
    let back = Pose::from_skin_matrices(&skeleton, &palette).expect("undone");
    assert_undone(&back, &pose);

    let far = Pose {
        locals: pose.locals[..3].to_vec(),
    };
    skin_matrices(&skeleton, &far, &mut palette).expect("the far pose fits");
    let back = Pose::from_skin_matrices(&skeleton, &palette).expect("undone");
    assert_undone(&back, &far);
}

#[test]
fn a_bone_shrunk_evenly_toward_nothing_reads_back_its_turn_and_scale() {
    // As a death clip vanishes a body: the spine shrunk to a millionth and turned 60 degrees,
    // the arm under it a thousandth of that, so it stands at a billionth in the skeleton's space.
    let skeleton = chain();
    let mut pose = posed();
    pose.locals[1].rotation = Quat::from_rotation_x(60f32.to_radians());
    pose.locals[1].scale = Vec3::splat(1e-6);
    pose.locals[2].scale = Vec3::splat(1e-3);
    let mut palette = Vec::new();
    skin_matrices(&skeleton, &pose, &mut palette).expect("the pose fits");
    let back = Pose::from_skin_matrices(&skeleton, &palette).expect("a shrunk body undoes");
    let degrees = (back.locals[1].rotation)
        .angle_between(Quat::IDENTITY)
        .to_degrees();
    assert!(
        (degrees - 60.0).abs() < 1e-3,
        "the spine turns {degrees} degrees"
    );
    // Every turn reads back, and every scale to its own size, not merely to within a millionth
    // of nothing. An offset under a shrunk parent is drawn shrunk with it, so it holds to the
    // precision of where it is drawn: within a hundredth of a millimetre once shrunk.
    let mut parent_size = 1.0f32;
    for (k, (b, p)) in back.locals.iter().zip(&pose.locals).enumerate() {
        assert!(same_turn(b.rotation, p.rotation), "bone {k}: {b:?} {p:?}");
        let scaled = (b.scale / p.scale - Vec3::ONE).abs().max_element();
        assert!(scaled < 1e-4, "bone {k}: {b:?} {p:?}");
        let drawn_off = (b.translation - p.translation).length() * parent_size;
        assert!(
            drawn_off < 1e-5,
            "bone {k}'s offset is drawn {drawn_off} m off"
        );
        parent_size *= p.scale.x;
    }
    // The limit: an even shrink's determinant is its size cubed, normal in f32 down to about
    // 2e-13 of its size. The spine at 1e-12 (checked in the skeleton's space, the root frame
    // taken back out first, so its determinant is 1e-36) still reads its turn; at 1e-14 its
    // determinant leaves the normal range and it is refused at no size. The arm
    // under it stands at its own size, so the spine is the smallest bone.
    pose.locals[2].scale = Vec3::ONE;
    pose.locals[1].scale = Vec3::splat(1e-12);
    skin_matrices(&skeleton, &pose, &mut palette).expect("the pose fits");
    let back = Pose::from_skin_matrices(&skeleton, &palette).expect("a spine at 1e-12 undoes");
    assert!(
        same_turn(back.locals[1].rotation, pose.locals[1].rotation),
        "{back:?}"
    );
    pose.locals[1].scale = Vec3::splat(1e-14);
    skin_matrices(&skeleton, &pose, &mut palette).expect("the pose fits");
    let why = Pose::from_skin_matrices(&skeleton, &palette).expect_err("a spine at 1e-14");
    assert!(
        why.0.contains("bone \"spine\"") && why.0.contains("at no size"),
        "{why}"
    );
}

#[test]
fn a_palette_that_cannot_be_undone_is_refused() {
    let skeleton = chain();
    let mut palette = Vec::new();
    skin_matrices(&skeleton, &posed(), &mut palette).expect("the pose fits");

    let why = Pose::from_skin_matrices(&skeleton, &palette[..2]).expect_err("two bones");
    assert!(why.0.contains("a palette of 2 bones"), "{why}");
    assert!(why.0.contains("\"chain\""), "{why}");

    let mut vanished = posed();
    vanished.locals[1].scale = Vec3::ZERO;
    skin_matrices(&skeleton, &vanished, &mut palette).expect("the pose fits");
    let why = Pose::from_skin_matrices(&skeleton, &palette).expect_err("a spine at no size");
    assert!(why.0.contains("bone \"spine\""), "{why}");
    assert!(why.0.contains("at no size"), "{why}");

    let mut squashed = posed();
    squashed.locals[1].scale = Vec3::new(1.0, 1.0, 1e-4);
    skin_matrices(&skeleton, &squashed, &mut palette).expect("the pose fits");
    let why = Pose::from_skin_matrices(&skeleton, &palette).expect_err("a squashed spine");
    assert!(why.0.contains("bone \"spine\""), "{why}");
    assert!(why.0.contains("squashes the bone flat"), "{why}");

    skin_matrices(&skeleton, &posed(), &mut palette).expect("the pose fits");
    palette[3].x_axis.x = f32::NAN;
    let why = Pose::from_skin_matrices(&skeleton, &palette).expect_err("not numbers");
    assert!(why.0.contains("bone \"twist\""), "{why}");
    assert!(why.0.contains("not finite"), "{why}");
}
