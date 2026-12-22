// Where a generated item sits on a real body: the recipe's `fit` (step 5 of making
// a generated item: the body a piece fits is the game's). Its points and
// directions are in the item's own frame, the frame `meshy bake` leaves it in before it is placed
// (Meshy's axes as Blender imports them, Z up; scaled so its longest principal extent is the
// recipe's `longest_side_m`; the centre of its bounds at the origin), measured once from the
// mesh, so an item generated again needs only new numbers here. Which body it is fitted to is
// the bake's `--body`; how a piece meets that body (the fist's haft, the skull, the forearm) is
// measured from the body's own mesh by art/blender/meshy_fit.py, never typed.
//
// - `hand_r`, `hand_l`: held in that closed fist. `handle` is the handle's two ends on its axis,
//   the end toward the blade (or a torch's head) first, the pommel's end second; `edge` is the
//   way the edge (or the item's front) faces, square to the handle or nearly. The handle is laid
//   on the haft the fist closes round, its blade leaving the fist on the index finger's side,
//   its edge toward the knuckles, `gap_m` past the fist's skin. `grip_length_m`, when given,
//   shortens the handle along its axis to that length first (a generated hand-and-a-half grip
//   made an arming sword's one-hand grip), the parts beyond its ends keeping their shapes.
// - `head`: on the skull. `up` and `front` are the item's up and the way its face opening
//   looks; it is centred over the skull and lowered until its surface is `clear_m` off the
//   head's and neck's skin, scaled by `scale` first when the recipe gives one: one number, or
//   three along the body's axes (across, forward, up).
// - `forearm_l`: strapped on the left forearm. `out` is the way its face looks (away from the
//   arm), `up` the way its top faces; its centre (or `arm_at`, a point of its back beside what
//   stands off it) lies over the forearm `along` of the way from the elbow to the wrist, and
//   every part of its back stands `clear_m` off the arm's skin under it.
//
// One body may need its own numbers: `bodies` gives, by the body's id, the `scale` and `clear_m`
// used on it in place of the fit's, and the regions of it the piece `covers` (a helm, the hood),
// which the game hides and the placing is not held clear of (`Fit::on_body`). Only a head piece
// has them.
//
// `found` says how the numbers were measured, so the next person can measure them again. The
// recipe carries `format` 1 with or without a fit (an optional field); unknown fields are
// refused, and each field is checked for the placement that uses it, with a message saying what
// it may be.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The placements a fit may name.
pub const FIT_ON: [&str; 4] = ["hand_r", "hand_l", "head", "forearm_l"];

/// The largest gap or clearance a fit may ask for, in metres.
pub const CLEAR_MAX_M: f64 = 0.05;

/// The range a head's scale may take: a generated helm is sized by its recipe's length and
/// scaled only to sit on the skull.
pub const SCALE_RANGE: (f64, f64) = (0.5, 2.0);

/// A head piece's scale: one number, or three along the body's axes (across, forward, up).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scale {
    /// The same every way.
    Even(f64),
    /// Across, forward, up.
    Axes([f64; 3]),
}

impl Scale {
    /// The scale across, forward and up.
    pub fn axes(self) -> [f64; 3] {
        match self {
            Scale::Even(scale) => [scale; 3],
            Scale::Axes(axes) => axes,
        }
    }
}

/// What a fit does otherwise on one body (the header).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyFit {
    /// In place of the fit's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
    /// In place of the fit's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_m: Option<f64>,
    /// The regions of the body the piece hides: what its look's `covers` names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<String>,
}

