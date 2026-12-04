// A face, by names (the game's content reads a file's form), bound to the small limb's two near bones;
// its controls lay their turns on a whole pose by slerp from rest, in name order, then its corrections at the
// product of their controls' values; a control at 0 and a far pose are left bit for bit; a value
// outside 0..1 is refused where it is set; each malformed face is refused naming the file, the
// control and the bone.

use gfg_anim::{Face, FaceControl, FaceCorrection, FaceTurn, Pose};
use glam::Quat;

use super::drive_tests::{index, limb};

const FILE: &str = "faces/test.json";

type Turns<'a> = &'a [(&'a str, [f32; 4])];

fn turns(turns: Turns) -> Vec<FaceTurn> {
    (turns.iter())
        .map(|(bone, turn)| FaceTurn {
            bone: bone.to_string(),
            turn: *turn,
        })
        .collect()
}

/// A face of `controls`, each with its bones' turns, and `corrections`.
fn face_of(controls: &[(&str, Turns)], corrections: &[(&[&str], Turns)]) -> Face {
    Face {
        file: FILE.to_string(),
        controls: (controls.iter())
            .map(|(name, t)| FaceControl {
                name: name.to_string(),
                turns: turns(t),
            })
            .collect(),
        corrections: (corrections.iter())
            .map(|(names, t)| FaceCorrection {
                controls: names.iter().map(|n| n.to_string()).collect(),
                turns: turns(t),
            })
            .collect(),
    }
}

/// A turn of `degrees` about X, as a file's `[x, y, z, w]`.
fn about_x(degrees: f32) -> [f32; 4] {
    let q = Quat::from_rotation_x(degrees.to_radians());
    [q.x, q.y, q.z, q.w]
}

/// jawOpen turns `twist` 30 degrees; eyeBlinkLeft turns `elbow_twist` and `twist` -20; their
/// correction turns `twist` 10, listed with the controls in file order (jawOpen first).
pub(super) fn test_face() -> Face {
    let (jaw, lid, fix) = (about_x(30.0), about_x(-20.0), about_x(10.0));
    face_of(
        &[
            ("jawOpen", &[("twist", jaw)]),
            ("eyeBlinkLeft", &[("elbow_twist", lid), ("twist", lid)]),
        ],
        &[(&["jawOpen", "eyeBlinkLeft"], &[("twist", fix)])],
    )
}

fn angle_between(a: Quat, b: Quat) -> f32 {
    (a.conjugate() * b)
        .normalize()
        .to_axis_angle()
        .1
        .to_degrees()
}

#[test]
fn a_full_control_lays_its_turn_on_and_half_of_it_at_a_half() {
    let skeleton = limb();
    let bound = test_face().bind(&skeleton).expect("binds");
    assert_eq!(bound.controls(), ["eyeBlinkLeft", "jawOpen"]);
    let twist = index(&skeleton, "twist");
    let rest = skeleton.rest_pose();
    let mut values = bound.rest();
    bound.set(&mut values, "jawOpen", 1.0).expect("sets");
    let mut pose = rest.clone();
    bound.apply(&values, &mut pose);
    let jaw = Quat::from_rotation_x(30f32.to_radians());
    assert!(pose.locals[twist]
        .rotation
        .abs_diff_eq(rest.locals[twist].rotation * jaw, 1e-6));
    bound.set(&mut values, "jawOpen", 0.5).expect("sets");
    let mut half = rest.clone();
    bound.apply(&values, &mut half);
    let turned = angle_between(rest.locals[twist].rotation, half.locals[twist].rotation);
    assert!(
        (turned - 15.0).abs() < 1e-3,
        "half of 30 degrees, got {turned}"
    );
    // Only the face's bones turn.
    for (bone, (a, b)) in rest.locals.iter().zip(&half.locals).enumerate() {
        if bone != twist {
            assert_eq!(a, b, "bone {bone} moved");
        }
    }
}

#[test]
fn controls_lay_on_in_name_order_then_corrections_at_the_product() {
    let skeleton = limb();
    let bound = test_face().bind(&skeleton).expect("binds");
    let twist = index(&skeleton, "twist");
    let mut values = bound.rest();
    bound.set(&mut values, "jawOpen", 1.0).expect("sets");
    bound.set(&mut values, "eyeBlinkLeft", 0.5).expect("sets");
    let mut pose = skeleton.rest_pose();
    bound.apply(&values, &mut pose);
    let rest = skeleton.rest_pose().locals[twist].rotation;
    let lid = Quat::IDENTITY.slerp(Quat::from_rotation_x((-20f32).to_radians()), 0.5);
    let jaw = Quat::from_rotation_x(30f32.to_radians());
    let fix = Quat::IDENTITY.slerp(Quat::from_rotation_x(10f32.to_radians()), 0.5);
    let expected = rest * lid * jaw * fix;
    assert!(
        pose.locals[twist].rotation.abs_diff_eq(expected, 1e-6),
        "{:?} against {expected:?}",
        pose.locals[twist].rotation
    );
}

#[test]
fn a_face_at_rest_and_a_far_pose_are_left_bit_for_bit() {
    let skeleton = limb();
    let bound = test_face().bind(&skeleton).expect("binds");
    let rest = skeleton.rest_pose();
    let mut pose = rest.clone();
    bound.apply(&bound.rest(), &mut pose);
    assert_eq!(pose, rest);
    let mut values = bound.rest();
    bound.set(&mut values, "jawOpen", 1.0).expect("sets");
    bound.set(&mut values, "eyeBlinkLeft", 1.0).expect("sets");
    let far = Pose {
        locals: rest.locals[..skeleton.far_len()].to_vec(),
    };
    let mut posed = far.clone();
    bound.apply(&values, &mut posed);
    assert_eq!(posed, far);
}

#[test]
fn a_value_outside_zero_to_one_or_an_unknown_control_is_refused_where_set() {
    let skeleton = limb();
    let bound = test_face().bind(&skeleton).expect("binds");
    let mut values = bound.rest();
    for bad in [1.5, -0.1, f32::NAN] {
        let error = bound.set(&mut values, "jawOpen", bad).expect_err("refused");
        assert!(
            error.0.contains("jawOpen") && error.0.contains(FILE),
            "{error}"
        );
    }
    assert_eq!(
        values,
        bound.rest(),
        "a refused value leaves the values as they were"
    );
    let error = bound.set(&mut values, "smile", 1.0).expect_err("refused");
    assert!(
        error.0.contains("\"smile\"") && error.0.contains("eyeBlinkLeft, jawOpen"),
        "{error}"
    );
}

fn refusal(face: Face) -> String {
    face.bind(&limb()).expect_err("refused").0
}

#[test]
fn each_malformed_face_is_refused_naming_the_file_the_control_and_the_bone() {
    let one = about_x(30.0);
    let cases = [
        (
            face_of(&[("jawOpen", &[("chin", one)])], &[]),
            vec!["jawOpen", "\"chin\"", "no bone"],
        ),
        (
            face_of(&[("jawOpen", &[("hand", one)])], &[]),
            vec!["jawOpen", "\"hand\"", "far bone"],
        ),
        (
            face_of(&[("jawOpen", &[("twist", [0.0, 0.0, 0.0, 2.0])])], &[]),
            vec!["jawOpen", "\"twist\"", "unit quaternion"],
        ),
        (
            face_of(&[("jawOpen", &[("twist", [f32::NAN, 0.0, 0.0, 1.0])])], &[]),
            vec!["jawOpen", "\"twist\"", "unit quaternion"],
        ),
        (
            face_of(
                &[("jawOpen", &[("twist", one)])],
                &[(&["jawOpen", "mouthClose"], &[("twist", one)])],
            ),
            vec!["correction 1", "\"mouthClose\"", "does not have"],
        ),
        (
            face_of(
                &[("jawOpen", &[("twist", one)])],
                &[(&["jawOpen"], &[("twist", one)])],
            ),
            vec!["correction 1", "fewer than two"],
        ),
        (
            face_of(
                &[
                    ("jawOpen", &[("twist", one)]),
                    ("mouthClose", &[("twist", one)]),
                ],
                &[(&["jawOpen", "jawOpen"], &[("twist", one)])],
            ),
            vec!["correction 1", "\"jawOpen\" twice"],
        ),
        (
            face_of(
                &[
                    ("jawOpen", &[("twist", one)]),
                    ("jawOpen", &[("twist", one)]),
                ],
                &[],
            ),
            vec!["\"jawOpen\" is listed twice"],
        ),
        (
            face_of(&[("jawOpen", &[])], &[]),
            vec!["jawOpen", "turns no bone"],
        ),
        (face_of(&[], &[]), vec!["no controls"]),
    ];
    for (face, words) in cases {
        let error = refusal(face);
        assert!(error.contains(FILE), "{error}");
        for word in words {
            assert!(error.contains(word), "{error} lacks {word}");
        }
    }
}

#[test]
fn a_turn_a_little_off_unit_length_binds_normalised() {
    let skeleton = limb();
    let [x, y, z, w] = about_x(30.0);
    let s = 1.0005;
    let face = face_of(
        &[("jawOpen", &[("twist", [x * s, y * s, z * s, w * s])])],
        &[],
    );
    let bound = face.bind(&skeleton).expect("binds");
    let mut values = bound.rest();
    bound.set(&mut values, "jawOpen", 1.0).expect("sets");
    let mut pose = skeleton.rest_pose();
    bound.apply(&values, &mut pose);
    let twist = index(&skeleton, "twist");
    assert!((pose.locals[twist].rotation.length() - 1.0).abs() < 1e-6);
}

#[test]
fn a_turn_given_the_long_sign_round_binds_to_one_sign_and_half_goes_the_short_way() {
    let skeleton = limb();
    let twist = index(&skeleton, "twist");
    // 40 degrees about X, written with w < 0 (the same turn, negated).
    let q = Quat::from_rotation_x(40f32.to_radians());
    let face = face_of(&[("jawOpen", &[("twist", [-q.x, -q.y, -q.z, -q.w])])], &[]);
    let bound = face.bind(&skeleton).expect("binds");
    let posed = |value: f32| {
        let mut values = bound.rest();
        bound.set(&mut values, "jawOpen", value).expect("sets");
        let mut pose = skeleton.rest_pose();
        bound.apply(&values, &mut pose);
        pose.locals[twist].rotation
    };
    let rest = skeleton.rest_pose().locals[twist].rotation;
    let half = angle_between(rest, posed(0.5));
    assert!(
        (half - 20.0).abs() < 1e-3,
        "half of 40 degrees the short way, got {half}"
    );
    // Just below full and full are one sign, so nothing reading the quaternion sees it flip.
    let (near, full) = (posed(1.0 - 1e-6), posed(1.0));
    assert!(
        near.dot(full) > 0.0,
        "{near:?} and {full:?} are of one sign"
    );
    assert!(
        full.abs_diff_eq(rest * q, 1e-6),
        "{full:?} against {:?}",
        rest * q
    );
}
