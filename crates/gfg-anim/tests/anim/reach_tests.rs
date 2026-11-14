// How far a skeleton's poses can carry a vertex (`joint_reach`): down a hand-built chain each
// bone's reach is its parent's plus the parent's scale times the longest its own translation
// gets at rest or in any key, its scale the product of the largest scales down the chain; a
// root's translation key lifts every reach by its distance from the root's rest; and a vertex's
// bound is its bone's reach plus its scale times how far from the bone's joint the vertex sits,
// stretched by the most the root frame stretches any way (an uneven or sheared one too).

use glam::{Mat4, Quat, Vec3, Vec4};
use xrpg_anim::{
    joint_reach, skin_matrices, BoundClip, Clip, Interpolation, JointReach, Skeleton, Track,
};

use super::{channel, joint};

/// Hips a metre up, a spine half a metre above them, a head 0.3 m to the side of the spine, with
/// the inverse binds of that rest and no root frame.
fn body() -> Skeleton {
    let joints = vec![
        joint("hips", None, Vec3::new(0.0, 0.0, 1.0)),
        joint("spine", Some(0), Vec3::new(0.0, 0.0, 0.5)),
        joint("head", Some(1), Vec3::new(0.3, 0.0, 0.0)),
    ];
    let binds = [
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(0.0, 0.0, 1.5),
        Vec3::new(0.3, 0.0, 1.5),
    ];
    let inverse_bind = binds
        .iter()
        .map(|at| Mat4::from_translation(-*at))
        .collect();
    Skeleton::new("body", joints, inverse_bind, Mat4::IDENTITY).expect("a valid skeleton")
}

fn track(joint: &str, translation: Option<Vec3>, scale: Option<f32>) -> Track {
    Track {
        joint: joint.to_string(),
        translation: translation.map(|t| channel(&[(0.0, t)], Interpolation::Step)),
        rotation: None,
        scale: scale.map(|s| channel(&[(0.0, Vec3::splat(s))], Interpolation::Step)),
    }
}

fn clip(tracks: Vec<Track>) -> BoundClip {
    let clip = Clip {
        name: "test".to_string(),
        duration: 1.0,
        tracks,
    };
    clip.bind(&body()).expect("the clip binds")
}

fn reaches(offsets: [f32; 3], scales: [f32; 3]) -> Vec<JointReach> {
    offsets
        .into_iter()
        .zip(scales)
        .map(|(offset, scale)| JointReach { offset, scale })
        .collect()
}

#[test]
fn a_chains_reach_adds_each_bones_longest_translation_scaled_by_its_parents() {
    let skeleton = body();
    let at_rest = joint_reach(&skeleton, []);
    assert_eq!(at_rest.joints(), reaches([0.0, 0.5, 0.8], [1.0; 3]));
    assert_eq!(
        at_rest.centre(),
        Vec3::new(0.0, 0.0, 1.0),
        "measured from the hips at rest"
    );

    // The spine stretched to 0.8 m and the hips doubled in one clip, the head held at 0.2 m (less
    // than its rest) in another: the rest and every key count, the longest wins.
    let stretch = clip(vec![
        track("spine", Some(Vec3::new(0.0, 0.0, 0.8)), None),
        track("hips", None, Some(2.0)),
    ]);
    let shrink = clip(vec![track("head", Some(Vec3::new(0.2, 0.0, 0.0)), None)]);
    let posed = joint_reach(&skeleton, [&stretch, &shrink]);
    assert_eq!(posed.joints(), reaches([0.0, 1.6, 2.2], [2.0; 3]));

    // A vertex 0.1 m beside the head's joint: the head's reach and its scale times 0.1 m.
    let beside_head = Vec3::new(0.4, 0.0, 1.5);
    let bound = posed.of_point(&skeleton, 2, beside_head).expect("the head");
    assert!((bound - (2.2 + 2.0 * 0.1)).abs() < 1e-5, "{bound}");
    assert_eq!(
        posed.of_point(&skeleton, 3, beside_head),
        None,
        "no fourth bone"
    );
}