/// Where an item sits on a real body, in its own frame (the header).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fit {
    /// `hand_r`, `hand_l`, `head` or `forearm_l`.
    pub on: String,
    /// Held: the handle's ends, toward the blade first, toward the pommel second (metres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<[[f64; 3]; 2]>,
    /// Held: the way the edge faces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<[f64; 3]>,
    /// Head and forearm: the item's up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<[f64; 3]>,
    /// Head: the way its face opening looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front: Option<[f64; 3]>,
    /// Forearm: the way its face looks, away from the arm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<[f64; 3]>,
    /// Held: how far past the fist's skin the parts beyond the handle stand (metres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_m: Option<f64>,
    /// Held: the handle's length once it is shortened along its axis to suit one hand (metres);
    /// absent, it keeps the length between its ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grip_length_m: Option<f64>,
    /// Head and forearm: how far off the skin the item stands (metres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_m: Option<f64>,
    /// Forearm: where along the forearm its centre lies, 0 the elbow and 1 the wrist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<f64>,
    /// Forearm: the point of its back the forearm's axis passes under, so the arm can lie
    /// beside what stands off the back (a strap's block); absent, its centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm_at: Option<[f64; 3]>,
    /// Head: the scale it is given before it is placed; absent, 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
    /// Head: what is otherwise on a body, by its id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bodies: BTreeMap<String, BodyFit>,
    /// Head: the regions of the body left out of the placing, set by `on_body` from `bodies`; a
    /// recipe names them there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<String>,
    /// How the numbers were measured.
    pub found: String,
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = length(v);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Why `v`, the fit's field `name`, cannot be a direction, if it cannot.
fn direction_problem(name: &str, v: [f64; 3]) -> Option<String> {
    let l = length(v);
    (!(l.is_finite() && l > 1e-6))
        .then(|| format!("fit.{name} {v:?} must be a direction: finite and not zero"))
}

/// Why two directions cannot be an item's two axes, if they are nearer parallel than 60 degrees
/// from each other's square.
fn square_problem(a: (&str, [f64; 3]), b: (&str, [f64; 3])) -> Option<String> {
    let cosine = dot(unit(a.1), unit(b.1)).abs();
    (cosine > 0.5).then(|| {
        format!(
            "fit.{} and fit.{} are {:.0} degrees apart: they must be two axes of the item, \
             square or nearly (at least 60 degrees apart)",
            a.0,
            b.0,
            cosine.acos().to_degrees()
        )
    })
}

/// Why `value`, the fit's field `name`, is out of `low..=high`, if it is.
fn range_problem(name: &str, value: f64, low: f64, high: f64, what: &str) -> Option<String> {
    (!(value.is_finite() && value >= low && value <= high))
        .then(|| format!("fit.{name} {value} must be {what}, from {low} to {high}"))
}

/// Why a head's `scale` (named `name`) is out of `SCALE_RANGE`, if it is.
fn scale_problem(name: &str, scale: Scale) -> Option<String> {
    let (low, high) = SCALE_RANGE;
    (scale.axes().into_iter()).find_map(|v| range_problem(name, v, low, high, "a scale"))
}

impl Fit {
    /// The fit as `body` takes it: its own numbers in place of the fit's, and what is covered.
    pub fn on_body(&self, body: &str) -> Fit {
        let mut fit = self.clone();
        if let Some(own) = std::mem::take(&mut fit.bodies).remove(body) {
            fit.scale = own.scale.or(fit.scale);
            fit.clear_m = own.clear_m.or(fit.clear_m);
            fit.covers = own.covers;
        }
        fit
    }

