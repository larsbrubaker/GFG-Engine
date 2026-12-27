//! For a game's tests of playing with friends. `devices` has every device of a game with a slow and
//! uneven connection in between that is only a queue, so it is quick and always the same; `relay`
//! is the site's relay on this machine, for the real sockets of `Online`.

pub mod devices;
mod relay;

pub use relay::{relay, slow_relay};
