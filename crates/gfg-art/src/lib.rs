//! gfg-art: the art bridge every Great Friends game makes its art with, a native command-line
//! tool and the library a game's own art tool builds on. It is never part of a game or the
//! browser build: no game crate depends on it, and GFG-Engine's wasm gate leaves it out.
//!
//! Its jobs, each writing a file whose bytes and sha256 it prints, the numbers a game's asset
//! entry records:
//!
//! - `image`: POST a prompt, and any reference pictures, to the OpenAI Images API (`openai.rs`), decode the base64 PNG it
//!   returns, write it, and write `<out>.origin.json` beside it (`origin.rs`, a file format with
//!   its own `format` number) saying it was generated, by which model, from which prompt, on
//!   which background, under the licence id `LicenseRef-Ours-Generated`.
//! - `reduce`: bring a generated item's full-detail model down to a game mesh of a given
//!   triangle count (`reduce.rs`): read with `glb.rs`, welded and checked closed and manifold
//!   (`topology.rs`), reduced by solidmesh's quadric reducer (our own library), checked again
//!   and measured against the original, and written as a geometry-only `.glb` (`glb_write.rs`)
//!   for the bake that textures it.
//! - `meshy`: bring a generated item's full-detail original onto this machine (`meshy.rs`):
//!   `generate` asks Meshy's text-to-3D for it from a prompt, or its image-to-3D from drawn
//!   concept pictures (`meshy_concept.rs`; the calls are `meshy_api.rs`), and may have Meshy
//!   repaint it (`meshy_retexture.rs`, its surface checked unchanged by `meshy_shape_kept.rs`);
//!   `adopt` takes a text one made earlier, and either records the task ids and the original's
//!   sha256 in the item's committed recipe (`meshy_recipe.rs`,
//!   `art/generated/meshy/<item>/recipe.json`), the original itself staying out of git; `bake`
//!   reduces it and bakes it in Blender (`blender.rs`, staged by `stage.rs`, recorded by
//!   `bake_record.rs`) into the small textured game mesh, its maps re-encoded as JPEG each with
//!   its own settings (`glb_jpeg.rs`), under a byte budget, with an origin record carrying
//!   Meshy's provenance, and with `--body` places it on that body as its recipe's `fit` says
//!   (`meshy_fit.rs`); and `check` renders the two side by side (`meshy_bake.rs`). A recipe for a
//!   whole figure is baked as a rigged game body instead (`meshy_character.rs`).
//!
//! The Blender scripts those bakes run live in this crate's `blender/` folder (`SCRIPTS_DIR`):
//! `bake_meshy.py` and `bake_character.py` with the modules they import, and `check_meshy.py` with `check_gear.py`. A
//! game's own scripts import the same helper modules (`bake_common` and the rest): the runner
//! puts this folder on Blender's module path (`blender.rs`), and a bake record names a file here
//! as `gfg-engine:crates/gfg-art/blender/<name>.py` (`bake_record.rs`, `ENGINE_PREFIX`), the
//! same on every machine wherever the engine is checked out. These scripts came from XRPG
//! unchanged, so the bakes recorded before the move keep their scripts' hashes: the XRPG names
//! in their comments, and the `xrpg_metal` key `bake_detail.py` writes, are carried as they
//! were and go at their next rebake.
//!
//! What the tool needs to know lives in data, not in code: the model, the API endpoint and the
//! default size and quality, the Blender pin, the reduce tolerance and Meshy's endpoint and
//! defaults are `art/bridge.json` (`config.rs`) at the root of the game's checkout. A game's own
//! commands may keep their own sections in the same file, which it names to the parser. The API
//! keys are `OPEN_AI_API_KEY` and `MESHY_API_KEY`, each read from the environment or, when
//! unset, from the root's `.env` or a `--env-file` (`key.rs`); a key is sent only as the bearer
//! header, only to an `https://` endpoint or to this machine, and never printed, logged or
//! written into an error (a copy the API echoes back is cut out).
//!
//! Every failure is an [`ArtError`] whose message says what to do next. `cli.rs` parses the
//! command line (a game's tool reuses its parser and hands it these commands), `help.rs` holds
//! the `--help` text, which is the tool's usage documentation, and `main.rs` only calls
//! [`cli::run`].

pub mod bake_record;
pub mod bake_scan;
pub mod blender;
pub mod cli;
pub mod config;
pub mod glb;
pub mod glb_jpeg;
pub mod glb_write;
pub mod help;
pub mod key;
pub mod meshy;
pub mod meshy_api;
pub mod meshy_bake;
pub mod meshy_character;
mod meshy_cli;
pub mod meshy_concept;
pub mod meshy_fit;
pub mod meshy_recipe;
pub mod meshy_retexture;
pub mod meshy_shape_kept;
pub mod meshy_stand;
pub mod openai;
pub mod origin;
pub mod reduce;
pub mod stage;
pub mod topology;

use std::fmt;
use std::path::PathBuf;

/// The folder of this crate's Blender scripts, as this build found it.
pub fn scripts_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("blender")
}

/// A failure of the bridge, as a message that tells the developer what went wrong and what to
/// do about it. It never holds an API key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtError(pub String);

impl ArtError {
    pub fn new(message: impl Into<String>) -> Self {
        ArtError(message.into())
    }
}

impl fmt::Display for ArtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ArtError {}

pub type Result<T> = std::result::Result<T, ArtError>;
