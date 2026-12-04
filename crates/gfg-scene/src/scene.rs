//! What a frame shows: a camera, the light, and the instances. A game fills a `Scene` from its
//! world every frame and hands it to the renderer; nothing here outlives the frame.
//!
//! An instance draws a built-in `Shape` or a model the renderer was given (`Drawn`), the two
//! side by side in one list: a model is named by the `ModelId` `SceneRenderer::add_model` gave.
//!
//! How the frame is shaded, plain or cel with outlines, is the renderer's `Style`
//! (`SceneRenderer::set_style`); an instance only says whether it takes an outline
//! (`Instance::outline`), so ground, glows and effects can go without.
//!
//! Colours are linear light, the space the renderer adds light up in. A designer writes sRGB
//! (the numbers a colour picker shows); `srgb` turns those into linear.

use glam::{Mat4, Vec3};

use crate::camera::Camera;
use crate::shape::Shape;

/// A model the renderer holds, as `SceneRenderer::add_model` named it. An instance naming a
/// model its renderer does not hold draws nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModelId(pub u32);

/// What an instance draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawn {
    /// A built-in shape, one unit across (`Shape`).
    Shape(Shape),
    /// A textured model, in its file's metres.
    Model(ModelId),
}

impl From<Shape> for Drawn {
    fn from(shape: Shape) -> Drawn {
        Drawn::Shape(shape)
    }
}

impl From<ModelId> for Drawn {
    fn from(id: ModelId) -> Drawn {
        Drawn::Model(id)
    }
}

/// One shape or model, placed, sized and coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub drawn: Drawn,
    /// From the shape's unit frame (or the model's own) to the world (place, turn and size).
    pub model: Mat4,
    /// Linear colour: a shape's colour, or what a model's own colours are multiplied by (white
    /// shows them as they are).
    pub color: Vec3,
    /// 0 is lit by the sun and sky; 1 shows its colour as it is, a light of its own.
    pub glow: f32,
    /// Whether the style's outline is drawn around it (when the style draws one): true but for
    /// what should not stand out, such as ground tiles, glows and effects.
    pub outline: bool,
}

impl Instance {
    /// A shape (or a model) at `model` in `color`, lit, outlined when the style outlines.
    pub fn new(drawn: impl Into<Drawn>, model: Mat4, color: Vec3) -> Instance {
        Instance {
            drawn: drawn.into(),
            model,
            color,
            glow: 0.0,
            outline: true,
        }
    }

    /// A model at `model` in its own colours, lit.
    pub fn of_model(id: ModelId, model: Mat4) -> Instance {
        Instance::new(id, model, Vec3::ONE)
    }

    /// The same, glowing by `glow` (0 to 1).
    pub fn glowing(mut self, glow: f32) -> Instance {
        self.glow = glow.clamp(0.0, 1.0);
        self
    }

    /// The same, with no outline drawn around it.
    pub fn without_outline(mut self) -> Instance {
        self.outline = false;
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
