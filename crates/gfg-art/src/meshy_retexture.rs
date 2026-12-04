// A generated item repainted by Meshy's retexture after its generation made it: for a
// concept whose drawing's plain colours image-to-3D copied in place of the recipe's texture prompt, the recipe's `retexture` ask
// (`RetextureAsk`: the `text_style_prompt` and the retexture model) has Meshy paint the same
// mesh again. The retexture is the stage after the generation, as text's refine follows its
// preview: meshy.rs's `generate` runs `generate` here once the generation's original is here at
// its recorded hash. It sends that original (`original.glb`, never overwritten, so a second
// paint try needs no live generation task) as a `data:application/octet-stream;base64,` URI
// (`model_uri_problem` refuses one over Meshy's 100 MB data-URI limit before anything is
// asked), with the original's UVs kept and PBR maps on (`meshy_api::RetextureRequest`), records
// the task in `generation.retexture` (`RetextureRecord`) the moment Meshy gives its id, waits
// on it and downloads the repainted model to `retextured.glb` beside the original, which git
// ignores as it ignores the original.
//
// Meshy does not promise the repainted model keeps the mesh, and the recipe's `fit` points were
// measured on the generation's: before it is recorded, `meshy_shape_kept::shape_kept_problem`
// measures the two surfaces and a repainted model whose surface moved is refused and never
// written. A resume asks for no task the record names (it waits on the recorded one and
// downloads it again while Meshy keeps it, three days), does nothing when the repainted model is
// here at its recorded hash, and is refused, as a bake is, when the ask's prompt or model is
// not the one the recorded task was asked with (`asked_problem`). meshy_recipe.rs holds the
// fields on the recipe and calls `ask_problem` and `record_problem` from its range checks.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::MeshySettings;
use crate::meshy::{record_new_task, say, wait, Api};
use crate::meshy_api::{self, RetextureRequest, RETEXTURE_ROUTE};
use crate::meshy_recipe::{
    ai_model_problem, item_dir, load_recipe, original_path, save_recipe, sha256_problem,
    task_id_problem, write_whole, OriginalRecord,
};
use crate::origin::{sha256_hex, FileReport};
use crate::{ArtError, Result};

/// The longest prompt Meshy's retexture takes (`text_style_prompt`), in characters.
pub const RETEXTURE_PROMPT_MAX_CHARS: usize = 800;

/// The models Meshy's retexture route takes, as its documentation lists them: any other is
/// refused before a task is paid for.
pub const RETEXTURE_MODELS: [&str; 5] =
    ["meshy-6-lite", "meshy-6", "meshy-7", "meshy-n1", "latest"];

/// The most bytes Meshy takes as a `data:` URI for the model it repaints: 100 MB. Held against
/// the whole URI, as sent, so a model Meshy would refuse is never sent.
pub const MODEL_URI_MAX_BYTES: usize = 100_000_000;

/// What a failed retexture task's error tells the developer to do: the generation and its
/// original stand, so only the retexture is paid for again.
pub const RETEXTURE_CLEAR: &str = "take generation.retexture out of the recipe to pay for a new \
     retexture (keep the generation: its original and the fit measured on it stand)";

/// The `data:` URI prefix the model is sent under.
const MODEL_URI_PREFIX: &str = "data:application/octet-stream;base64,";

/// What a recipe asks Meshy's retexture for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetextureAsk {
    /// What the repainted model looks like (Meshy's `text_style_prompt`).
    pub prompt: String,
    /// The retexture model, one of `RETEXTURE_MODELS`.
    pub ai_model: String,
}

/// What the retexture recorded: its task the moment Meshy gives it, then the repainted model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetextureRecord {
    pub task: String,
    /// The model the task was asked with.
    pub ai_model: String,
    /// The sha256 of the prompt the task was asked with.
    pub prompt_sha256: String,
    /// The sha256 of the generation's original the task repainted.
    pub painted_sha256: String,
    /// When the task finished, UTC, as Meshy reported it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The repainted model, `retextured.glb`, once downloaded and its surface checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retextured: Option<OriginalRecord>,
}

/// Where `item`'s repainted model lives on this machine, ignored by git.
pub fn retextured_path(root: &Path, item: &str) -> PathBuf {
    item_dir(root, item).join("retextured.glb")
}

