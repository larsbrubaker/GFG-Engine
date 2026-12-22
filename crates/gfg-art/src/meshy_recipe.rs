// A generated item's recipe, `art/generated/meshy/<item>/recipe.json`: what Meshy was asked
// for, either a text generation (the prompt, an optional texture prompt) or a concept
// generation (`concept`, one to four drawn PNGs committed under `art/`, the front first, with the texture prompt that paints it and whether Meshy may enhance
// the pictures, off by default since a concept is drawn exact; meshy_concept.rs checks the files),
// and the model; what the item is in the game (its longest side in metres, the triangles and
// texture side it is baked to, which way its front faces, an optional reduce tolerance, and where
// it sits on a real body, `fit`, which `meshy_fit.rs` reads, or how it stands in the world as a
// prop, `stand`, `meshy_stand.rs`); an optional `retexture`, Meshy
// painting the generated model again from its own prompt (`meshy_retexture.rs`, which holds the
// ask's and the record's types and rules); and what generation recorded (for
// text, the preview and refine task ids and the sha256 of the prompts they were asked with; for a
// concept, the task's route as its kind, its id and the sha256 of each picture and of the texture
// prompt; for both, when the last task finished and the original's sha256 and bytes; and the
// retexture's task, what it was asked with and the repainted model's sha256 and bytes). A recipe
// with a `character` block is a whole figure (`meshy_character.rs`): it is built from a concept,
// stands on no body of the game's (`fit` is refused), and may be textured at 2048.
// The recipe is committed; the original it records, `original.glb` beside it, is not (it is tens
// of megabytes: the root .gitignore keeps it out), so its hash is how a bake on any machine knows
// it has the right one.
//
// The recipe is a file format: it carries `format` (`RECIPE_FORMAT`), unknown fields are refused,
// and every field's range is checked with a message saying what it may be. A field the recipe
// leaves out (`ai_model`, `texture_px`, `tolerance`) takes `art/bridge.json`'s value at the time
// it is used. `meshy.rs` drives generation and adoption and writes the recipe back as each id
// becomes known, through `save_recipe`, which replaces the file whole. A recipe whose prompt was
// edited after its generation still loads, so the tool can say why it no longer describes its
// original (`asked_problem`): a resume and a bake refuse it. The same holds for a concept whose
// pictures changed (`meshy_concept::concept_asked_problem`), and for a retexture whose prompt
// or model changed since its task (`meshy_retexture::asked_problem`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::tolerance_problem;
use crate::meshy_character::{character_texture_problem, Character};
use crate::meshy_fit::Fit;
use crate::meshy_retexture::{RetextureAsk, RetextureRecord};
use crate::meshy_stand::Stand;
use crate::origin::sha256_hex;
use crate::{ArtError, Result};

/// The one `format` of a recipe this tool reads and writes.
pub const RECIPE_FORMAT: u32 = 1;

/// The folder of every generated item, relative to the root of the checkout.
pub const MESHY_DIR: &str = "art/generated/meshy";

/// The longest prompt Meshy's text-to-3D takes, in characters.
pub const PROMPT_MAX_CHARS: usize = 800;

/// The longest texture prompt Meshy's refine takes, in characters: the same as the prompt's.
pub const TEXTURE_PROMPT_MAX_CHARS: usize = 800;

/// The fewest and most triangles an item is baked to.
pub const TRIANGLES_RANGE: (usize, usize) = (100, 100_000);

/// The texture sides an item may be baked at: 512 reads the same as 1024 in a hand or on the
/// inventory figure, and 1024 is there for the item that needs it (GENERATED_ITEMS.md).
pub const TEXTURE_SIDES: [u32; 2] = [512, 1024];

/// The axes an item's front may face.
pub const FRONTS: [&str; 6] = ["+x", "-x", "+y", "-y", "+z", "-z"];

/// The largest an item's longest side may be, in metres.
pub const LONGEST_SIDE_MAX_M: f64 = 10.0;

