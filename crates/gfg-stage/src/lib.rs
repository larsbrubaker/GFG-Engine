//! gfg-stage: playing a game with no window, for an AI client over MCP (`gfg-mcp`). A game's own
//! remote control says what its tools are and does them; what every such program needs is here.
//!
//! - `serve`: takes calls from the network and gives them, one at a time, to the thread the game
//!   lives on (widget trees do not cross threads).
//! - `picture`: `Easel` paints an agg-gui `App` offscreen as a `Picture`; `sheet` lays many out as
//!   one, `Picture::png` packs it.
//! - `args`: numbers, sizes and names out of a tool's JSON, refused in words.
//!
//! A tool that fails answers with a sentence the client can act on: `Said`.

#[cfg(not(target_arch = "wasm32"))]
pub mod args;
#[cfg(not(target_arch = "wasm32"))]
pub mod picture;
#[cfg(not(target_arch = "wasm32"))]
pub mod serve;

#[cfg(not(target_arch = "wasm32"))]
pub use picture::{sheet, Easel, Picture};
#[cfg(not(target_arch = "wasm32"))]
pub use serve::{serve, Show};

/// What something answers, or why it could not, in a sentence.
#[cfg(not(target_arch = "wasm32"))]
pub type Said<T> = Result<T, String>;
