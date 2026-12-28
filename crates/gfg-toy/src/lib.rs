//! gfg-toy: the toy-box look. A `Toy` is a camera, a sun, a coloured floor, parts (a `MeshId` and
//! where it stands), glass `Ball`s and, over it all, lettering; `ToyRenderer` draws one or several
//! of them side by side (split screen) inside an agg-gui frame (`paint_toys`).
//!
//! A frame is five steps: the sun's depth map, the depth map seen from straight above (what hides
//! the sky, for the soft dark where things meet), everything solid at four samples a pixel, then
//! the marbles, which refract the picture so far, then glows (`Lights`), then the lettering. The marbles are traced
//! through in the fragment shader, their colour threads included, so they are round and clear at
//! any size. Only what WebGL2 has is used.
//!
//! - `mesh`: `Mesh`, `Material` and the builders a course is made with (`rounded_box`, `tube`,
//!   `turned`, `band`, `gear`), all into one mesh with positions in metres.
//! - `letters`: text as bevelled solid letters, one mesh a letter.
//! - `gauge`: a small dial over the picture, showing how a phone leans and where level is.
//! - `ease`: the bouncy timings lettering and buttons move with.
//! - `scene`: what to draw: `Toy`, `Ball`, `Part`, `Overlay`, `View`, and coloured `Lights`.
//! - `pace`: how many pixels this device draws in time, for `Quality::share`.
//! - `renderer`: `ToyRenderer` and `paint_toys`, the steps above; `gpu`: what it keeps on the GPU;
//!   `patches`: only what is in view of a big mesh; `rock`: the noise stone is made of; `toy.wgsl`.

pub mod ease;
pub mod gauge;
mod gpu;
pub mod letters;
pub mod mesh;
pub mod pace;
mod patches;
pub mod renderer;
mod rock;
pub mod scene;

pub use letters::{letters, Letter};
pub use mesh::{Material, Mesh};
pub use pace::Pace;
pub use renderer::{paint_toys, ToyRenderer};
pub use scene::{
    upright, Ball, Glow, Lamp, Lights, MeshId, Overlay, Part, Quality, Toy, View, MOST_BALLS,
    MOST_LAMPS,
};