/// One item's recipe, in the key order it is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshyRecipe {
    pub format: u32,
    /// What Meshy's text-to-3D was asked to make; a recipe has this or `concept`, never both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The drawn pictures Meshy's image-to-3D builds the item from: one to four PNGs, paths from
    /// the root of the checkout under `art/`, the front first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept: Option<Vec<String>>,
    /// Whether Meshy may enhance a concept's pictures before it builds; absent, off, so the
    /// drawing is built as drawn. Only with `concept`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_enhancement: Option<bool>,
    /// Whether Meshy paints a concept at its highest texture resolution; absent, not asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hd_texture: Option<bool>,
    /// What the refine (or a concept's task) was asked to paint: for text, absent paints from
    /// the prompt; an item's concept needs one, and a character's, drawn in full colour, may
    /// paint from its pictures alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_prompt: Option<String>,
    /// The Meshy model (`meshy-7.1`); absent, the settings' `meshy.ai_model`, which generation
    /// then writes here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_model: Option<String>,
    /// The item's real longest side, in metres: the bake scales the original's longest extent
    /// along its own principal axes to this, so an item Meshy delivers turned keeps its length.
    pub longest_side_m: f64,
    /// The triangles the game mesh is reduced to.
    pub triangles: usize,
    /// The texture side the bake writes; absent, the settings' `meshy.texture_px`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_px: Option<u32>,
    /// Which way the item's front faces as Meshy delivers it, in Blender's axes once imported
    /// (`+x`, `-x`, `+y`, `-y`, `+z`, `-z`; glTF's front, +Z, imports as `-y`). The check picture
    /// turns the item so its front faces the camera; absent, it is shown as delivered. The bake
    /// does not turn it: placing it on a body is a later step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front: Option<String>,
    /// The reduce tolerance, a percent of the item's size; absent, the settings'
    /// `reduce.tolerance`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    /// Where the item sits on a real body, in its own frame (`meshy_fit.rs`); absent, it is
    /// baked for no body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
    /// How the item stands in the world, for a prop (`meshy_stand.rs`); absent, the bake leaves
    /// it centred on the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stand: Option<Stand>,
    /// Meshy's retexture of the generated model, painting the same mesh again from its own
    /// prompt (`meshy_retexture.rs`); absent, the generation's paint is the item's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retexture: Option<RetextureAsk>,
    /// Set for a whole figure, baked as a rigged game body (`meshy_character.rs`); absent, the
    /// recipe is an item's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<Character>,
    /// What generation recorded, once a task was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
}

/// What generation recorded: each id is written as soon as Meshy gives it, so an interrupted run
/// resumes without paying again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generation {
    /// A concept generation's route, `image-to-3d` or `multi-image-to-3d`; absent for text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A concept generation's one task (the textured mesh).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Text: the preview task (the untextured mesh).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_task: Option<String>,
    /// Text: the sha256 of the prompt the preview was asked with: a recipe whose prompt has
    /// changed since no longer describes its original, and a resume or a bake refuses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_sha256: Option<String>,
    /// A concept: the sha256 of each picture the task was asked with, in the recipe's order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept_sha256: Option<Vec<String>>,
    /// The sha256 of the texture prompt the refine was asked with, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_prompt_sha256: Option<String>,
    /// Text: the refine task (the textured mesh), once asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refine_task: Option<String>,
    /// When the refine (or a concept's task) finished, UTC, as Meshy reported it
    /// (`2026-11-16T03:28:16Z`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The original the refine (or a concept's task) made, once downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalRecord>,
    /// The retexture of the original, once its task was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retexture: Option<RetextureRecord>,
}

/// The original's file reference: kept out of git, so its hash is the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginalRecord {
    pub sha256: String,
    pub bytes: u64,
}

/// Why `model` cannot be a Meshy model id, if it cannot.
pub fn ai_model_problem(model: &str) -> Option<String> {
    if model.is_empty() || model.chars().any(char::is_whitespace) {
        Some(format!(
            "`{model}` must be a Meshy model id with no spaces, like meshy-7.1"
        ))
    } else {
        None
    }
}

