// Twists of several sources: a twist bone that takes shares of more than one joint's roll turns
// by their sum, whatever order its sources are listed in; a twist of one source places its bone
// bit for bit where the turn by its share of that one twist, as `drive.rs`'s header states it,
// does; each source is read back with its own twist and share; and a twist that follows no
// bone, or one bone twice, is refused in words.

use glam::{Quat, Vec3};
use xrpg_anim::{Drivers, Pose, Transform};

use super::drive_tests::{
    about, axis_of, close, limb, rest, turned_by, twist, twist_of_all, HAND_AT,
};

/// The small limb's rest pose with the hand turned `hand` and the forearm rolled `forearm`
/// degrees about the limb's axis from their rests.
fn rolled(hand: f32, forearm: f32) -> Pose {
    let skeleton = limb();
    let axis = axis_of(&skeleton, "hand");
    let mut pose = skeleton.rest_pose();
    pose.locals[2].rotation = about(axis, hand) * rest(&skeleton, 2).rotation;
    pose.locals[1].rotation = rest(&skeleton, 1).rotation * about(axis, forearm);
    pose
}

#[test]
fn a_twist_of_two_sources_turns_by_the_sum_of_its_shares() {
    let skeleton = limb();
    let wrist = twist_of_all("elbow_twist", "hand", &[("hand", 0.75), ("forearm", -0.25)]);
    let drivers = Drivers::bind(&skeleton, &[wrist]).expect("the two-source twist binds");
    let axis = axis_of(&skeleton, "hand");
    for (hand, forearm, turn) in [(120.0, 0.0, 90.0), (0.0, 48.0, -12.0), (120.0, 48.0, 78.0)] {
        let mut pose = rolled(hand, forearm);
        drivers.drive(&mut pose);
        assert!(
            turned_by(&skeleton, &pose, "elbow_twist", axis, turn),
            "hand {hand}, forearm {forearm}: {:?}",
            pose.locals[6]
        );
        let reading = &drivers.read(&pose)[0];
        assert!(close(reading.turn_degrees, turn), "{reading:?}");
        // The parent first: it comes before the hand in the skeleton.
        let sources: Vec<(&str, f32)> = (reading.sources.iter())
            .map(|source| (source.bone.as_str(), source.share))
            .collect();
        assert_eq!(sources, [("forearm", -0.25), ("hand", 0.75)], "{reading:?}");
        assert!(
            close(reading.sources[0].twist_degrees, forearm),
            "{reading:?}"
        );
        assert!(close(reading.sources[1].twist_degrees, hand), "{reading:?}");
    }
}

#[test]
fn the_order_a_twist_lists_its_sources_in_changes_no_bit() {
    let skeleton = limb();
    let follows = [("hand", 0.4), ("forearm", -0.6)];
    let listed = |follows: &[(&str, f32)]| {
        Drivers::bind(&skeleton, &[twist_of_all("elbow_twist", "hand", follows)])
            .expect("the twist binds")
    };
    let (forward, backward) = (listed(&follows), listed(&[follows[1], follows[0]]));
    assert_eq!(forward, backward);
    for (hand, forearm) in [(37.0, -71.0), (165.0, 22.0), (-150.0, -40.0)] {
        let drive = |drivers: &Drivers| {
            let mut pose = rolled(hand, forearm);
            drivers.drive(&mut pose);
            bits(&pose.locals[6])
        };
        assert_eq!(drive(&forward), drive(&backward), "{hand}, {forearm}");
    }
}

/// A placement's bits: its translation, its scale and its rotation's x, y, z, w.
fn bits(t: &Transform) -> [u32; 10] {
    let (v, s, r) = (t.translation, t.scale, t.rotation);
    [v.x, v.y, v.z, s.x, s.y, s.z, r.x, r.y, r.z, r.w].map(f32::to_bits)
}

/// The twist, in radians, of `turn` about the unit `axis`, as the header of `drive.rs` states
/// it: the quaternion put in the `w ≥ 0` half (ties at `w == 0` to `p ≥ 0`), then
/// `2·atan2(p, w)`.
fn stated_twist(turn: Quat, axis: Vec3) -> f32 {
    let p = turn.x * axis.x + turn.y * axis.y + turn.z * axis.z;
    let w = turn.w;
    let flip = w < 0.0 || (w == 0.0 && p < 0.0);
    let (p, w) = if flip { (-p, -w) } else { (p, w) };
    2.0 * p.atan2(w.abs()) + 0.0
}