    /// The fields the placement `on` uses, which the fit must give; the rest it must leave out.
    fn fields(on: &str) -> &'static [&'static str] {
        match on {
            "hand_r" | "hand_l" => &["handle", "edge", "gap_m", "grip_length_m"],
            "head" => &["up", "front", "clear_m", "scale", "bodies"],
            _ => &["up", "out", "clear_m", "along", "arm_at"],
        }
    }

    /// What makes the fit unusable, if anything: the first field out of its range.
    pub fn problem(&self) -> Option<String> {
        if !FIT_ON.contains(&self.on.as_str()) {
            return Some(format!(
                "fit.on `{}` must be one of {}: where on a body the item sits",
                self.on,
                FIT_ON.join(", ")
            ));
        }
        if self.found.trim().is_empty() {
            return Some("fit.found must say how the fit's numbers were measured".to_string());
        }
        let given = [
            ("handle", self.handle.is_some()),
            ("edge", self.edge.is_some()),
            ("up", self.up.is_some()),
            ("front", self.front.is_some()),
            ("out", self.out.is_some()),
            ("gap_m", self.gap_m.is_some()),
            ("grip_length_m", self.grip_length_m.is_some()),
            ("clear_m", self.clear_m.is_some()),
            ("along", self.along.is_some()),
            ("arm_at", self.arm_at.is_some()),
            ("scale", self.scale.is_some()),
            ("bodies", !self.bodies.is_empty()),
        ];
        let wanted = Self::fields(&self.on);
        for (name, present) in given {
            let optional = matches!(name, "scale" | "bodies" | "grip_length_m" | "arm_at");
            if wanted.contains(&name) && !present && !optional {
                return Some(format!(
                    "fit.{name} is missing: an item on `{}` gives {}",
                    self.on,
                    wanted.join(", ")
                ));
            }
            if !wanted.contains(&name) && present {
                return Some(format!(
                    "fit.{name} is not used by an item on `{}`, which gives {}: take it out",
                    self.on,
                    wanted.join(", ")
                ));
            }
        }
        for (name, v) in [
            ("edge", self.edge),
            ("up", self.up),
            ("front", self.front),
            ("out", self.out),
        ] {
            if let Some(why) = v.and_then(|v| direction_problem(name, v)) {
                return Some(why);
            }
        }
        if let Some([toward, pommel]) = self.handle {
            let axis = [
                pommel[0] - toward[0],
                pommel[1] - toward[1],
                pommel[2] - toward[2],
            ];
            if let Some(grip) = self.grip_length_m {
                if !(grip.is_finite() && grip >= 0.01 && grip <= length(axis)) {
                    return Some(format!(
                        "fit.grip_length_m {grip} must be from 0.01 to the handle's own length, \
                         {:.4}: a handle is only ever shortened",
                        length(axis)
                    ));
                }
            }
            if !(length(axis).is_finite() && length(axis) >= 0.01) {
                return Some(format!(
                    "fit.handle's ends {toward:?} and {pommel:?} must be at least 1 cm apart: \
                     the handle's two ends on its axis"
                ));
            }
            if let Some(why) = self
                .edge
                .and_then(|e| square_problem(("handle", axis), ("edge", e)))
            {
                return Some(why);
            }
        }
        if let (Some(up), Some(other)) = (self.up, self.front.or(self.out)) {
            let name = if self.front.is_some() { "front" } else { "out" };
            if let Some(why) = square_problem(("up", up), (name, other)) {
                return Some(why);
            }
        }
        for (name, value) in [("gap_m", self.gap_m), ("clear_m", self.clear_m)] {
            if let Some(why) =
                value.and_then(|v| range_problem(name, v, 0.0, CLEAR_MAX_M, "a gap in metres"))
            {
                return Some(why);
            }
        }
        if let Some(at) = self.arm_at {
            if at.iter().any(|c| !c.is_finite()) {
                return Some(format!("fit.arm_at {at:?} must be a point: finite"));
            }
        }
        if let Some(why) = self
            .along
            .and_then(|v| range_problem("along", v, 0.0, 1.0, "a share of the forearm"))
        {
            return Some(why);
        }
        if !self.covers.is_empty() {
            return Some(
                "fit.covers belongs to one body: give it in fit.bodies, by the body's id"
                    .to_string(),
            );
        }
        for (body, own) in &self.bodies {
            let scale = own.scale.and_then(|v| scale_problem("scale", v));
            let clear = (own.clear_m)
                .and_then(|v| range_problem("clear_m", v, 0.0, CLEAR_MAX_M, "a gap in metres"));
            if let Some(why) = scale.or(clear) {
                return Some(format!("on {body}: {why}"));
            }
        }
        self.scale.and_then(|v| scale_problem("scale", v))
    }
}