/// Why `px` cannot be an item's texture side, if it cannot.
pub fn texture_px_problem(px: u32) -> Option<String> {
    if TEXTURE_SIDES.contains(&px) {
        None
    } else {
        Some(format!(
            "{px} must be 512 or 1024: an item reads the same at 512 in a hand, and 1024 is for \
             the one that needs it"
        ))
    }
}

/// Why `id` cannot be a Meshy task id, if it cannot.
pub(crate) fn task_id_problem(id: &str) -> Option<String> {
    let fits = !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (!fits).then(|| format!("`{id}` is not a Meshy task id (letters, digits and dashes)"))
}

/// Why `item` cannot be an item id, if it cannot: lowercase letters, digits and `_`, as a folder
/// name on every system.
pub fn item_problem(item: &str) -> Option<String> {
    let fits = !item.is_empty()
        && item
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    (!fits).then(|| {
        format!("the item `{item}` must be lowercase letters, digits and `_`, like arming_sword")
    })
}

impl MeshyRecipe {
    /// What makes the recipe unusable, if anything: the first field out of its range.
    pub fn problem(&self) -> Option<String> {
        if self.format != RECIPE_FORMAT {
            return Some(format!(
                "format {} is not the recipe format this tool reads ({RECIPE_FORMAT}): update \
                 the tool or the file",
                self.format
            ));
        }
        if let Some(why) = self.asked_shape_problem() {
            return Some(why);
        }
        if let Some(texture) = &self.texture_prompt {
            let chars = texture.chars().count();
            if texture.trim().is_empty() || chars > TEXTURE_PROMPT_MAX_CHARS {
                return Some(format!(
                    "texture_prompt has {chars} characters: it must say something, in at most \
                     {TEXTURE_PROMPT_MAX_CHARS} (Meshy's limit), or be left out to paint from \
                     the prompt"
                ));
            }
        }
        if let Some(why) = self.ai_model.as_deref().and_then(ai_model_problem) {
            return Some(format!("ai_model {why}"));
        }
        if !(self.longest_side_m > 0.0 && self.longest_side_m <= LONGEST_SIDE_MAX_M) {
            return Some(format!(
                "longest_side_m {} must be the item's longest side in metres, above 0 and at \
                 most {LONGEST_SIDE_MAX_M}",
                self.longest_side_m
            ));
        }
        let (fewest, most) = TRIANGLES_RANGE;
        if !(fewest..=most).contains(&self.triangles) {
            return Some(format!(
                "triangles {} must be from {fewest} to {most}: an item is a few thousand",
                self.triangles
            ));
        }
        let side_problem = match self.character {
            Some(_) => character_texture_problem,
            None => texture_px_problem,
        };
        if let Some(why) = self.texture_px.and_then(side_problem) {
            return Some(format!("texture_px {why}"));
        }
        if let Some(why) = self.character_shape_problem() {
            return Some(why);
        }
        if let Some(front) = self.front.as_deref() {
            if !FRONTS.contains(&front) {
                return Some(format!(
                    "front `{front}` must be one of {}: the axis the item's front faces",
                    FRONTS.join(", ")
                ));
            }
        }
        if let Some(why) = self.tolerance.and_then(tolerance_problem) {
            return Some(format!("tolerance {why}"));
        }
        if let Some(why) = self.fit.as_ref().and_then(Fit::problem) {
            return Some(why);
        }
        if let Some(why) = self.stand.as_ref().and_then(Stand::problem) {
            return Some(why);
        }
        if self.stand.is_some() && (self.fit.is_some() || self.character.is_some()) {
            return Some(
                "`stand` makes the item a prop, and a `fit` or a `character` a thing worn or a \
                 figure: keep one of them"
                    .to_string(),
            );
        }
        if let Some(why) = self
            .retexture
            .as_ref()
            .and_then(crate::meshy_retexture::ask_problem)
        {
            return Some(why);
        }
        let generation = self.generation.as_ref()?;
        if let Some(record) = &generation.retexture {
            let original = generation.original.as_ref();
            let ask = self.retexture.as_ref();
            if let Some(why) = crate::meshy_retexture::record_problem(record, ask, original) {
                return Some(why);
            }
        }
        if generation.kind.is_some() != self.concept.is_some() {
            return Some(if self.concept.is_some() {
                "generation records a text generation (preview_task), and the recipe is a \
                 concept: take the generation out to pay for a new one"
                    .to_string()
            } else {
                "generation records a concept generation (kind), and the recipe has a prompt: \
                 take the generation out to pay for a new one"
                    .to_string()
            });
        }
        if let Some(why) = generation.problem() {
            return Some(why);
        }
        let asked = generation.concept_sha256.as_ref().map(Vec::len);
        (asked.is_some() && asked != self.concept.as_ref().map(Vec::len)).then(|| {
            "generation.concept_sha256 records another number of pictures than concept names: \
             take the generation out to pay for a new one"
                .to_string()
        })
    }

