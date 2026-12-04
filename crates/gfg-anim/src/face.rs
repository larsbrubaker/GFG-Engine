//! A face: named controls, numbers from 0 to 1 (`jawOpen`, `eyeBlinkLeft`, ...), each turning
//! some of the skeleton's near face bones (Docs/Technical/SKELETONS.md, "The face: bones under
//! controls"). A face file (read for its form by the game's face file reader, which refuses a key
//! given twice, and handed here as a `Face` by names) says, for each control, how far each bone
//! it moves turns when the control is full, and optionally corrections: a turn laid on where two
//! or more controls fight (lips closed over an open jaw), at the product of their values.
//!
//! Each turn is a quaternion in the bone's own local frame as `gltf_read` reads the glb: the
//! bone's local rotation at full is its rotation · turn. A frame lays every control on in the
//! face's control order (sorted by name, so the order a file lists them in changes no bit),
//! then every correction in the file's order (each turn bound normalised with w >= 0, so every
//! value lays it on in one sign): for each term, `rotation = rotation ·
//! slerp(identity, turn, value)`. Bones are independent, so this is, for each bone, its rotation
//! times the product of its controls' terms and then its corrections'. A value of 0 lays
//! nothing on, so a face at rest leaves the pose bit for bit as it was; a value of 1 lays the
//! file's turn on as it is.
//!
//! `Face::bind` resolves every name against one `Skeleton` and checks every turn once, as
//! `Clip::bind` and `Drivers::bind` do (`clip.rs`, `drive.rs`), so `BoundFace::apply` walks
//! indices with nothing left to fail. A face may turn only near bones: a far bone is the clips'
//! to pose, and a face turning one would fight them. So a far pose (`Skeleton::far_len` bones)
//! holds none of the face's bones and `apply` leaves it untouched: a face moves only on a near
//! figure. A value outside 0..1 is refused where it is set (`BoundFace::set`), never clamped.

use glam::Quat;

use crate::error::AnimError;
use crate::pose::Pose;
use crate::skeleton::Skeleton;

/// How far from 1 a turn's length may be: a file's turns are written with a few decimals, and
/// each is bound normalised.
pub const TURN_UNIT_TOLERANCE: f32 = 1e-3;

/// One turn of one bone, by name, as the file gives it.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceTurn {
    pub bone: String,
    /// `[x, y, z, w]`, in the bone's local frame.
    pub turn: [f32; 4],
}

/// One control: its name and the turns of the bones it moves when full.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceControl {
    pub name: String,
    pub turns: Vec<FaceTurn>,
}

/// A turn laid on at the product of two or more controls' values.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceCorrection {
    pub controls: Vec<String>,
    pub turns: Vec<FaceTurn>,
}

/// A face by names, as its file gives it: its controls and corrections in the file's order
/// (`bind` lays the controls on in name order).
#[derive(Clone, PartialEq, Debug)]
pub struct Face {
    /// The file it was read from, named in every refusal.
    pub file: String,
    pub controls: Vec<FaceControl>,
    pub corrections: Vec<FaceCorrection>,
}

/// One term of a bound face: a bone turned by `turn` at the product of `controls`' values.
#[derive(Clone, PartialEq, Debug)]
struct Term {
    bone: usize,
    turn: Quat,
    /// Indices into the face's controls: one for a control's term, two or more, sorted, for a
    /// correction's.
    controls: Vec<usize>,
}

/// A face bound to one skeleton by `Face::bind`: everything by index, every turn unit length.
#[derive(Clone, PartialEq, Debug)]
pub struct BoundFace {
    file: String,
    /// The name of the skeleton it was bound to.
    skeleton: String,
    /// Every bone of the skeleton: the length of the pose `apply` turns.
    bones: usize,
    /// The controls' names, sorted.
    controls: Vec<String>,
    /// The controls' terms in control order, then the corrections' in file order.
    terms: Vec<Term>,
}

/// A value for each control of one bound face, in its control order, each in 0..1; made by
/// `BoundFace::rest` (all 0) and changed by `BoundFace::set`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct FaceValues {
    values: Vec<f32>,
}

impl FaceValues {
    /// Each control's value, in the face's control order.
    pub fn values(&self) -> &[f32] {
        &self.values
    }
}

