//! xrpg-anim: the animation runtime. A skeleton is a list of named bones, each placed relative
//! to its parent; a clip moves some of those bones over time; sampling a clip at a time gives a
//! pose (every bone's local placement); poses blend into one another; and a pose turns into the
//! skin matrices a skinned mesh is drawn with (Docs/Technical/ANIMATION.md, "Where the code
//! lives").
//!
//! This is presentation, not simulation: the math is `f32` (glam's types, the ones the renderer
//! hands the graphics card), and no rule of the game ever reads a pose. The simulation owns time
//! and says which clip plays; this crate only answers what the figure looks like at that time.
//! So xrpg-core never depends on this crate, and this crate depends on nothing of the game. It
//! has no GPU and no UI, and builds for the browser.
//!
//! - `error`: `AnimError`, a refusal in words that name the bone and the clip.
//! - `skeleton`: `Transform` (translation, rotation, scale), `Joint` and `Skeleton`, which
//!   checks its bones once when it is made (parents before children, names unique, no more
//!   than `MAX_JOINTS`, one inverse bind matrix per bone). Start there.
//! - `pose`: `Pose`, every bone's local placement, and what is computed from one: two poses
//!   blended, the bones' placements in the skeleton's space, the skin matrices.
//! - `clip`: `Clip`, its `Track`s (which name bones, so a clip is not tied to one skeleton's
//!   bone order) and their keyed `Channel`s; `Clip::bind` resolves the names against one
//!   skeleton and checks the keys, giving a `BoundClip` whose sampling cannot fail.
//!
//! Rules that span the files: a bone is found by name only when a clip is bound; after that
//! everything is by index, in the skeleton's order, where a parent always comes before its
//! children, so one pass in order places every bone after its parent. Everything that fills a
//! buffer takes it as `out` and reuses it, so sampling every frame allocates nothing once the
//! buffers have grown. No `mul_add` (one operation order everywhere) and no `unwrap`.

mod clip;
mod error;
mod pose;
mod skeleton;

pub use clip::{BoundClip, Channel, Clip, Interpolation, Track};
pub use error::AnimError;
pub use pose::{model_matrices, skin_matrices, Pose};
pub use skeleton::{Joint, Skeleton, Transform, MAX_JOINTS};
