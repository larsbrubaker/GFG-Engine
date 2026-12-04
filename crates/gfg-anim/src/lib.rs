//! gfg-anim: the animation runtime. A skeleton is a list of named bones, each placed relative
//! to its parent; a clip moves some of those bones over time; sampling a clip at a time gives a
//! pose (every bone's local placement); poses blend into one another; and a pose turns into the
//! skin matrices a skinned mesh is drawn with. A skeleton and its clips are read from a `.glb`
//! (Docs/Technical/ANIMATION.md, "Where the code lives").
//!
//! This is presentation, not simulation: the math is `f32` (glam's types, the ones the renderer
//! hands the graphics card), and no rule of the game ever reads a pose. The simulation owns time
//! and says which clip plays; this crate only answers what the figure looks like at that time.
//! So a game's simulation never depends on this crate, and this crate depends on nothing of the game. It
//! has no GPU and no UI, and builds for the browser; its one reader of files is the pure-Rust
//! glTF crate the renderer loads models with.
//!
//! - `error`: `AnimError`, a refusal in words that name the bone and the clip.
//! - `skeleton`: `Transform` (translation, rotation, scale), `Joint` and `Skeleton`, which
//!   checks its bones once when it is made (parents before children, names unique, no more
//!   than `MAX_JOINTS`, one inverse bind matrix per bone, the far tier's bones first, up to
//!   `Skeleton::far_len`, and none of them under a near bone). Start there.
//! - `pose`: `Pose`, every bone's local placement (or the far tier's alone), and what is
//!   computed from one: two poses blended, a pose fitted to the other tier (`Pose::fit`), the
//!   bones' placements in the skeleton's space, the skin matrices, a palette undone back into
//!   its pose (`Pose::from_skin_matrices`), and the check that a mesh is bound at its
//!   skeleton's rest (`check_bound_at_rest`).
//! - `clip`: `Clip`, its `Track`s (which name bones, so a clip is not tied to one skeleton's
//!   bone order) and their keyed `Channel`s; `Clip::bind` resolves the names against one
//!   skeleton and checks the keys, giving a `BoundClip` whose sampling cannot fail
//!   (`BoundClip::sample_bones`, which samples the far tier alone, refuses only a bone count
//!   that is neither tier's).
//! - `drive`: `Twist` (a near bone's shares of the twists of the joints it turns with, its
//!   `TwistSource`s, by names) and `Drivers`, bound to one skeleton as a clip is, which turn a
//!   whole pose's twist bones last, before its matrices, leaving every far bone bit for bit as
//!   it was, and read back each driven bone's angles and each source's (`DrivenReading`,
//!   `SourceReading`) for the tools.
//! - `face`: `Face`, a face file's controls (0..1, named as ARKit's face shapes) and the turns
//!   of near face bones each lays on when full, with corrections where controls fight, by names
//!   (the game's content reads a face file's form); `Face::bind` resolves it against one skeleton as a clip is, giving
//!   a `BoundFace` that turns a whole pose's face bones (`BoundFace::apply`) at a `FaceValues`
//!   checked where each value is set, leaving a far pose untouched, and reads back the turn each
//!   control lays on one bone (`BoundFace::controls_turning`).
//! - `face_clip`: `FaceClip`, curves of a face's controls over time read from a glb of its own
//!   (`read_face_clip`: glTF morph-weights channels on a node whose mesh names its morph targets
//!   by the controls), the same for every body; `FaceClip::check` refuses one keying a control a
//!   `BoundFace` lacks, and `FaceClip::lay` moves the controls it keys toward it at a weight, the
//!   layer the game lays every frame.
//! - `aim`: `Aim`, a chain of far bones (the neck, then the head) by names with each bone's
//!   share of a turn and its yaw and pitch limits, bound to one skeleton (`BoundAim`), which
//!   turns a sampled pose's chain so the eyes look at a target (`Look`, checked where it is set)
//!   at a weight, never rolling, and reads back what the limits left for the eyes
//!   (`AimReading`); `bone_placement` places one bone of a pose without placing them all.
//! - `limb`: `Limb`, an arm's four far bones (upper, lower, hand and the held bone under it) by
//!   names with how near full stretch it softens and how far its elbow bends, bound to one
//!   skeleton (`BoundLimb`), which turns a sampled pose's arm so the held bone lands on a point
//!   (`Grasp`, checked where it is made) at a weight, the elbow on the clip's own side, and reads
//!   back whether it reached and how far short it stopped (`LimbReading`).
//! - `kept`: the byte form a skeleton and its bound clips are kept in between runs (the art
//!   cache): `KeptWriter` and `KeptReader`, which checks every length against what is left so
//!   damaged bytes are an `AnimError`, never a panic. `Skeleton::write_kept`/`read_kept` (in
//!   `skeleton/kept.rs`) and `BoundClip::write_kept`/`read_kept` (in `clip/kept.rs`, read back
//!   against its skeleton) read back through the same checks as a skeleton made or a clip bound.
//! - `legs`: procedural legs for a many-legged walker: `Gait` keeps planted feet put and steps
//!   them in groups (a hexapod's tripods) as the body moves and turns, never letting two legs
//!   pass through each other however fast it turns, and `two_bone` places a knee. Its own
//!   module, `gfg_anim::legs`, since it needs no skeleton.
//! - `reach`: how far from its root joint any pose of a skeleton's clips can carry a vertex
//!   (`joint_reach`, `Reach`), so a renderer can bound a posed figure without posing it.
//! - `gltf_read`: a `Rig` (a skeleton, its clips and the map from the file's joint order to the
//!   skeleton's) read from a `.glb`, the clips of a file with no skin, and the turn from glTF's
//!   axes to the game's (`GLTF_TO_GAME`). Its header says how glTF's Y-up frame becomes the
//!   game's Z-up one through the skeleton's root frame and the inverse binds, and that no file
//!   that parses panics the reader. The game's loader and the art bake read rigs through this
//!   one reader. `gltf_parse` turns bytes into a checked document (`parse_glb`, the parse for
//!   any reader of a glb), `gltf_skin` lays out the skin's joints and `gltf_clips` reads
//!   the animations. `gltf_skin_weights` reads a skinned primitive's bones and weights, up to
//!   eight a vertex, and `check_accessor`, which every read of a glb's binary data goes through first
//!   (the renderer's loader's too), is public so that no reader panics the glTF crate.
//! - `gltf_tiers`: a body file's far and near meshes checked (`check_tiers`), the one check
//!   the renderer's loader and the art bake's report both make, so a modeller meets one message
//!   for one mistake.
//!
//! Rules that span the files: a bone is found by name only when a clip is bound; after that
//! everything is by index, in the skeleton's order, where a parent always comes before its
//! children, so one pass in order places every bone after its parent; and the far tier comes
//! before the near, so the far tier's bones are a prefix a far figure samples and poses alone,
//! by the same operations in the same order as a whole pose, so its matrices are the whole
//! pose's first `far_len()` bit for bit and a figure changing tier never jumps. Everything
//! that fills a buffer takes it as `out` and reuses it, so sampling every frame allocates
//! nothing once the buffers have grown. No `mul_add` (one operation order everywhere) and no
//! `unwrap`.