impl Face {
    /// The face resolved against `skeleton`. Refuses, naming the file, the control (or the
    /// correction) and the bone: a bone the skeleton lacks; a far bone (clips pose it, and the
    /// face would fight them); a turn that is not finite or not of unit length within
    /// `TURN_UNIT_TOLERANCE`; a correction naming a control the face lacks, the same control
    /// twice, or fewer than two; a control or correction that turns no bone; a control listed
    /// twice; a face with no controls.
    pub fn bind(&self, skeleton: &Skeleton) -> Result<BoundFace, AnimError> {
        let file = &self.file;
        if self.controls.is_empty() {
            return Err(AnimError(format!(
                "face file \"{file}\": has no controls: an empty face moves nothing"
            )));
        }
        // Bound in name order whatever order `controls` lists them in; unique names leave the
        // sort no ties.
        let mut order: Vec<&FaceControl> = self.controls.iter().collect();
        order.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(pair) = order.windows(2).find(|pair| pair[0].name == pair[1].name) {
            return Err(AnimError(format!(
                "face file \"{file}\": control \"{}\" is listed twice",
                pair[0].name
            )));
        }
        let names: Vec<String> = order.iter().map(|c| c.name.clone()).collect();
        let mut terms = Vec::new();
        for (index, control) in order.iter().enumerate() {
            let at = format!("control \"{}\"", control.name);
            if control.turns.is_empty() {
                return Err(AnimError(format!(
                    "face file \"{file}\", {at}: turns no bone"
                )));
            }
            for turn in &control.turns {
                terms.push(bind_turn(file, &at, skeleton, turn, vec![index])?);
            }
        }
        for (number, correction) in self.corrections.iter().enumerate() {
            let at = format!(
                "correction {} ({})",
                number + 1,
                correction.controls.join(", ")
            );
            let refuse = |why: String| AnimError(format!("face file \"{file}\", {at}: {why}"));
            if correction.controls.len() < 2 {
                return Err(refuse(
                    "names fewer than two controls: a correction mends where controls fight"
                        .to_string(),
                ));
            }
            let mut controls = Vec::with_capacity(correction.controls.len());
            for name in &correction.controls {
                let index = names.binary_search(name).map_err(|_| {
                    refuse(format!(
                        "names control \"{name}\", which the face does not have"
                    ))
                })?;
                controls.push(index);
            }
            controls.sort_unstable();
            if let Some(pair) = controls.windows(2).find(|pair| pair[0] == pair[1]) {
                return Err(refuse(format!(
                    "names control \"{}\" twice",
                    names.get(pair[0]).map_or("", String::as_str)
                )));
            }
            if correction.turns.is_empty() {
                return Err(refuse("turns no bone".to_string()));
            }
            for turn in &correction.turns {
                terms.push(bind_turn(file, &at, skeleton, turn, controls.clone())?);
            }
        }
        Ok(BoundFace {
            file: file.clone(),
            skeleton: skeleton.name().to_string(),
            bones: skeleton.len(),
            controls: names,
            terms,
        })
    }
}

impl BoundFace {
    /// The file the face was read from.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The name of the skeleton the face was bound to.
    pub fn skeleton(&self) -> &str {
        &self.skeleton
    }

    /// The controls' names, sorted: the order of `FaceValues::values`.
    pub fn controls(&self) -> &[String] {
        &self.controls
    }

    /// Every control at 0: a face at rest, which `apply` lays nothing of.
    pub fn rest(&self) -> FaceValues {
        FaceValues {
            values: vec![0.0; self.controls.len()],
        }
    }

    /// `control` of `values` set to `value`. Refuses a control the face does not have (naming
    /// those it has) and a value that is not a number from 0 to 1, leaving `values` as it was.
    pub fn set(&self, values: &mut FaceValues, control: &str, value: f32) -> Result<(), AnimError> {
        let index = self
            .controls
            .binary_search_by(|name| name.as_str().cmp(control));
        let Ok(index) = index else {
            return Err(AnimError(format!(
                "face file \"{}\" has no control \"{control}\"; it has: {}",
                self.file,
                self.controls.join(", ")
            )));
        };
        if !(value.is_finite() && (0.0..=1.0).contains(&value)) {
            return Err(AnimError(format!(
                "face file \"{}\", control \"{control}\": the value {value} is not a number from \
                 0 to 1",
                self.file
            )));
        }
        if values.values.len() != self.controls.len() {
            values.values = vec![0.0; self.controls.len()];
        }
        if let Some(slot) = values.values.get_mut(index) {
            *slot = value;
        }
        Ok(())
    }

