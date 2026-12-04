//! gfg-scene: a lean 3D scene for games played on phones. A `Scene` is a camera, a sun and a sky,
//! and a list of `Instance`s, each a built-in `Shape` (box, cylinder, dome, sphere, hexagonal
//! prism) or a textured
//! `Model` read from a glb, placed by a matrix and coloured (a model's colour multiplies its
//! own), with a glow share for lights that ignore the shading. A game reads its models once
//! (`Model::from_glb`), gives each to the renderer (`SceneRenderer::add_model`, answering a
//! `ModelId`), and builds the scene from its world every frame; `SceneRenderer` draws it inside
//! an agg-gui frame (`paint_scene`, from a widget's paint), through agg-gui-wgpu's custom render
//! hook. The renderer's `Style` says how: `Style::Lit`, smooth sun-and-sky shading (the
//! default), or `Style::Cel`, anime cel shading with dark outlines around every instance that
//! keeps one (`Instance::outline`).
//!
//! The renderer draws each shape's instances in one instanced draw, and each model's in one
//! instanced draw per part (textured, normal-mapped, its occlusion, roughness and metal read, and
//! its emissive glow), into an off-screen picture with depth that agg-gui then copies into the
//! frame. It uses only what WebGL2 has (vertex attributes for the instances, uniform buffers,
//! textures, 16-bit indices; no storage buffers and no compute), so it runs in every phone
//! browser.
//!
//! - `camera`: `Camera` (eye, target, lens) and `FollowCamera`, a north-up camera that follows
//!   a subject from a steep angle, leans ahead of where it moves, and widens to keep a given
//!   width of ground in view on a narrow (upright) screen; `FollowSpec` is its data.
//! - `shape`: `Shape` and the meshes the renderer builds for each (`Shape::mesh`).
//! - `style`: `Style`, `Cel` and `Outline`, and the cel shading every shader shares.
//! - `scene`: `Scene`, `Instance`, `Drawn` (a shape or a `ModelId`), `Light`, and `srgb`, a
//!   colour from the sRGB a designer writes into the linear light the renderer adds up.
//! - `model`: `Model::from_glb` and what it reads into (`ModelPart`, `ModelVertex`,
//!   `Material`, `Texture`), or `ModelError`; `model_read` reads a file's nodes and primitives,
//!   `texture` decodes its PNG and JPEG pictures and builds mip chains, `mesh_prep` computes
//!   tangents, splits a big primitive for 16-bit indices, and averages outline normals.
//! - `renderer`: `SceneRenderer`, the GPU side, and `paint_scene`; `batch` sorts a frame's
//!   instances into draws; `model_gpu` and `model.wgsl` are a model's pipeline, buffers and
//!   textures; `outline` and `outline.wgsl` the inverted-hull outline pass.

mod batch;
pub mod camera;
pub mod mesh_prep;
pub mod model;
mod model_gpu;
mod model_read;
mod outline;
pub mod renderer;
pub mod scene;
pub mod shape;
pub mod style;
pub mod texture;

pub use camera::{Camera, FollowCamera, FollowSpec};
pub use model::{Material, Model, ModelError, ModelPart, ModelVertex};
pub use renderer::{paint_scene, SceneRenderer};
pub use scene::{srgb, Drawn, Instance, Light, ModelId, Scene};
pub use shape::{Mesh, Shape};
pub use style::{Cel, Outline, Style};
pub use texture::{decode_jpeg, decode_png, Texture, MAX_TEXTURE_SIDE};
