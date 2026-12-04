//! What a frame shows: a camera, the light, and the instances. A game fills a `Scene` from its
//! world every frame and hands it to the renderer; nothing here outlives the frame.
//!
//! Colours are linear light, the space the renderer adds light up in. A designer writes sRGB
//! (the numbers a colour picker shows); `srgb` turns those into linear.

use glam::{Mat4, Vec3};

use crate::camera::Camera;
use crate::shape::Shape;

/// One shape, placed, sized and coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub shape: Shape,
    /// From the shape's unit frame to the world (place, turn and size).
    pub model: Mat4,
    /// Linear colour.
    pub color: Vec3,
    /// 0 is lit by the sun and sky; 1 shows its colour as it is, a light of its own.
    pub glow: f32,
}

impl Instance {
    /// A shape at `model` in `color`, lit.
    pub fn new(shape: Shape, model: Mat4, color: Vec3) -> Instance {
        Instance {
            shape,
            model,
            color,
            glow: 0.0,
        }
    }

    /// The same, glowing by `glow` (0 to 1).
    pub fn glowing(mut self, glow: f32) -> Instance {
        self.glow = glow.clamp(0.0, 1.0);
        self
    }
}

/// The light: a sun from a direction, and a sky that lights from above and the ground's bounce
/// from below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Toward the sun (it need not be unit length).
    pub sun_direction: Vec3,
    pub sun: Vec3,
    pub sky: Vec3,
    pub ground: Vec3,
}

/// A frame's view.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub camera: Camera,
    pub light: Light,
    /// Behind everything.
    pub background: Vec3,
    pub instances: Vec<Instance>,
}

/// The linear colour of an sRGB colour written as `0xRRGGBB`.
pub fn srgb(hex: u32) -> Vec3 {
    let channel = |shift: u32| {
        let c = ((hex >> shift) & 0xff) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(channel(16), channel(8), channel(0))
}
