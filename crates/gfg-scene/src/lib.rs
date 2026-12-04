//! gfg-scene: a lean 3D scene for games played on phones. A `Scene` is a camera, a sun and a sky,
//! and a list of `Instance`s: built-in `Shape`s (box, cylinder, dome), each placed by a matrix
//! and coloured, with a glow share for lights that ignore the shading. A game builds the scene
//! from its world every frame; `SceneRenderer` draws it inside an agg-gui frame
//! (`paint_scene`, from a widget's paint), through agg-gui-wgpu's custom render hook.
//!
//! The renderer draws each shape's instances in one instanced draw, into an off-screen picture
//! with depth that agg-gui then copies into the frame. It uses only what WebGL2 has (vertex
//! attributes for the instances, one uniform buffer, no storage buffers and no compute), so it
//! runs in every phone browser.
//!
//! - `camera`: `Camera` (eye, target, lens) and `FollowCamera`, a north-up camera that follows
//!   a subject from a steep angle, leans ahead of where it moves, and widens to keep a given
//!   width of ground in view on a narrow (upright) screen; `FollowSpec` is its data.
//! - `shape`: `Shape` and the meshes the renderer builds for each (`Shape::mesh`).
//! - `scene`: `Scene`, `Instance`, `Light`, and `srgb`, a colour from the sRGB a designer
//!   writes into the linear light the renderer adds up.
//! - `renderer`: `SceneRenderer`, the GPU side, and `paint_scene`.

pub mod camera;
pub mod renderer;
pub mod scene;
pub mod shape;

pub use camera::{Camera, FollowCamera, FollowSpec};
pub use renderer::{paint_scene, SceneRenderer};
pub use scene::{srgb, Instance, Light, Scene};
pub use shape::{Mesh, Shape};
