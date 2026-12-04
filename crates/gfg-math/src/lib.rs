//! gfg-math: the math a deterministic simulation shares across games. The same commands must
//! give the same world on every machine (replays, saves, peer-to-peer play), and a platform's
//! `sin`, `cos` and `atan2` may differ in the last bit between machines, so nothing here calls
//! them for an answer the simulation keeps.
//!
//! - `angle`: `Angle`, an exact facing in whole hundredths of a degree, with the sine and cosine
//!   every machine computes alike, the facing a vector points, and the turn from one facing
//!   toward another by at most a step (`Angle::turned_toward`).

pub mod angle;

pub use angle::{Angle, FULL_TURN};
