// A generated prop: how the item stands in the world when it is worn by nobody, the recipe's
// `stand`. `meshy bake` leaves an item centred on the origin in Meshy's axes; a prop is baked with
// its foot on the ground at height 0 and the middle of its bounds over the origin, turned
// `turn_deg` about the upright first, so its front faces the way the game's prop does.
//
// `coals`, for a thing that holds a fire: the faces of the baked mesh whose middles lie within
// `radius_m` of the upright through the origin and between `low_m` and `high_m` up become a
// material of their own, `<item>_coals`, sharing the item's textures and glowing `color` (linear
// red, green, blue) times `strength`: above 1 is past white, which a renderer's bloom spreads.
// Which faces are coals is measured from the baked prop, whose heights these are.
//
// A recipe has a `stand` or a `fit`, never both: an item is a prop or it is worn.

use serde::{Deserialize, Serialize};

/// The brightest a prop's coals may glow, times their colour.
pub const COALS_STRENGTH_MAX: f64 = 20.0;

/// How a generated prop stands (the header).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stand {
    /// Degrees turned about the upright, counter-clockwise seen from above; absent, none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<f64>,
    /// The part of it that glows, when it holds a fire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coals: Option<Coals>,
}

/// The faces of a prop that glow (the header), in metres on the standing prop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coals {
    pub radius_m: f64,
    pub low_m: f64,
    pub high_m: f64,
    pub color: [f64; 3],
    pub strength: f64,
}

impl Stand {
    /// Why this cannot be how a prop stands, if it cannot.
    pub fn problem(&self) -> Option<String> {
        if let Some(turn) = self.turn_deg.filter(|t| !(-360.0..=360.0).contains(t)) {
            return Some(format!(
                "stand.turn_deg {turn} must be a turn in degrees, -360 to 360"
            ));
        }
        let coals = self.coals.as_ref()?;
        if !(coals.radius_m.is_finite() && coals.radius_m > 0.0) {
            return Some(format!(
                "stand.coals.radius_m {} must be a length in metres above 0",
                coals.radius_m
            ));
        }
        if !(coals.low_m >= 0.0 && coals.high_m > coals.low_m && coals.high_m.is_finite()) {
            return Some(format!(
                "stand.coals.low_m {} and high_m {} must be heights off the ground, low under high",
                coals.low_m, coals.high_m
            ));
        }
        if !coals.color.iter().all(|c| (0.0..=1.0).contains(c)) {
            return Some(format!(
                "stand.coals.color {:?} must be linear red, green and blue, each 0 to 1",
                coals.color
            ));
        }
        (!(coals.strength > 0.0 && coals.strength <= COALS_STRENGTH_MAX)).then(|| {
            format!(
                "stand.coals.strength {} must be above 0 and at most {COALS_STRENGTH_MAX}",
                coals.strength
            )
        })
    }
}
