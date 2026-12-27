//! What is drawn, as plain data a game fills in each frame: `Toy` (camera, light, floor, `Part`s and
//! glass `Ball`s), the lettering over it (`Overlay`), and where on the picture it goes (`View`).
//! `renderer` draws these; nothing here touches the GPU.

use gfg_scene::Camera;
use glam::{Mat4, Quat, Vec3};

/// Marbles one view can hold: the shader's array.
pub const MOST_BALLS: usize = 8;

/// A mesh given to the renderer (`ToyRenderer::add`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshId(pub(crate) usize);

/// A mesh standing somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub mesh: MeshId,
    pub place: Mat4,
    /// Multiplies the mesh's own colours.
    pub tint: Vec3,
    /// 0 lit as it is, 1 its own colour in the dark, more to shine.
    pub glow: f32,
}

impl Part {
    pub fn new(mesh: MeshId, place: Mat4) -> Part {
        Part {
            mesh,
            place,
            tint: Vec3::ONE,
            glow: 0.0,
        }
    }
}

/// A glass marble.
#[derive(Clone, Copy, Debug)]
pub struct Ball {
    pub at: Vec3,
    pub turn: Quat,
    pub r: f32,
    /// Linear.
    pub color: Vec3,
    /// 0 to 1: lit from inside.
    pub glow: f32,
    /// A whole number: how its ribbon winds, so colour is not the only difference.
    pub pattern: f32,
    /// A point on the surface below it and which way that faces: what is seen through the glass.
    pub ground: (Vec3, Vec3),
}

/// Lamps one view can hold: the shader's array.
pub const MOST_LAMPS: usize = 16;

/// A small coloured light: it lights what is near it, casts no shadow and is not itself seen.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub at: Vec3,
    /// How far its light gets, metres.
    pub reach: f32,
    /// Linear, and as bright as it likes.
    pub color: Vec3,
}

/// A soft shine added over the picture, facing the eye: round a point, or along a line when its
/// ends differ. It is seen through whatever stands before it, as glare is.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub from: Vec3,
    pub to: Vec3,
    /// How far from the point or line it is gone.
    pub size: f32,
    pub color: Vec3,
}

/// What shines in a view (`ToyRenderer::set_lights`). Of more than `MOST_LAMPS` lamps the first
/// are lit.
#[derive(Clone, Debug, Default)]
pub struct Lights {
    pub lamps: Vec<Lamp>,
    pub glows: Vec<Glow>,
}

/// Parts drawn over the picture with a camera of their own: lettering.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub camera: Camera,
    pub parts: Vec<Part>,
}

/// One picture.
#[derive(Clone, Debug)]
pub struct Toy {
    pub camera: Camera,
    /// Toward the sun.
    pub sun_direction: Vec3,
    pub sun: Vec3,
    pub sky: Vec3,
    /// The floor's colour, which is also what is beyond it.
    pub background: Vec3,
    pub floor: f32,
    /// Heights between which things sink into the floor's colour.
    pub fade: (f32, f32),
    /// Where shadows are sharpest, and how far from it they reach.
    pub focus: Vec3,
    pub reach: f32,
    pub parts: Vec<Part>,
    pub balls: Vec<Ball>,
    pub overlay: Option<Overlay>,
}

/// A picture and its place in the widget, as shares of it from the top left: x, y, wide, high.
#[derive(Clone, Debug)]
pub struct View {
    pub toy: Toy,
    pub place: [f32; 4],
}

impl Overlay {
    /// Up the picture, square to the view.
    pub(crate) fn camera_up(&self) -> Vec3 {
        let toward = (self.camera.eye - self.camera.target).normalize_or(Vec3::Z);
        (Vec3::Z - toward * toward.z).normalize_or(Vec3::Y)
    }

    /// Lettering `wide` units across the picture at the origin, upright (x right, z up), facing
    /// the eye; `lean` tips the view for depth.
    pub fn facing(wide: f32, aspect: f32, lean: f32) -> Camera {
        let fov_y = 0.42f32;
        let far = wide / 2.0 / ((fov_y / 2.0).tan() * aspect.max(0.1));
        let away = Vec3::new(0.0, -1.0, -lean).normalize();
        Camera {
            eye: away * far,
            target: Vec3::ZERO,
            fov_y,
            near: far * 0.2,
            far: far * 3.0,
        }
    }
}

/// Puts a letter, which is cut in the x-y plane, upright for `Overlay::facing`.
pub fn upright() -> Quat {
    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
}
