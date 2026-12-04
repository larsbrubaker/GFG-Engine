//! Cameras. `Camera` is an eye looking at a target through a lens; `view_proj` is the matrix the
//! renderer draws with (right-handed, z up, depth 0 to 1 as wgpu wants).
//!
//! `FollowCamera` keeps a moving subject in view the way a top-down action game wants: it looks
//! down from the south at a steep pitch, so north is always up the screen and the screen never
//! turns; it leans ahead of the subject by where the subject will be a moment from now, so the
//! player sees what is coming; it sits the subject a little below the screen's centre (more
//! ground ahead than behind); and it eases toward all that rather than snapping, so a sudden
//! turn does not jolt the view. On a narrow screen (a phone held upright) it backs away until
//! at least `min_half_width` metres of ground show either side of the subject.

use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// An eye looking at a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    /// The lens's vertical field of view, radians.
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    /// The matrix from the world to the screen for a picture `aspect` wide per unit high.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        };
        let view = Mat4::look_at_rh(self.eye, self.target, Vec3::Z);
        let proj = Mat4::perspective_rh(self.fov_y, aspect, self.near, self.far);
        proj * view
    }
}

/// How a `FollowCamera` frames its subject: a game's data.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowSpec {
    /// How steeply it looks down, degrees above the horizon (90 is straight down).
    pub pitch_degrees: f32,
    /// From the eye to the point it looks at, metres.
    pub distance: f32,
    /// The lens's vertical field of view, degrees.
    pub fov_degrees: f32,
    /// How far ahead it leans, in seconds of the subject's velocity.
    pub look_ahead: f32,
    /// How far north of the subject it looks, metres, so the subject sits below the centre.
    pub lift: f32,
    /// How quickly it catches up, per second (higher is snappier).
    pub smoothing: f32,
    /// The least ground that shows either side of the subject, metres, however narrow the
    /// screen.
    pub min_half_width: f32,
}

impl FollowSpec {
    /// A refusal in words when a setting cannot work.
    pub fn check(&self) -> Result<(), String> {
        if !(self.pitch_degrees > 5.0 && self.pitch_degrees <= 90.0) {
            return Err("a follow camera's pitch must be above 5 and at most 90 degrees".into());
        }
        if !(self.fov_degrees > 5.0 && self.fov_degrees < 150.0) {
            return Err("a follow camera's field of view must be between 5 and 150 degrees".into());
        }
        for (name, v) in [
            ("distance", self.distance),
            ("smoothing", self.smoothing),
            ("least half width", self.min_half_width),
        ] {
            if !(v.is_finite() && v > 0.0) {
                return Err(format!("a follow camera's {name} must be above 0, not {v}"));
            }
        }
        for (name, v) in [("look ahead", self.look_ahead), ("lift", self.lift)] {
            if !v.is_finite() {
                return Err(format!("a follow camera's {name} must be a number"));
            }
        }
        Ok(())
    }
}

/// A camera that follows a subject (see the module header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowCamera {
    spec: FollowSpec,
    focus: Vec3,
}

impl FollowCamera {
    /// Already settled on a subject standing at `subject`.
    pub fn new(spec: FollowSpec, subject: Vec3) -> FollowCamera {
        FollowCamera {
            spec,
            focus: subject + Vec3::new(0.0, spec.lift, 0.0),
        }
    }

    /// The point it looks at now.
    pub fn focus(&self) -> Vec3 {
        self.focus
    }

    /// Eases on by `dt` seconds toward a subject at `subject` moving at `velocity` (metres a
    /// second, east and north).
    pub fn update(&mut self, dt: f32, subject: Vec3, velocity: Vec2) {
        let want = subject
            + (velocity * self.spec.look_ahead).extend(0.0)
            + Vec3::new(0.0, self.spec.lift, 0.0);
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let k = 1.0 - (-self.spec.smoothing * dt).exp();
        self.focus += (want - self.focus) * k;
    }

    /// The camera for a picture `aspect` wide per unit high.
    pub fn camera(&self, aspect: f32) -> Camera {
        let fov_y = self.spec.fov_degrees.to_radians();
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        };
        // Half the picture's width at the focus's distance is distance * tan(fov/2) * aspect.
        let half_width_per_metre = (fov_y * 0.5).tan() * aspect;
        let distance = self
            .spec
            .distance
            .max(self.spec.min_half_width / half_width_per_metre);
        let pitch = self.spec.pitch_degrees.to_radians();
        // From the south (so north is up the screen), above.
        let back = Vec3::new(0.0, -pitch.cos(), pitch.sin());
        // Straight down needs a hair of tilt so "up the screen" stays north.
        let back = if pitch.cos() < 1e-3 {
            Vec3::new(0.0, -1e-3, 1.0).normalize()
        } else {
            back
        };
        Camera {
            eye: self.focus + back * distance,
            target: self.focus,
            fov_y,
            near: (distance * 0.05).max(0.05),
            far: distance * 6.0 + 50.0,
        }
    }
}