    /// Why the `character` block and the rest of the recipe do not make one figure, if they
    /// do not.
    fn character_shape_problem(&self) -> Option<String> {
        let character = self.character.as_ref()?;
        if self.concept.is_none() {
            return Some(
                "a character is built from a `concept`, a figure drawn in the A pose its rig is \
                 fitted to: a prompt alone gives no pose to fit"
                    .to_string(),
            );
        }
        if self.fit.is_some() {
            return Some(
                "`fit` places an item on a body, and a `character` is a body of its own: take \
                 one of them out"
                    .to_string(),
            );
        }
        character.problem()
    }

    /// Why what the recipe asks Meshy for is not one text or one concept generation, if it is
    /// not: the prompt or the concept (never both, never neither), and what goes with each.
    fn asked_shape_problem(&self) -> Option<String> {
        match (&self.prompt, &self.concept) {
            (Some(_), Some(_)) | (None, None) => Some(
                "a recipe has a `prompt` (Meshy's text-to-3D) or a `concept` (one to four drawn \
                 pictures for its image-to-3D, with a texture_prompt), never both and never \
                 neither"
                    .to_string(),
            ),
            (Some(prompt), None) => {
                let prompt_chars = prompt.chars().count();
                if prompt.trim().is_empty() || prompt_chars > PROMPT_MAX_CHARS {
                    return Some(format!(
                        "prompt has {prompt_chars} characters: it must say something, in at \
                         most {PROMPT_MAX_CHARS} (Meshy's limit)"
                    ));
                }
                if self.image_enhancement.is_some() {
                    return Some(
                        "image_enhancement is for a concept's pictures: a text recipe has none"
                            .to_string(),
                    );
                }
                self.hd_texture.is_some().then(|| {
                    "hd_texture is for a concept's task: a text recipe has none".to_string()
                })
            }
            (None, Some(concept)) => {
                if let Some(why) = crate::meshy_concept::concept_list_problem(concept) {
                    return Some(why);
                }
                (self.texture_prompt.is_none() && self.character.is_none()).then(|| {
                    "a concept needs a texture_prompt: its one task paints the item as it builds \
                     it, and the pictures alone leave the materials to guesswork"
                        .to_string()
                })
            }
        }
    }
}

/// Why `hash` cannot be a sha256 in hex, if it cannot.
pub(crate) fn sha256_problem(hash: &str) -> Option<String> {
    let hex = hash.len() == 64
        && hash
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    (!hex).then(|| format!("`{hash}` must be 64 lowercase hex digits"))
}

impl MeshyRecipe {
    /// The sha256 of the prompt (absent for a concept) and of the texture prompt, as a
    /// generation records them.
    pub fn asked_hashes(&self) -> (Option<String>, Option<String>) {
        (
            self.prompt.as_deref().map(|p| sha256_hex(p.as_bytes())),
            self.texture_prompt
                .as_deref()
                .map(|t| sha256_hex(t.as_bytes())),
        )
    }