mod aim;
mod clip;
mod drive;
mod error;
mod face;
mod face_clip;
mod gltf_clips;
mod gltf_handle;
mod gltf_parse;
mod gltf_read;
mod gltf_skin;
mod gltf_skin_weights;
mod gltf_tiers;
mod kept;
pub mod legs;
mod limb;
mod pose;
mod reach;
mod skeleton;

pub use aim::{bone_placement, Aim, AimBone, AimReading, BoundAim, Look, AT_EYES, MAX_AIM_BONES};
pub use clip::{BoundClip, Channel, Clip, Interpolation, Track};
pub use drive::{DrivenReading, Drivers, SourceReading, Twist, TwistSource};
pub use error::AnimError;
pub use face::{
    BoundFace, Face, FaceControl, FaceCorrection, FaceTurn, FaceValues, TURN_UNIT_TOLERANCE,
};
pub use face_clip::{read_face_clip, CurveKeys, FaceClip, FaceCurve};
pub use gltf_handle::{handle_radius_ok, Handle, HandleKind};
pub use gltf_parse::{glb_buffers, parse_glb, REGION_ATTRIBUTE};
pub use gltf_read::{
    check_accessor, gltf_to_game, read_clips, read_rig, read_rig_from, Expect, Integers, Rig,
    GLTF_TO_GAME,
};
pub use gltf_skin_weights::{read_skin_weights, BoneWeights, MAX_BONES};
pub use gltf_tiers::{check_tiers, mesh_is_near, near_node, MeshNode, NearPairing, NEAR_SUFFIX};
pub use kept::{KeptReader, KeptWriter};
pub use limb::{BoundLimb, Grasp, Limb, LimbReading, REACHED, SHORTEST_BONE};
pub use pose::{
    check_bound_at_rest, model_matrices, skin_matrices, Pose, REST_TOLERANCE, UNDO_SQUASH,
};
pub use reach::{joint_reach, JointReach, Reach};
pub use skeleton::{Joint, Skeleton, Transform, MAX_JOINTS};