/// Why `ask` cannot be a recipe's retexture ask, if it cannot.
pub fn ask_problem(ask: &RetextureAsk) -> Option<String> {
    let chars = ask.prompt.chars().count();
    if ask.prompt.trim().is_empty() || chars > RETEXTURE_PROMPT_MAX_CHARS {
        return Some(format!(
            "retexture.prompt has {chars} characters: it must say something, in at most \
             {RETEXTURE_PROMPT_MAX_CHARS} (Meshy's limit)"
        ));
    }
    if let Some(why) = ai_model_problem(&ask.ai_model) {
        return Some(format!("retexture.ai_model {why}"));
    }
    (!RETEXTURE_MODELS.contains(&ask.ai_model.as_str())).then(|| {
        format!(
            "retexture.ai_model `{}` is not a model Meshy's retexture takes: one of {}",
            ask.ai_model,
            RETEXTURE_MODELS.join(", ")
        )
    })
}

/// Why `record` cannot be a generation's retexture record, if it cannot. `ask` is what the
/// recipe asks, `original` the generation's original.
pub fn record_problem(
    record: &RetextureRecord,
    ask: Option<&RetextureAsk>,
    original: Option<&OriginalRecord>,
) -> Option<String> {
    if ask.is_none() {
        return Some(
            "generation.retexture is recorded and the recipe asks for no retexture: put the \
             recipe's `retexture` back, or take generation.retexture out"
                .to_string(),
        );
    }
    if let Some(why) = task_id_problem(&record.task) {
        return Some(format!("generation.retexture.task {why}"));
    }
    if let Some(why) = ai_model_problem(&record.ai_model) {
        return Some(format!("generation.retexture.ai_model {why}"));
    }
    if let Some(why) = sha256_problem(&record.prompt_sha256) {
        return Some(format!("generation.retexture.prompt_sha256 {why}"));
    }
    if let Some(why) = sha256_problem(&record.painted_sha256) {
        return Some(format!("generation.retexture.painted_sha256 {why}"));
    }
    if original.map(|o| o.sha256.as_str()) != Some(record.painted_sha256.as_str()) {
        return Some(
            "generation.retexture.painted_sha256 is not generation.original's sha256: the \
             retexture repaints the generation's original, so take generation.retexture out to \
             pay for one of this original"
                .to_string(),
        );
    }
    let model = record.retextured.as_ref()?;
    if let Some(why) = sha256_problem(&model.sha256) {
        return Some(format!("generation.retexture.retextured.sha256 {why}"));
    }
    (model.bytes == 0).then(|| "generation.retexture.retextured.bytes must be above 0".to_string())
}

/// Why the recipe's retexture ask is not the one its recorded task was asked with, if it is not.
pub fn asked_problem(
    ask: Option<&RetextureAsk>,
    record: Option<&RetextureRecord>,
) -> Option<String> {
    let (ask, record) = (ask?, record?);
    if sha256_hex(ask.prompt.as_bytes()) != record.prompt_sha256 {
        return Some(
            "its retexture.prompt is not the one its retexture task was asked with \
             (generation.retexture.prompt_sha256 records another): put it back as it was, or \
             take generation.retexture out to pay for a new one"
                .to_string(),
        );
    }
    (ask.ai_model != record.ai_model).then(|| {
        format!(
            "its retexture.ai_model `{}` is not the model its retexture task was asked with \
             (`{}`): put it back as it was, or take generation.retexture out to pay for a new one",
            ask.ai_model, record.ai_model
        )
    })
}

/// Why a model of `bytes` cannot be sent to Meshy's retexture as a `data:` URI, if it cannot:
/// the URI it makes is over `MODEL_URI_MAX_BYTES`.
pub fn model_uri_problem(bytes: usize) -> Option<String> {
    let uri = MODEL_URI_PREFIX.len() + bytes.div_ceil(3) * 4;
    (uri > MODEL_URI_MAX_BYTES).then(|| {
        format!(
            "the original is {bytes} bytes, {uri} as the data URI Meshy's retexture takes, over \
             its limit of {MODEL_URI_MAX_BYTES}: it cannot be sent"
        )
    })
}