    /// Why the recipe no longer describes the original its generation records, if it does not:
    /// its prompt or texture prompt is not the one the tasks were asked with, or its retexture's
    /// prompt or model not the one its task was asked with. A concept's
    /// pictures are files, checked by `meshy_concept::concept_asked_problem`.
    pub fn asked_problem(&self) -> Option<String> {
        let generation = self.generation.as_ref()?;
        let (prompt, texture) = self.asked_hashes();
        if prompt != generation.prompt_sha256 {
            return Some(
                "its prompt is not the one that made its original (generation.prompt_sha256 is \
                 another's): put the prompt back as it was, or take the generation out to pay \
                 for a new one"
                    .to_string(),
            );
        }
        if texture != generation.texture_prompt_sha256 {
            return Some(
                "its texture_prompt is not the one that made its original \
                 (generation.texture_prompt_sha256 records another): put it back as it was, or \
                 take the generation out to pay for a new one"
                    .to_string(),
            );
        }
        crate::meshy_retexture::asked_problem(
            self.retexture.as_ref(),
            generation.retexture.as_ref(),
        )
    }
}

impl Generation {
    /// What makes the record unusable, if anything.
    fn problem(&self) -> Option<String> {
        if let Some(why) = self.shape_problem() {
            return Some(why);
        }
        if let Some(why) = self.preview_task.as_deref().and_then(task_id_problem) {
            return Some(format!("generation.preview_task {why}"));
        }
        if let Some(why) = self.task.as_deref().and_then(task_id_problem) {
            return Some(format!("generation.task {why}"));
        }
        if let Some(why) = self.prompt_sha256.as_deref().and_then(sha256_problem) {
            return Some(format!("generation.prompt_sha256 {why}"));
        }
        if let Some(why) = self
            .concept_sha256
            .iter()
            .flatten()
            .find_map(|h| sha256_problem(h))
        {
            return Some(format!("generation.concept_sha256 {why}"));
        }
        if let Some(why) = self
            .texture_prompt_sha256
            .as_deref()
            .and_then(sha256_problem)
        {
            return Some(format!("generation.texture_prompt_sha256 {why}"));
        }
        if let Some(why) = self.refine_task.as_deref().and_then(task_id_problem) {
            return Some(format!("generation.refine_task {why}"));
        }
        let Some(original) = &self.original else {
            return None;
        };
        if self.kind.is_none() && self.refine_task.is_none() {
            return Some(
                "generation.original is recorded with no refine_task: the original is the \
                 refine's model"
                    .to_string(),
            );
        }
        if let Some(why) = sha256_problem(&original.sha256) {
            return Some(format!("generation.original.sha256 {why}"));
        }
        (original.bytes == 0).then(|| "generation.original.bytes must be above 0".to_string())
    }
}

impl Generation {
    /// The first task the generation asked for: a concept's one task, or text's preview.
    pub fn first_task(&self) -> &str {
        self.task
            .as_deref()
            .or(self.preview_task.as_deref())
            .unwrap_or("")
    }

    /// Why the record is neither a whole text generation nor a whole concept one, if it is not.
    fn shape_problem(&self) -> Option<String> {
        match self.kind.as_deref() {
            None => {
                let whole = self.preview_task.is_some()
                    && self.prompt_sha256.is_some()
                    && self.task.is_none()
                    && self.concept_sha256.is_none();
                (!whole).then(|| {
                    "generation of a text recipe records its preview_task and prompt_sha256 \
                     (then refine_task), and no task, kind or concept_sha256"
                        .to_string()
                })
            }
            Some(kind) => {
                if ![
                    crate::meshy_api::IMAGE_ROUTE,
                    crate::meshy_api::MULTI_IMAGE_ROUTE,
                ]
                .contains(&kind)
                {
                    return Some(format!(
                        "generation.kind `{kind}` must be image-to-3d or multi-image-to-3d"
                    ));
                }
                let whole = self.task.is_some()
                    && self.concept_sha256.is_some()
                    && self.preview_task.is_none()
                    && self.prompt_sha256.is_none()
                    && self.refine_task.is_none();
                if !whole {
                    return Some(
                        "generation of a concept records its kind, task and concept_sha256, and \
                         no preview_task, prompt_sha256 or refine_task"
                            .to_string(),
                    );
                }
                let pictures = self.concept_sha256.as_ref().map_or(0, Vec::len);
                let agrees = if kind == crate::meshy_api::IMAGE_ROUTE {
                    pictures == 1
                } else {
                    (2..=crate::meshy_concept::CONCEPT_MAX).contains(&pictures)
                };
                (!agrees).then(|| {
                    format!(
                        "generation.kind `{kind}` was asked with {pictures} pictures: image-to-3d \
                         takes one, multi-image-to-3d two to {}",
                        crate::meshy_concept::CONCEPT_MAX
                    )
                })
            }
        }
    }

