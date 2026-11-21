//! The handle a grip clip closes round, as the file states it in the animation's extras,
//! `{"handle": {"id": "haft_13", "kind": "haft", "radius": 0.013, "held": ["held_l", "held_r"]}}`
//! (the rig's `handles`, read beside `travel` and `events` in `gltf_clips.rs`). The art bake
//! solves a grip on the body's own skin round that handle and keys each hand's held bone onto it,
//! naming them in `held`: the held bone's head on the haft's axis where it crosses the palm, its
//! +Y along the axis toward the index finger's knuckle, its +Z the palm's normal out of the palm.
//! `held` is the one source of which bones a grip places: the game moves those as well as turning
//! the hand's joints, a piece socketed on one closes the hand round it, and a tool reads where it
//! lies. The id names the shape (`haft_` and the radius in millimetres to the tenth); the radius
//! is the measure.
//!
//! What it refuses, naming the animation: a `handle` that is not an object, a field it does not
//! know (so a misspelt one is never silently dropped), an `id` that is missing, empty or not a
//! string, a `kind` that is not one it knows (`haft`), a `radius` that is not a finite number of
//! metres above zero once read as an `f32`, and a `held` that is not a list of distinct, non-empty
//! bone names (missing is none); `gltf_read` refuses a held bone the skeleton lacks.

use std::collections::BTreeMap;

use crate::error::AnimError;
use crate::gltf_clips::extras_of;

/// The shapes a hand closes round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HandleKind {
    /// A round bar the fingers wrap, as a sword's grip or a spear's shaft: `radius` thick.
    Haft,
}

impl HandleKind {
    /// The kind as the file and the developer tools name it.
    pub fn name(self) -> &'static str {
        match self {
            HandleKind::Haft => "haft",
        }
    }

    /// The kind the file names `name`, None for one this reader does not know.
    pub fn named(name: &str) -> Option<HandleKind> {
        match name {
            "haft" => Some(HandleKind::Haft),
            _ => None,
        }
    }
}

/// What a grip clip's hand closes round (the header).
#[derive(Clone, PartialEq, Debug)]
pub struct Handle {
    /// The handle's name, the same for every body's grip round the same shape (`haft_13`).
    pub id: String,
    pub kind: HandleKind,
    /// Metres from the haft's axis to its surface.
    pub radius: f32,
    /// The bones the grip clip places on the handle (each hand's held bone), sorted by name.
    pub held: Vec<String>,
}

impl Handle {
    /// Whether the grip places the bone `name` on the handle (`held`).
    pub fn places(&self, name: &str) -> bool {
        self.held.iter().any(|held| held == name)
    }
}

/// Whether `radius` is a handle's radius: a finite number of metres above zero, as an `f32`.
pub fn handle_radius_ok(radius: f32) -> bool {
    radius.is_finite() && radius > 0.0
}

/// Each animation's stated handle, by clip name (the header): an animation with no extras, or
/// extras without `handle`, states none.
pub(crate) fn stated_handles(
    document: &gltf::Document,
) -> Result<BTreeMap<String, Handle>, AnimError> {
    let mut out = BTreeMap::new();
    for (name, fields) in extras_of(document)? {
        let Some(handle) = fields.get("handle") else {
            continue;
        };
        out.insert(name.clone(), read_handle(&name, handle)?);
    }
    Ok(out)
}

/// The handle `value` states for the animation `name`, or the refusal the header lists.
fn read_handle(name: &str, value: &gltf::json::Value) -> Result<Handle, AnimError> {
    let refuse = |why: String| AnimError(format!("animation \"{name}\" states its handle {why}"));
    let Some(fields) = value.as_object() else {
        return Err(refuse(format!(
            "as {value}: a handle is an object of its id, kind and radius"
        )));
    };
    if let Some(unknown) = fields
        .keys()
        .find(|key| !matches!(key.as_str(), "id" | "kind" | "radius" | "held"))
    {
        return Err(refuse(format!(
            "with \"{unknown}\", which a handle does not have (it has id, kind, radius and held)"
        )));
    }
    let id = match fields.get("id").and_then(|id| id.as_str()) {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => {
            return Err(refuse(
                "with no id: a handle's id is a name, as haft_13".to_string(),
            ))
        }
    };
    let kind = fields.get("kind");
    let Some(kind) = kind.and_then(|k| k.as_str()).and_then(HandleKind::named) else {
        return Err(refuse(format!(
            "\"{id}\" as of the kind {}: the kinds are haft",
            kind.map_or("none".to_string(), |k| k.to_string())
        )));
    };
    let held = read_held(fields.get("held")).map_err(|why| refuse(format!("\"{id}\" {why}")))?;
    let radius = fields.get("radius");
    match radius.and_then(|r| r.as_f64()).map(|r| r as f32) {
        Some(metres) if handle_radius_ok(metres) => Ok(Handle {
            id,
            kind,
            radius: metres,
            held,
        }),
        _ => Err(refuse(format!(
            "\"{id}\" with the radius {}: a haft's radius is metres, a number above zero",
            radius.map_or("none".to_string(), |r| r.to_string())
        ))),
    }
}

/// The bones a handle's `held` names, sorted; none when it is missing. Refuses a `held` that is
/// not a list of distinct, non-empty names, saying so.
fn read_held(value: Option<&gltf::json::Value>) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let wrong = || format!("with held {value}: held is a list of distinct bone names");
    let list = value.as_array().ok_or_else(wrong)?;
    let mut held = Vec::with_capacity(list.len());
    for name in list {
        match name.as_str() {
            Some(name) if !name.is_empty() && !held.iter().any(|h: &String| h == name) => {
                held.push(name.to_string());
            }
            _ => return Err(wrong()),
        }
    }
    held.sort();
    Ok(held)
}
