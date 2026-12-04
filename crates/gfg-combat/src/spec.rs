//! The fight as a game's data: every number a designer tunes, read from the game's files
//! (serde), each spec checked before a fight starts so a bad file is refused in words rather
//! than playing wrong.

use serde::{Deserialize, Serialize};

/// The player's fighter: its body, its health and how much salvage it can carry.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FighterSpec {
    /// The body's radius on the ground, metres: foes are pushed out of it and bite at its rim.
    pub radius: f64,
    /// Health when whole.
    pub health: f64,
    /// Salvage the hold carries when full.
    pub hold: f64,
}

/// A weapon that picks its own target: the nearest foe in range, ties to the lower id.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponSpec {
    /// How far it reaches, metres from the fighter's centre to the foe's.
    pub range: f64,
    /// Seconds between shots.
    pub cooldown: f64,
    /// Damage a shot does to the foe it hits.
    pub damage: f64,
    /// Metres a second a shot flies.
    pub shot_speed: f64,
    /// A shot's radius, metres: it hits a foe whose body it passes within this of.
    pub shot_radius: f64,
    /// How far from the fighter's centre a shot starts, toward its target (the muzzle).
    pub muzzle: f64,
}

/// One kind of foe.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoeSpec {
    /// Metres a second it closes in.
    pub speed: f64,
    /// Its body's radius, metres.
    pub radius: f64,
    /// Health when it spawns.
    pub health: f64,
    /// Damage a bite does, and the seconds between its bites.
    pub bite: f64,
    pub bite_every: f64,
    /// The salvage it drops when killed (0 drops none).
    pub salvage: f64,
    /// How often it is picked when a foe spawns, against the other kinds' weights.
    pub weight: f64,
}

/// How the swarm arrives: in batches around the fighter, more as time goes on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnSpec {
    /// Seconds before the first batch, and between batches.
    pub first_after: f64,
    pub every: f64,
    /// Foes in the first batch, and how many more each minute of the fight adds to a batch.
    pub batch: f64,
    pub batch_per_minute: f64,
    /// The most foes alive at once: a batch stops at it.
    pub max_alive: usize,
    /// Foes appear between these distances from the fighter, metres (off screen).
    pub near: f64,
    pub far: f64,
}

/// Salvage on the ground and the fighter's magnet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickupSpec {
    /// Salvage within this of the fighter's centre is pulled in, metres, while the hold has room.
    pub magnet: f64,
    /// Metres a second the magnet pulls it.
    pub pull_speed: f64,
    /// Salvage within this of the centre goes into the hold, metres.
    pub collect: f64,
}

/// The haven (a base): inside it the fighter heals and unloads its hold, and no foe may enter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HavenSpec {
    /// Its centre, metres (x east, y north), and its radius.
    pub centre: [f64; 2],
    pub radius: f64,
    /// Health a second it restores, and salvage a second it takes from the hold into the bank.
    pub heal_per_second: f64,
    pub unload_per_second: f64,
}

/// A whole fight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArenaSpec {
    pub fighter: FighterSpec,
    /// Its weapons, each firing on its own.
    pub weapons: Vec<WeaponSpec>,
    /// The kinds of foe; a `Foe`'s `kind` is an index into this.
    pub foes: Vec<FoeSpec>,
    pub spawn: SpawnSpec,
    pub pickup: PickupSpec,
    pub haven: HavenSpec,
    /// How hard foes push apart when they overlap, as a share of the overlap closed a second
    /// (a swarm spreads into a crowd rather than stacking on one point).
    pub separation: f64,
}

fn positive(name: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(format!("{name} must be above 0, not {v}"))
    }
}

fn not_negative(name: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(format!("{name} must not be below 0, not {v}"))
    }
}

impl ArenaSpec {
    /// A refusal in words when a setting cannot work.
    pub fn check(&self) -> Result<(), String> {
        let f = &self.fighter;
        positive("the fighter's radius", f.radius)?;
        positive("the fighter's health", f.health)?;
        not_negative("the fighter's hold", f.hold)?;
        for (i, w) in self.weapons.iter().enumerate() {
            let at = |s: &str| format!("weapon {i}'s {s}");
            positive(&at("range"), w.range)?;
            positive(&at("cooldown"), w.cooldown)?;
            not_negative(&at("damage"), w.damage)?;
            positive(&at("shot speed"), w.shot_speed)?;
            not_negative(&at("shot radius"), w.shot_radius)?;
            not_negative(&at("muzzle"), w.muzzle)?;
        }
        if self.foes.is_empty() {
            return Err("a fight needs at least one kind of foe".into());
        }
        for (i, e) in self.foes.iter().enumerate() {
            let at = |s: &str| format!("foe {i}'s {s}");
            positive(&at("speed"), e.speed)?;
            positive(&at("radius"), e.radius)?;
            positive(&at("health"), e.health)?;
            not_negative(&at("bite"), e.bite)?;
            positive(&at("bite interval"), e.bite_every)?;
            not_negative(&at("salvage"), e.salvage)?;
            not_negative(&at("weight"), e.weight)?;
        }
        if !self.foes.iter().any(|e| e.weight > 0.0) {
            return Err("at least one kind of foe needs a weight above 0".into());
        }
        let s = &self.spawn;
        not_negative("the first batch's delay", s.first_after)?;
        positive("the time between batches", s.every)?;
        not_negative("a batch's size", s.batch)?;
        not_negative("a batch's growth a minute", s.batch_per_minute)?;
        positive("the spawn's near distance", s.near)?;
        if !(s.far.is_finite() && s.far >= s.near) {
            return Err(format!(
                "the spawn's far distance must be at least its near one ({}), not {}",
                s.near, s.far
            ));
        }
        let p = &self.pickup;
        not_negative("the magnet's reach", p.magnet)?;
        positive("the magnet's pull speed", p.pull_speed)?;
        not_negative("the collect reach", p.collect)?;
        let h = &self.haven;
        if !(h.centre[0].is_finite() && h.centre[1].is_finite()) {
            return Err("the haven's centre must be a real place".into());
        }
        not_negative("the haven's radius", h.radius)?;
        not_negative("the haven's healing", h.heal_per_second)?;
        not_negative("the haven's unloading", h.unload_per_second)?;
        not_negative("the swarm's separation", self.separation)?;
        Ok(())
    }
}
