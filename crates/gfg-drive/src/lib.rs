//! gfg-drive: moving a body across the ground from a player's hands, for a game played with one
//! thumb, keys or a gamepad.
//!
//! Every input becomes a `MoveIntent`: a direction on the ground (east and north) whose length,
//! 0 to 1, is how hard the player pushes. `first_moving` picks the one source the player is
//! using right now. A `Walker` turns intents into a body's position and facing, one fixed tick
//! at a time (`FixedTicks` counts them from a frame's elapsed time), the same on every machine:
//! plain `f64` adds and multiplies, and a facing in whole hundredths of a degree (`gfg_math`).
//!
//! - `intent`: `MoveIntent`, its dead zone, and `first_moving`.
//! - `stick`: `FloatingStick`, a touch stick that appears where a thumb lands inside its zone
//!   and follows the thumb past its rim; `StickSettings` and `Zone` say where and how big, as
//!   fractions of the view, so one setting fits every screen.
//! - `steer`: `Steering`, a phone's three ways to steer (tilt, swipe, stick) with a button,
//!   and the `Lean` that shows a player where level is.
//! - `keys`: `HeldDirections`, the direction keys held down (WASD and arrows by the view).
//! - `walker`: `WalkerSpec` (speed, turn rate, radius, from a game's data) and `Walker`.
//! - `ticks`: `FixedTicks`, how many fixed ticks a frame's elapsed time holds, and how far into
//!   the next one it is (for drawing between ticks).

pub mod intent;
pub mod keys;
pub mod steer;
pub mod stick;
pub mod ticks;
pub mod walker;

pub use intent::{first_moving, MoveIntent};
pub use keys::{Direction, HeldDirections};
pub use steer::{Circle, Lean, Steer, Steering};
pub use stick::{FloatingStick, StickPose, StickSettings, Zone};
pub use ticks::FixedTicks;
pub use walker::{Walker, WalkerSpec};