/// `bytes` of a model as the `data:` URI Meshy's retexture takes in place of its address.
pub fn model_data_uri(bytes: &[u8]) -> String {
    use base64::Engine;
    format!(
        "{MODEL_URI_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Runs the retexture stage of `item` (its recipe at `path`) when its recipe asks for one: asks
/// for the task unless the generation records it, records it at once, waits on it, downloads the
/// repainted model, checks its surface is the original's and records it; does nothing when the
/// recorded repainted model is already here. meshy.rs's `generate` calls it once the original is
/// here at its recorded hash, and has refused a recipe whose ask changed since its task.
pub fn generate(
    root: &Path,
    item: &str,
    path: &Path,
    settings: &MeshySettings,
    key: &str,
    out: &mut dyn Write,
) -> Result<()> {
    let mut recipe = load_recipe(path)?;
    let Some(ask) = recipe.retexture.clone() else {
        return Ok(());
    };
    let mut generation = recipe
        .generation
        .clone()
        .ok_or_else(|| ArtError::new("the recipe lost its generation"))?;
    let painted = generation.original.clone().ok_or_else(|| {
        ArtError::new(format!(
            "{} records no original to repaint: the generation finishes first",
            path.display()
        ))
    })?;
    let retextured = retextured_path(root, item);
    if let Some(model) = generation
        .retexture
        .as_ref()
        .and_then(|r| r.retextured.as_ref())
    {
        if std::fs::read(&retextured).is_ok_and(|b| sha256_hex(&b) == model.sha256) {
            return say(
                out,
                &format!(
                    "{} is already here with the recorded sha256: nothing to do",
                    retextured.display()
                ),
            );
        }
    }
    let original_file = original_path(root, item);
    let original = std::fs::read(&original_file).map_err(|e| {
        ArtError::new(format!(
            "could not read the original {}: {e}",
            original_file.display()
        ))
    })?;
    let sha256 = sha256_hex(&original);
    if sha256 != painted.sha256 {
        return Err(ArtError::new(format!(
            "{} has sha256 {sha256}, and {} records {}: it is not the original to repaint",
            original_file.display(),
            path.display(),
            painted.sha256
        )));
    }
    let mut record = match generation.retexture.clone() {
        Some(record) => record,
        None => {
            if let Some(why) = model_uri_problem(original.len()) {
                return Err(ArtError::new(format!("{}: {why}", path.display())));
            }
            let model_url = model_data_uri(&original);
            let body = RetextureRequest {
                model_url: &model_url,
                prompt: &ask.prompt,
                ai_model: &ask.ai_model,
            }
            .body();
            let id = meshy_api::create_task(&settings.image_endpoint, RETEXTURE_ROUTE, key, &body)?;
            let record = RetextureRecord {
                task: id.clone(),
                ai_model: ask.ai_model.clone(),
                prompt_sha256: sha256_hex(ask.prompt.as_bytes()),
                painted_sha256: painted.sha256.clone(),
                finished_at: None,
                retextured: None,
            };
            generation.retexture = Some(record.clone());
            recipe.generation = Some(generation.clone());
            record_new_task(
                path,
                &recipe,
                "retexture",
                &id,
                "generation.retexture",
                &record,
            )?;
            say(out, &format!("retexture task {id} asked for (recorded)"))?;
            record
        }
    };
    let api = Api {
        endpoint: &settings.image_endpoint,
        route: RETEXTURE_ROUTE,
        key,
        clear: RETEXTURE_CLEAR,
    };
    let (glb_url, finished_at) = wait(settings, &api, "retexture", &record.task, out)?;
    let glb_url = glb_url.ok_or_else(|| {
        ArtError::new(format!(
            "Meshy's retexture task {} succeeded with no .glb in its model_urls",
            record.task
        ))
    })?;
    say(out, &format!("downloading the repainted model of {item}"))?;
    let bytes = meshy_api::download_model(&glb_url)?;
    let sha256 = sha256_hex(&bytes);
    if let Some(model) = &record.retextured {
        if model.sha256 != sha256 {
            return Err(ArtError::new(format!(
                "the downloaded repainted model's sha256 is {sha256}, and {} records {}: not \
                 written",
                path.display(),
                model.sha256
            )));
        }
    }
    if let Some(why) = crate::meshy_shape_kept::shape_kept_problem(
        &original,
        &bytes,
        recipe.longest_side_m,
        &format!("retexture task {}'s model", record.task),
    ) {
        return Err(ArtError::new(format!(
            "{why}. Not written or recorded: take generation.retexture out to pay for another \
             paint, or the retexture out of the recipe"
        )));
    }
    write_whole(&retextured, &bytes)?;
    record.finished_at = finished_at.or(record.finished_at);
    record.retextured = Some(OriginalRecord {
        sha256: sha256.clone(),
        bytes: bytes.len() as u64,
    });
    generation.retexture = Some(record);
    recipe.generation = Some(generation);
    save_recipe(path, &recipe)?;
    say(
        out,
        &FileReport {
            path: retextured,
            bytes: bytes.len() as u64,
            sha256,
        }
        .line(),
    )?;
    say(out, &format!("{} (recorded)", path.display()))
}