/// The placement a twist of one source gives `bone` (under `forearm`, along `hand`) in `pose`,
/// as the header states it: its rest turned by `R(axis, share·θ)` in the forearm's frame, with
/// `θ` the twist of `followed`'s turn from rest (`rest⁻¹·q` for the forearm itself, `q·rest⁻¹`
/// for the hand).
fn stated_placement(pose: &Pose, bone: usize, followed: usize, share: f32) -> Transform {
    let skeleton = limb();
    let reach = rest(&skeleton, 2).translation;
    let axis = reach / reach.length();
    let rest_turn = rest(&skeleton, followed).rotation.conjugate();
    let rotation = pose.locals[followed].rotation;
    let turn = if followed == 1 {
        rest_turn * rotation
    } else {
        rotation * rest_turn
    };
    let (sin, cos) = (share * stated_twist(turn, axis) * 0.5).sin_cos();
    let turn = Quat::from_xyzw(axis.x * sin, axis.y * sin, axis.z * sin, cos);
    let rest = rest(&skeleton, bone);
    Transform {
        translation: turn * rest.translation,
        rotation: turn * rest.rotation,
        scale: rest.scale,
    }
}

#[test]
fn a_twist_of_one_source_turns_its_bone_by_exactly_its_share_of_that_twist() {
    let skeleton = limb();
    let drivers = Drivers::bind(
        &skeleton,
        &[
            twist("twist", "hand", "hand", 0.5),
            twist("elbow_twist", "forearm", "hand", -0.5),
        ],
    )
    .expect("the twists bind");
    let axis = HAND_AT.normalize();
    let forearm = rest(&skeleton, 1).rotation;
    let swung = Quat::from_axis_angle(Vec3::new(0.0, 0.6, 0.8), 25f32.to_radians());
    // At rest (where the counter-turn's share of a zero twist is a negative zero), with a roll
    // and a swing of the hand and a roll of the forearm, and with both rolled back the other way.
    let cases = [
        (Quat::IDENTITY, forearm),
        (
            Quat::from_axis_angle(axis, 70f32.to_radians()) * swung,
            forearm * Quat::from_axis_angle(axis, 120f32.to_radians()),
        ),
        (
            Quat::from_axis_angle(axis, (-150f32).to_radians()),
            forearm * Quat::from_axis_angle(axis, (-40f32).to_radians()),
        ),
    ];
    for (hand, forearm) in cases {
        let mut pose = skeleton.rest_pose();
        pose.locals[2].rotation = hand;
        pose.locals[1].rotation = forearm;
        drivers.drive(&mut pose);
        assert_eq!(
            bits(&pose.locals[5]),
            bits(&stated_placement(&pose, 5, 2, 0.5)),
            "{hand:?}"
        );
        assert_eq!(
            bits(&pose.locals[6]),
            bits(&stated_placement(&pose, 6, 1, -0.5)),
            "{forearm:?}"
        );
    }
}

#[test]
fn a_twist_that_follows_no_bone_or_one_bone_twice_is_refused() {
    let refusal = |follows: &[(&str, f32)]| match Drivers::bind(
        &limb(),
        &[twist_of_all("elbow_twist", "hand", follows)],
    ) {
        Ok(_) => panic!("{follows:?} bound"),
        Err(error) => error.to_string(),
    };
    let cases: [(&[(&str, f32)], &str); 5] = [
        (&[], "bone \"elbow_twist\": it follows no bone"),
        (
            &[("hand", 0.5), ("forearm", -0.25), ("hand", 0.25)],
            "bone \"elbow_twist\": it follows \"hand\" twice",
        ),
        // Each source is held to what a single one is.
        (
            &[("forearm", -0.25), ("finger", 0.5)],
            "follows \"finger\", which is neither its parent \"forearm\" nor a child",
        ),
        (
            &[("hand", 0.75), ("forearm", -1.5)],
            "its share -1.5 is not a number from -1 to 1 (its share of \"forearm\")",
        ),
        (
            &[("forearm", -0.25), ("elbow_twist", 0.5)],
            "follows its own twist",
        ),
    ];
    for (follows, words) in cases {
        let refusal = refusal(follows);
        assert!(refusal.contains(words), "{follows:?}: {refusal}");
        assert!(refusal.starts_with("skeleton \"limb\""), "{refusal}");
    }
    let follows_a_driver = Drivers::bind(
        &limb(),
        &[
            twist("twist", "hand", "hand", 0.5),
            twist_of_all("elbow_twist", "hand", &[("hand", 0.5), ("twist", 0.5)]),
        ],
    )
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(
        follows_a_driver
            .contains("bone \"elbow_twist\": it follows \"twist\", which is itself driven"),
        "{follows_a_driver}"
    );
}