    /// The last task the generation asked for, the one whose model is the original: text's
    /// refine, or a concept's one task.
    pub fn last_task(&self) -> Option<&str> {
        match self.kind {
            Some(_) => self.task.as_deref(),
            None => self.refine_task.as_deref(),
        }
    }
}

/// The folder of `item` under the checkout rooted at `root`.
pub fn item_dir(root: &Path, item: &str) -> PathBuf {
    root.join(MESHY_DIR).join(item)
}

/// The recipe of `item`.
pub fn recipe_path(root: &Path, item: &str) -> PathBuf {
    item_dir(root, item).join("recipe.json")
}

/// Where `item`'s original lives on this machine, ignored by git.
pub fn original_path(root: &Path, item: &str) -> PathBuf {
    item_dir(root, item).join("original.glb")
}

/// Parses a recipe's text; `path` names it in errors.
pub fn parse_recipe(text: &str, path: &Path) -> Result<MeshyRecipe> {
    let recipe: MeshyRecipe = serde_json::from_str(text)
        .map_err(|e| ArtError::new(format!("{} is not a valid recipe: {e}", path.display())))?;
    match recipe.problem() {
        Some(why) => Err(ArtError::new(format!("{}: {why}", path.display()))),
        None => Ok(recipe),
    }
}

/// Loads the recipe at `path`.
pub fn load_recipe(path: &Path) -> Result<MeshyRecipe> {
    let text = fs::read_to_string(path).map_err(|e| {
        ArtError::new(format!(
            "could not read the recipe {}: {e}. An item's recipe is {MESHY_DIR}/<item>/recipe.json",
            path.display()
        ))
    })?;
    parse_recipe(&text, path)
}

/// The recipe as it is written: pretty JSON with a closing newline.
pub fn recipe_text(recipe: &MeshyRecipe) -> Result<String> {
    let mut text = serde_json::to_string_pretty(recipe)
        .map_err(|e| ArtError::new(format!("could not encode the recipe: {e}")))?;
    text.push('\n');
    Ok(text)
}

/// Writes `bytes` to `path` whole: into a file beside it, then renamed over it, so a run stopped
/// part way never leaves half a file.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)
            .map_err(|e| ArtError::new(format!("could not create {}: {e}", dir.display())))?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".writing");
    let beside = path.with_file_name(format!(".{}", name.to_string_lossy()));
    fs::write(&beside, bytes)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", beside.display())))?;
    fs::rename(&beside, path)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", path.display())))
}

/// Checks `recipe` and writes it to `path`, replacing the file whole.
pub fn save_recipe(path: &Path, recipe: &MeshyRecipe) -> Result<()> {
    if let Some(why) = recipe.problem() {
        return Err(ArtError::new(format!(
            "{}: not written, because {why}",
            path.display()
        )));
    }
    write_whole(path, recipe_text(recipe)?.as_bytes())
}

/// `ms` milliseconds after 1970-01-01 UTC, as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_from_millis(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = (seconds / 86_400) as i64;
    let in_day = seconds % 86_400;
    // Days to a civil date in the proleptic Gregorian calendar, by 400-year eras.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}
