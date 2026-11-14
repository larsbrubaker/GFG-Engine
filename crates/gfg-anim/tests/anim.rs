// Test area: the animation runtime: skeletons checked when made, clips bound and sampled into
// poses, poses blended and turned into skin matrices. The helpers here build the small skeletons
// and clips the tests share.

#[path = "anim/pose_tests.rs"]
mod pose_tests;
#[path = "anim/sample_tests.rs"]
mod sample_tests;
#[path = "anim/skeleton_tests.rs"]
mod skeleton_tests;

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{Channel, Interpolation, Joint, Skeleton, Transform};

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