#[test]
fn a_root_key_a_metre_from_its_rest_lifts_every_reach_by_a_metre() {
    let skeleton = body();
    let leap = clip(vec![track("hips", Some(Vec3::new(0.0, 0.0, 2.0)), None)]);
    let reach = joint_reach(&skeleton, [&leap]);
    assert_eq!(reach.joints(), reaches([1.0, 1.5, 1.8], [1.0; 3]));
    assert_eq!(
        reach.centre(),
        Vec3::new(0.0, 0.0, 1.0),
        "still from the hips at rest"
    );
}

#[test]
fn a_root_frame_carries_the_centre_and_stretches_the_bound() {
    let joints = vec![joint("hips", None, Vec3::new(0.0, 1.0, 0.0))];
    let root = Mat4::from_scale(Vec3::splat(2.0)) * Mat4::from_rotation_x(1.0);
    let bind = (root * Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0))).inverse();
    let skeleton = Skeleton::new("scaled", joints, vec![bind], root).expect("valid");
    let reach = joint_reach(&skeleton, []);
    let centre = root.transform_point3(Vec3::new(0.0, 1.0, 0.0));
    assert!((reach.centre() - centre).length() < 1e-5);
    // A vertex 0.6 m from the hips in the model is 0.3 m from them in the bone's own space,
    // which the root's doubling carries back to 0.6 m.
    let vertex = centre + Vec3::new(0.6, 0.0, 0.0);
    let bound = reach.of_point(&skeleton, 0, vertex).expect("the hips");
    assert!((bound - 0.6).abs() < 1e-5, "{bound}");
}

/// A root frame that stretches some ways more than others (scaled unevenly, or sheared): a
/// vertex turned toward the way it stretches most lands no further out than its bound, so the
/// bound takes the root's largest stretch, not one column's.
#[test]
fn an_uneven_or_sheared_root_frame_stretches_the_bound_by_its_most() {
    let shear = Mat4::from_cols(Vec4::X, Vec4::new(1.0, 1.0, 0.0, 0.0), Vec4::Z, Vec4::W);
    let roots = [
        Mat4::from_scale(Vec3::new(2.0, 0.5, 1.0)),
        Mat4::from_scale(Vec3::new(0.5, 2.0, 1.0)),
        shear,
    ];
    for root in roots {
        let joints = vec![joint("hips", None, Vec3::ZERO)];
        let skeleton = Skeleton::new("stretched", joints, vec![root.inverse()], root)
            .expect("a valid skeleton");
        let reach = joint_reach(&skeleton, []);
        // A vertex a metre along the bone's own X, at rest where the root frame puts it.
        let vertex = root.transform_point3(Vec3::X);
        let bound = reach.of_point(&skeleton, 0, vertex).expect("the hips");
        let mut furthest = 0.0f32;
        for step in 0..2000 {
            // Directions spread over the sphere (a golden-angle spiral).
            let z = 1.0 - 2.0 * (step as f32 + 0.5) / 2000.0;
            let around = step as f32 * 2.399_963;
            let side = (1.0 - z * z).sqrt();
            let toward = Vec3::new(side * around.cos(), side * around.sin(), z);
            let mut pose = skeleton.rest_pose();
            pose.locals[0].rotation = Quat::from_rotation_arc(Vec3::X, toward);
            let mut skin = Vec::new();
            skin_matrices(&skeleton, &pose, &mut skin).expect("the pose fits");
            let landed = skin[0].transform_point3(vertex) - reach.centre();
            furthest = furthest.max(landed.length());
        }
        assert!(
            furthest <= bound + 1e-4,
            "under {root}: a vertex turned lands {furthest} out, past its bound {bound}"
        );
        assert!(
            furthest > 1.5,
            "turned toward the stretch it lands {furthest} out"
        );
    }
}
