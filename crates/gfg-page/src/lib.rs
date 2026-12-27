//! What a game's web page asks of the browser itself.
//!
//! - `sound`: `Speaker`, which makes every sound on the spot from noise and plain waves, so there
//!   is nothing to download, and `Hum`, one that goes on and is turned up and down.
//! - `phone`: `is_phone`, `buzz`, and `ask_for_tilt`, which iOS wants done inside a finished tap.
//! - `on_tap`: runs something in each finished tap, click or key press, which is when a browser
//!   allows sound to start and the sensor to be asked for.

#[cfg(target_arch = "wasm32")]
mod phone;
#[cfg(target_arch = "wasm32")]
mod sound;

#[cfg(target_arch = "wasm32")]
pub use phone::{ask_for_tilt, buzz, is_phone, on_tap};
#[cfg(target_arch = "wasm32")]
pub use sound::{Hum, Source, Speaker, Wave};
