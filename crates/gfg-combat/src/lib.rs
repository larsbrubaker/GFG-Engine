//! gfg-combat: a deterministic arena fight for any game where one fighter holds off a swarm (a
//! hexapod tank among crawlers, a ship among drones). The game moves the fighter (its walker)
//! and draws what happens; this crate decides it.
//!
//! - `spec`: the fight as a game's data: the fighter, its weapons, the foes, how they spawn,
//!   salvage pickup and the haven. Every spec checks itself and says what is wrong in words.
//! - `arena`: `Arena`, the fight's state, stepped at fixed ticks with the fighter's position,
//!   returning what happened (`Event`s) for the game to show and sound.
//!
//! Inside a step, in this order: the haven heals and unloads; foes spawn; foes move (toward the
//! fighter, apart from each other, out of the fighter's body and out of the haven) and bite;
//! weapons pick the nearest foe in range and fire; shots fly and hit; kills drop salvage; the
//! magnet pulls salvage into the hold. Everything is `f64` adds, multiplies and square roots in
//! a stable order (ids ascend, ties go to the lower id), and chance comes only from the arena's
//! seeded `gfg_math::Rng`, so a replay of the same steps is the same fight.

mod arena;
mod fire;
mod foes;
mod pickup;
pub mod spec;
mod vec2;

pub use arena::{Arena, Drop, Event, Fighter, Foe, Shot};
pub use spec::{ArenaSpec, FighterSpec, FoeSpec, HavenSpec, PickupSpec, SpawnSpec, WeaponSpec};
