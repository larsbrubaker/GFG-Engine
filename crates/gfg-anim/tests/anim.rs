// Test area: the animation runtime: skeletons checked when made, clips bound and sampled into
// poses, poses blended and turned into skin matrices. The helpers here build the small skeletons
// and clips the tests share.

#[path = "anim/aim_tests.rs"]
mod aim_tests;
#[path = "anim/drive_source_tests.rs"]
mod drive_source_tests;
#[path = "anim/drive_tests.rs"]
mod drive_tests;
#[path = "anim/event_tests.rs"]
mod event_tests;
#[path = "anim/face_clip_tests.rs"]
mod face_clip_tests;
#[path = "anim/face_tests.rs"]
mod face_tests;
#[path = "anim/gltf_refusal_tests.rs"]
mod gltf_refusal_tests;
#[path = "anim/gltf_tests.rs"]
mod gltf_tests;
#[path = "anim/handle_tests.rs"]
mod handle_tests;
#[path = "anim/kept_tests.rs"]
mod kept_tests;
#[path = "anim/legs_clearance_tests.rs"]
mod legs_clearance_tests;
#[path = "anim/legs_tests.rs"]
mod legs_tests;
#[path = "anim/limb_tests.rs"]
mod limb_tests;
#[path = "anim/pose_tests.rs"]
mod pose_tests;
#[path = "anim/pose_undo_tests.rs"]
mod pose_undo_tests;
#[path = "anim/posture_tests.rs"]
mod posture_tests;
#[path = "anim/reach_tests.rs"]
mod reach_tests;
#[path = "anim/sample_tests.rs"]
mod sample_tests;
#[path = "anim/skeleton_tests.rs"]
mod skeleton_tests;
#[path = "anim/skeleton_tier_tests.rs"]
mod skeleton_tier_tests;
#[path = "anim/skin_weight_tests.rs"]
mod skin_weight_tests;
#[path = "anim/test_glb.rs"]
mod test_glb;
#[path = "anim/travel_tests.rs"]
mod travel_tests;

use gfg_anim::{Channel, Interpolation, Joint, Skeleton, Transform, GLTF_TO_GAME};
use glam::{Mat4, Quat, Vec3};

/// A bone at `translation` from its parent, unturned.
pub fn joint(name: &str, parent: Option<u16>, translation: Vec3) -> Joint {
    Joint {
        name: name.to_string(),
        parent,
        rest: Transform {
            translation,
            ..Transform::IDENTITY
        },
    }
}

/// A three-bone arm along +X: shoulder at the origin, elbow 1 m out, hand 1 m further, with the
/// inverse bind matrices of that rest pose and no root frame.
pub fn arm() -> Skeleton {
    let joints = vec![
        joint("shoulder", None, Vec3::ZERO),
        joint("elbow", Some(0), Vec3::X),
        joint("hand", Some(1), Vec3::X),
    ];
    let inverse_bind = vec![
        Mat4::IDENTITY,
        Mat4::from_translation(-Vec3::X),
        Mat4::from_translation(-2.0 * Vec3::X),
    ];
    Skeleton::new("arm", joints, inverse_bind, Mat4::IDENTITY).expect("the arm is a valid skeleton")
}

/// A channel of the given keys.
pub fn channel<T>(keys: &[(f32, T)], interpolation: Interpolation) -> Channel<T>
where
    T: Copy,
{
    Channel {
        times: keys.iter().map(|(time, _)| *time).collect(),
        values: keys.iter().map(|(_, value)| *value).collect(),
        interpolation,
    }
}

/// A turn of `degrees` about Z (up).
pub fn yaw(degrees: f32) -> Quat {
    Quat::from_rotation_z(degrees.to_radians())
}

/// Whether two vectors agree to within a millionth of a metre or so.
pub fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-5
}

/// Whether two quaternions are the same turn (a quaternion and its negation are).
pub fn same_turn(a: Quat, b: Quat) -> bool {
    a.dot(b).abs() > 1.0 - 1e-6
}

/// A chain of `bones` bones, each `length` up glTF's Y from its parent and turned 0.05 rad about
/// its Z, under an armature scaled by `armature_scale`, with the root frame and inverse binds
/// made the way the glb reader makes them: the root the turn into the game's axes times the
/// armature, each bind the inverse of the bone's rest placement in the scene times the turn back.
pub fn chain(bones: usize, length: f32, armature_scale: f32) -> Skeleton {
    let armature = Mat4::from_scale(Vec3::splat(armature_scale));
    let rest = Transform {
        translation: Vec3::new(0.0, length, 0.0),
        rotation: Quat::from_rotation_z(0.05),
        scale: Vec3::ONE,
    };
    let mut joints = Vec::with_capacity(bones);
    let mut inverse_bind = Vec::with_capacity(bones);
    let mut placed = armature;
    for bone in 0..bones {
        joints.push(Joint {
            name: format!("bone {bone}"),
            parent: bone.checked_sub(1).map(|parent| parent as u16),
            rest,
        });
        placed *= rest.to_mat4();
        inverse_bind.push(placed.inverse() * GLTF_TO_GAME.inverse());
    }
    Skeleton::new("chain", joints, inverse_bind, GLTF_TO_GAME * armature)
        .expect("the chain is a valid skeleton")
}