    /// Each control that turns bone `bone` by itself (no correction), as its index (`index_of`)
    /// and its turn when full in the bone's own frame (bound normalised), in control order: for
    /// a reader that must know how far each control turns a bone (the gaze's eyes, measured
    /// against each eye's forward), so no control is known by its name.
    pub fn controls_turning(&self, bone: usize) -> impl Iterator<Item = (usize, Quat)> + '_ {
        (self.terms.iter())
            .filter(move |term| term.bone == bone && term.controls.len() == 1)
            .map(|term| (term.controls[0], term.turn))
    }

    /// The index of `control` among `controls`, the slot `set_at` writes; None for a control
    /// the face does not have.
    pub fn index_of(&self, control: &str) -> Option<usize> {
        (self.controls)
            .binary_search_by(|name| name.as_str().cmp(control))
            .ok()
    }

    /// The control at `index` (`index_of`) of `values` set to `value` held within 0..1 (a value
    /// that is not a number rests): for a caller laying values it already holds in range each
    /// frame, with no name looked up and nothing to refuse. An index past the controls is passed
    /// over.
    pub fn set_at(&self, values: &mut FaceValues, index: usize, value: f32) {
        if values.values.len() != self.controls.len() {
            values.values = vec![0.0; self.controls.len()];
        }
        let value = if value.is_nan() {
            0.0
        } else {
            value.clamp(0.0, 1.0)
        };
        if let Some(slot) = values.values.get_mut(index) {
            *slot = value;
        }
    }

    /// Each bone the face moves in `pose` turned by its controls at `values`, then by the
    /// corrections (the file header). A pose that is not of every bone of the skeleton (a far
    /// pose, which holds none of the face's bones) is left untouched, as is every bone when
    /// every value is 0.
    pub fn apply(&self, values: &FaceValues, pose: &mut Pose) {
        if pose.locals.len() != self.bones {
            return;
        }
        for term in &self.terms {
            let mut weight: Option<f32> = None;
            for &control in &term.controls {
                let value = values.values.get(control).copied().unwrap_or(0.0);
                weight = Some(match weight {
                    Some(weight) => weight * value,
                    None => value,
                });
            }
            let weight = weight.unwrap_or(0.0);
            if weight == 0.0 {
                continue;
            }
            let turn = if weight == 1.0 {
                term.turn
            } else {
                Quat::IDENTITY.slerp(term.turn, weight)
            };
            if let Some(local) = pose.locals.get_mut(term.bone) {
                local.rotation *= turn;
            }
        }
    }
}

/// One turn bound: its bone found and near, its quaternion finite, unit length, normalised and
/// put in the w >= 0 half.
fn bind_turn(
    file: &str,
    at: &str,
    skeleton: &Skeleton,
    turn: &FaceTurn,
    controls: Vec<usize>,
) -> Result<Term, AnimError> {
    let bone_name = &turn.bone;
    let refuse = |why: String| {
        AnimError(format!(
            "face file \"{file}\", {at}, bone \"{bone_name}\" (skeleton \"{}\"): {why}",
            skeleton.name()
        ))
    };
    let bone = skeleton
        .joint_index(bone_name)
        .ok_or_else(|| refuse("is no bone of the skeleton".to_string()))?;
    if bone < skeleton.far_len() {
        return Err(refuse(
            "is a far bone, posed by clips: a face turns only near bones".to_string(),
        ));
    }
    let [x, y, z, w] = turn.turn;
    let quat = Quat::from_xyzw(x, y, z, w);
    let length = quat.length();
    if !(quat.is_finite() && (length - 1.0).abs() <= TURN_UNIT_TOLERANCE) {
        return Err(refuse(format!(
            "its turn [{x}, {y}, {z}, {w}] is not a unit quaternion (its length is {length})"
        )));
    }
    // One sign for every turn (w >= 0): `slerp` from identity takes the short way, so with the
    // other sign a value just below 1 and 1 itself would lay on one turn in two signs.
    let unit = quat / length;
    let turn = if unit.w < 0.0 { -unit } else { unit };
    Ok(Term {
        bone,
        turn,
        controls,
    })
}
