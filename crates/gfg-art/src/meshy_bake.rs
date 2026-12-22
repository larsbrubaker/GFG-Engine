// `gfg-art meshy bake` and `meshy check`: a generated item's original made into its small game
// mesh, and the picture that shows the two side by side (steps 3 and 4
// of making a generated item). cli.rs parses the command line and calls these.
//
// Both read the item's model (`checked_model`): its original, or, for a recipe that asks for a
// retexture, the repainted model Meshy made of it, `retextured.glb` (meshy_retexture.rs), whose
// surface was checked to be the original's before it was recorded.
//
// `bake` refuses, before anything runs: a recipe that records no original, one whose prompts (or
// concept pictures, or retexture ask) are not the ones that made it, one that asks for a
// retexture not made yet (naming `meshy generate --resume`), a model this machine does not
// have, and one whose sha256 is not the recipe's; with `--body`, a recipe with no fit, a body with no
// script of its own and an output not named `gear_<item>.<body>.glb` (`fit_problem`); and a bake
// script that reads a raw scan or a declared file under a licence not ours (`own_files_only`;
// meshy_cli.rs asks of the script each mode runs before Blender is looked for, and `record`
// again before it writes). It reduces the original in-process with `reduce.rs`'s own function
// (the recipe's triangles, its tolerance or `reduce.tolerance`), writes the reduced mesh into the
// output's staging folder (`stage.rs`), and runs `art/blender/bake_meshy.py` there, or for a
// body that body's own `art/blender/bake_meshy.<body>.py` (`body_script`, which names the body's
// mesh and runs the same bake with the recipe's fit), through the Blender runner (`blender.rs`),
// passing the item's size, its texture side (the recipe's or `meshy.texture_px`), and how far
// the bake's rays reach, from the reduction's measured deviation: the cage is half again that
// distance plus 2 mm, the reach twice the cage, so every texel's ray meets the original however
// the reduced surface strays from it, within what was measured. Blender writes the textures as
// PNG; a recipe with a `character` runs `bake_character.py` instead, which makes a rigged game
// body on the skeleton its recipe names, that body's `.glb` among the record's inputs, at the
// texture side and budget `art/character.json` gives a character (`meshy_character.rs`). Each texture is
// then re-encoded as JPEG with its map's settings, `meshy.textures`
// (`glb_jpeg.rs`). The result is refused when its bytes are over `meshy.budget_bytes`, naming
// each texture's bytes and the mesh's. Its origin
// record (`MeshyBakeRecord`) is the derived record the Blender runner writes (the script, the
// helper modules it imports, each with its sha256), with the recipe and the model read added to
// its inputs (the model is not in git; its hash is the record) and the reduction's numbers, and a
// source origin of kind `generated`: Meshy text-to-3D, the model, both task ids and the prompt,
// or Meshy image-to-3D (or multi-image-to-3D), the model, its one task id and the concept's
// pictures with their sha256 (also among the inputs), with the texture prompt, and for a
// repainted model its retexture task, prompt and model, under `MESHY_LICENSE`. The reduced mesh is removed and only then do the file and its record move
// into place together.
//
// `check` renders `art/blender/check_meshy.py`, the baked mesh beside its original, both turned
// so the front the recipe names faces the camera, into
// `art/generated/checks/meshy_<item>.blender.png` (or `--out`), staged the same way, with the
// baked `.glb` added to the record's inputs by its path in the checkout: a baked file outside the
// checkout is refused (`baked_outside_problem`), since its path would name nothing elsewhere.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bake_record::{bake_record, declared_third_party, BakeInput, BAKE_RECORD_FORMAT};
use crate::bake_scan::{declared_scans, ARCHIVE_LICENSE};
use crate::blender;
use crate::config::{BridgeConfig, MeshySettings};
use crate::glb_jpeg::{reencode_textures, TextureEncoding};
use crate::meshy_character::{character_problem, character_script, script_args, CharacterSettings};
use crate::meshy_recipe::{item_problem, load_recipe, original_path, recipe_path, MeshyRecipe};
use crate::meshy_retexture::retextured_path;
use crate::origin::{sha256_hex, sidecar_path, FileReport, MESHY_TOOL};
use crate::reduce::{reduce_glb, ReduceRequest};
use crate::stage::Stage;
use crate::{ArtError, Result};

/// The licence id of a model Meshy made for us and what is derived from it: Meshy's terms give
/// the output of a paid plan to its maker, with no credit required.
pub const MESHY_LICENSE: &str = "LicenseRef-Ours-Meshy";

/// The bake script's name in this crate's `blender/` folder (`crate::scripts_dir`).
pub const BAKE_SCRIPT: &str = "bake_meshy.py";

/// The check picture's script's name in this crate's `blender/` folder.
pub const CHECK_SCRIPT: &str = "check_meshy.py";

/// The bake script, `BAKE_SCRIPT` in this crate's `blender/` folder.
pub fn bake_script() -> PathBuf {
    crate::scripts_dir().join(BAKE_SCRIPT)
}

/// The check picture's script, `CHECK_SCRIPT` in this crate's `blender/` folder.
pub fn check_script() -> PathBuf {
    crate::scripts_dir().join(CHECK_SCRIPT)
}

/// The script that bakes an item placed on `body`, the game's own (a body is the game's): a few
/// lines naming the body's mesh as its input (so the record shows the piece stale when the body
/// changes) and running `BAKE_SCRIPT`'s bake with the fit, relative to the root of the checkout.
pub fn body_script(body: &str) -> String {
    format!("art/blender/bake_meshy.{body}.py")
}

/// Refuses a bake of `item` onto `body` that cannot be made: a body id that cannot be one, a
/// recipe with no fit, a body with no script of its own, and an output not named for the body
/// (`gear_<item>.<body>.glb`, the name a look names and the bake checks).
pub fn fit_problem(
    root: &Path,
    item: &str,
    recipe: &MeshyRecipe,
    body: &str,
    out: Option<&str>,
) -> Result<()> {
    if let Some(why) = item_problem(body) {
        return Err(ArtError::new(format!("--body: {why}")));
    }
    if recipe.fit.is_none() {
        return Err(ArtError::new(format!(
            "{} has no `fit`: say where {item} sits on a body (meshy_fit.rs: on, and the \
             points of its placement in the item's own frame) before baking it for {body}",
            recipe_path(root, item).display()
        )));
    }
    let script = root.join(body_script(body));
    if !script.is_file() {
        return Err(ArtError::new(format!(
            "no script bakes a generated item for the body {body}: add {}, which names \
             assets/meshes/body_{body}.glb on a `# bake-input:` line and runs bake_meshy's bake",
            body_script(body)
        )));
    }
    let wanted = format!("gear_{item}.{body}.glb");
    let named = out
        .map(|o| {
            Path::new(o)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
        })
        .unwrap_or_default();
    if named.as_deref() != Some(wanted.as_str()) {
        return Err(ArtError::new(format!(
            "--out must name the file {wanted}: a piece fitted to {body} is named for it, as \
             the item's look names it"
        )));
    }
    Ok(())
}

/// Where an item's check picture goes unless `--out` says otherwise.
pub fn check_picture_path(root: &Path, item: &str) -> PathBuf {
    root.join(format!("art/generated/checks/meshy_{item}.blender.png"))
}

/// Who made the original: Meshy, as the recipe records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshyOrigin {
    pub kind: String,
    pub by: String,
    pub ai_model: String,
    /// Text: the preview and refine tasks and the prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refine_task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// A concept: its one task and the pictures it was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept: Option<Vec<ConceptPicture>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_prompt: Option<String>,
    /// Meshy's retexture that painted the model again, when the recipe asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retexture: Option<RetextureOrigin>,
    pub license: String,
}

/// The retexture that painted a model again, as an origin record names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetextureOrigin {
    pub by: String,
    pub task: String,
    pub prompt: String,
    pub ai_model: String,
}

/// One picture of a concept, as an origin record names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConceptPicture {
    pub path: String,
    pub sha256: String,
}

/// How the game mesh was reduced: the triangles asked for and made, the tolerance, and the
/// deviation measured, as percents of the item's size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReduceRecord {
    pub triangles: usize,
    pub tolerance: f64,
    pub deviation: f64,
}

/// The origin record of a baked item or its check picture, in the key order it is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshyBakeRecord {
    pub format: u32,
    pub kind: String,
    pub made_by: String,
    pub source: String,
    pub source_sha256: String,
    pub inputs: Vec<BakeInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduce: Option<ReduceRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_px: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub textures: Option<TextureEncoding>,
    pub source_origin: MeshyOrigin,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
}

/// What a bake or check runs with.
pub struct Run<'a> {
    pub root: &'a Path,
    pub item: &'a str,
    pub config: &'a BridgeConfig,
    pub blender: &'a Path,
    pub version_line: &'a str,
    /// The real body the bake places the item on (`--body`), as its recipe's `fit` says.
    pub body: Option<&'a str>,
}

impl Run<'_> {
    fn settings(&self) -> Result<&MeshySettings> {
        self.config.meshy.as_ref().ok_or_else(|| {
            ArtError::new(
                "the bridge settings have no `meshy` section: add one with its endpoint, \
                 poll_seconds, wait_seconds, ai_model, texture_px, textures and budget_bytes",
            )
        })
    }
}

fn say(out: &mut dyn Write, line: &str) -> Result<()> {
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(|e| ArtError::new(format!("could not print: {e}")))
}

/// `path` as a record shows it (`bake_record::shown`): relative to `root`, `/`-separated.
fn shown(path: &Path, root: &Path) -> String {
    crate::bake_record::shown(path, Some(root))
}

/// The model a bake of `recipe` reads: the repainted model when it asks for a retexture, else
/// the original.
pub fn model_path(root: &Path, item: &str, recipe: &MeshyRecipe) -> PathBuf {
    match recipe.retexture {
        Some(_) => retextured_path(root, item),
        None => original_path(root, item),
    }
}

/// The recipe of `item` and the bytes of the model a bake reads (`model_path`), refusing a recipe
/// that records no original, one that asks for a retexture not made yet, a model this machine
/// does not have, and one whose sha256 is not the recorded one.
pub fn checked_model(root: &Path, item: &str) -> Result<(MeshyRecipe, Vec<u8>)> {
    if let Some(why) = item_problem(item) {
        return Err(ArtError::new(why));
    }
    let recipe_file = recipe_path(root, item);
    let recipe = load_recipe(&recipe_file)?;
    let record = recipe
        .generation
        .as_ref()
        .and_then(|g| g.original.as_ref())
        .ok_or_else(|| {
            ArtError::new(format!(
                "{} records no original: generate it (`gfg-art meshy generate --item {item}`) \
                 or adopt one (`gfg-art meshy adopt`)",
                recipe_file.display()
            ))
        })?;
    if let Some(why) = recipe.asked_problem() {
        return Err(ArtError::new(format!("{}: {why}", recipe_file.display())));
    }
    if let Some(why) = crate::meshy_concept::concept_asked_problem(root, &recipe)? {
        return Err(ArtError::new(format!("{}: {why}", recipe_file.display())));
    }
    let record = match &recipe.retexture {
        None => record,
        Some(_) => recipe
            .generation
            .as_ref()
            .and_then(|g| g.retexture.as_ref())
            .and_then(|r| r.retextured.as_ref())
            .ok_or_else(|| {
                ArtError::new(format!(
                    "{} asks for a retexture that is not made yet: `gfg-art meshy generate \
                     --item {item} --resume` has Meshy paint the original again (one paid task, \
                     or the one the recipe records) and records the repainted model",
                    recipe_file.display()
                ))
            })?,
    };
    let original = model_path(root, item, &recipe);
    let what = match recipe.retexture {
        Some(_) => "repainted model",
        None => "original",
    };
    let bytes = std::fs::read(&original).map_err(|_| {
        ArtError::new(format!(
            "this machine has no {what} at {}; generate or adopt it (`gfg-art meshy generate \
             --item {item} --resume` downloads it again while Meshy keeps the task, three days; \
             else `gfg-art meshy adopt`)",
            original.display()
        ))
    })?;
    let sha256 = sha256_hex(&bytes);
    if sha256 != record.sha256 {
        return Err(ArtError::new(format!(
            "{} has sha256 {sha256} ({} bytes), and {} records {} ({} bytes): it is not the \
             {what} this recipe was made from",
            original.display(),
            bytes.len(),
            recipe_file.display(),
            record.sha256,
            record.bytes
        )));
    }
    Ok((recipe, bytes))
}

/// The bytes of each image in the `.glb` `bytes`, by its name, and the rest of the file's.
pub fn texture_bytes(bytes: &[u8], name: &str) -> Result<(Vec<(String, u64)>, u64)> {
    let gltf = gltf::Gltf::from_slice(bytes)
        .map_err(|e| ArtError::new(format!("{name} is not a glb the game reads: {e}")))?;
    let mut images = Vec::new();
    for image in gltf.images() {
        let label = image
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("image {}", image.index()));
        let size = match image.source() {
            gltf::image::Source::View { view, .. } => view.length() as u64,
            gltf::image::Source::Uri { uri, .. } => {
                return Err(ArtError::new(format!(
                    "{name}'s image {label} is outside the file ({uri}): an item carries its \
                     textures inside it"
                )))
            }
        };
        images.push((label, size));
    }
    let in_images: u64 = images.iter().map(|(_, b)| b).sum();
    Ok((images, (bytes.len() as u64).saturating_sub(in_images)))
}

/// The lines naming each texture's bytes, the rest's and the total.
pub fn budget_lines(images: &[(String, u64)], rest: u64, total: u64) -> Vec<String> {
    let mut lines: Vec<String> = images
        .iter()
        .map(|(label, bytes)| format!("texture {label}: {bytes} bytes"))
        .collect();
    lines.push(format!("mesh and the rest: {rest} bytes"));
    lines.push(format!("total: {total} bytes"));
    lines
}

/// Refuses a `.glb` (`bytes`, named `name`) over `budget` bytes, naming each texture's bytes and
/// the mesh's; returns the lines saying them.
pub fn check_budget(bytes: &[u8], name: &str, budget: u64) -> Result<Vec<String>> {
    let (images, rest) = texture_bytes(bytes, name)?;
    let lines = budget_lines(&images, rest, bytes.len() as u64);
    if bytes.len() as u64 > budget {
        return Err(ArtError::new(format!(
            "{name} is {} bytes, over the budget of {budget} (its budget_bytes in the settings' meshy): {}. Shrink \
             the largest: a texture_px of 512, a lower quality in meshy.textures, or fewer triangles",
            bytes.len(),
            lines.join("; ")
        )));
    }
    Ok(lines)
}

/// Meshy's part in a record: who made the original from what.
fn meshy_origin(recipe: &MeshyRecipe) -> Result<MeshyOrigin> {
    let generation = recipe
        .generation
        .as_ref()
        .ok_or_else(|| ArtError::new("the recipe records no generation"))?;
    let by = match generation.kind.as_deref() {
        None => "Meshy text-to-3D (paid plan)",
        Some(crate::meshy_api::IMAGE_ROUTE) => "Meshy image-to-3D (paid plan)",
        Some(_) => "Meshy multi-image-to-3D (paid plan)",
    };
    let concept = match (&recipe.concept, &generation.concept_sha256) {
        (Some(pictures), Some(hashes)) => Some(
            pictures
                .iter()
                .zip(hashes)
                .map(|(path, sha256)| ConceptPicture {
                    path: path.clone(),
                    sha256: sha256.clone(),
                })
                .collect(),
        ),
        _ => None,
    };
    Ok(MeshyOrigin {
        kind: "generated".to_string(),
        by: by.to_string(),
        ai_model: recipe.ai_model.clone().unwrap_or_default(),
        preview_task: generation.preview_task.clone(),
        refine_task: generation.refine_task.clone(),
        prompt: recipe.prompt.clone(),
        task: generation.task.clone(),
        concept,
        texture_prompt: recipe.texture_prompt.clone(),
        retexture: match (&recipe.retexture, &generation.retexture) {
            (Some(ask), Some(record)) => Some(RetextureOrigin {
                by: "Meshy retexture (paid plan)".to_string(),
                task: record.task.clone(),
                prompt: ask.prompt.clone(),
                ai_model: record.ai_model.clone(),
            }),
            _ => None,
        },
        license: MESHY_LICENSE.to_string(),
    })
}

/// The record of `output`, made by the meshy command's `step` (`bake`, `check`) running `script`
/// from `item`'s recipe and original and the files of `more`.
fn record(
    run: &Run<'_>,
    step: &str,
    script: &Path,
    output: &FileReport,
    recipe: &MeshyRecipe,
    more: &[PathBuf],
) -> Result<MeshyBakeRecord> {
    own_files_only(run.root, script)?;
    let base = bake_record(
        MESHY_TOOL,
        script,
        output,
        run.version_line,
        Some(run.root),
        &[],
    )?;
    let mut inputs = base.inputs;
    let mut extra = vec![
        recipe_path(run.root, run.item),
        model_path(run.root, run.item, recipe),
    ];
    extra.extend(recipe.concept.iter().flatten().map(|p| run.root.join(p)));
    extra.extend(more.iter().cloned());
    for path in extra {
        let bytes = std::fs::read(&path)
            .map_err(|e| ArtError::new(format!("could not read {}: {e}", path.display())))?;
        inputs.push(BakeInput {
            path: shown(&path, run.root),
            sha256: sha256_hex(&bytes),
        });
    }
    inputs.sort_by(|a, b| a.path.cmp(&b.path));
    inputs.dedup_by(|a, b| a.path == b.path);
    Ok(MeshyBakeRecord {
        format: BAKE_RECORD_FORMAT,
        kind: "derived".to_string(),
        made_by: format!("{MESHY_TOOL} {step}, {}", run.version_line),
        source: base.source,
        source_sha256: base.source_sha256,
        inputs,
        reduce: None,
        texture_px: None,
        textures: None,
        source_origin: meshy_origin(recipe)?,
        sha256: output.sha256.clone(),
        bytes: output.bytes,
        license: MESHY_LICENSE.to_string(),
    })
}

/// Refuses a Meshy bake script that reads a raw scan from the archive (`# bake-scan:`) or a
/// declared file under a licence not ours. A Meshy item's licence is Meshy's grant alone: a bake
/// that also read a file not ours would need its licence on the item, which the item's record
/// has no place for, so its record is always format 1. `meshy_cli.rs` asks before Blender is
/// looked for, and `record` again before it writes.
pub fn own_files_only(root: &Path, script: &Path) -> Result<()> {
    // A missing script is the run's to refuse, in its own words (`blender::run_script`).
    if !script.is_file() {
        return Ok(());
    }
    if let Some(scan) = declared_scans(script)?.first() {
        return Err(ArtError::new(format!(
            "{} reads the raw scan {} ({}) under {ARCHIVE_LICENSE}: a Meshy item's bake reads \
             only our own files",
            script.display(),
            scan.sha256,
            scan.listing
        )));
    }
    if let Some(input) = declared_third_party(script, Some(root))?.first() {
        return Err(ArtError::new(format!(
            "{} reads {} under {}: a Meshy item's bake reads only our own files",
            script.display(),
            input.path,
            input.license
        )));
    }
    Ok(())
}

fn write_record(record: &MeshyBakeRecord, output: &Path) -> Result<()> {
    let mut text = serde_json::to_string_pretty(record)
        .map_err(|e| ArtError::new(format!("could not encode the origin record: {e}")))?;
    text.push('\n');
    let path = sidecar_path(output);
    std::fs::write(&path, text)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", path.display())))
}

fn arg(name: &str, value: impl ToString) -> [String; 2] {
    [format!("--{name}"), value.to_string()]
}

/// Bakes `run.item` to `out`, printing what the reduction found, each texture's bytes and the
/// total, and the file and record written.
pub fn bake(run: &Run<'_>, out: &Path, printed: &mut dyn Write) -> Result<()> {
    let settings = run.settings()?;
    let (recipe, original) = checked_model(run.root, run.item)?;
    let tolerance = match recipe.tolerance {
        Some(tolerance) => tolerance,
        None => {
            run.config
                .reduce
                .as_ref()
                .ok_or_else(|| {
                    ArtError::new(
                        "the recipe gives no tolerance and the bridge settings have no `reduce` \
                         section",
                    )
                })?
                .tolerance
        }
    };
    let (default_px, budget) = match &recipe.character {
        None if recipe.stand.is_some() => (
            settings.texture_px,
            settings.prop_budget_bytes.unwrap_or(settings.budget_bytes),
        ),
        None => (settings.texture_px, settings.budget_bytes),
        Some(character) => {
            character_problem(run.root, run.item, character, run.body, Some(out))?;
            let own = CharacterSettings::load(run.root)?;
            (own.texture_px, own.budget_bytes)
        }
    };
    let texture_px = recipe.texture_px.unwrap_or(default_px);
    let original_file = model_path(run.root, run.item, &recipe);
    let (reduced, report) = reduce_glb(
        &original,
        &original_file.display().to_string(),
        ReduceRequest {
            triangles: recipe.triangles,
            tolerance,
        },
    )?;
    for line in report.lines() {
        say(printed, &line)?;
    }
    let deviation_m = report.deviation() / 100.0 * recipe.longest_side_m;
    let cage = deviation_m * 1.5 + 0.002;
    let reach = cage * 2.0;
    let script = match run.body {
        Some(body) => {
            fit_problem(
                run.root,
                run.item,
                &recipe,
                body,
                Some(&out.display().to_string()),
            )?;
            run.root.join(body_script(body))
        }
        None if recipe.character.is_some() => character_script(),
        None => bake_script(),
    };
    let fit = match (run.body, &recipe.fit) {
        (Some(body), Some(fit)) => Some(
            serde_json::to_string(&fit.on_body(body))
                .map_err(|e| ArtError::new(format!("could not encode the fit: {e}")))?,
        ),
        _ => None,
    };
    let skeleton: Vec<PathBuf> = recipe
        .character
        .iter()
        .map(|c| c.body_glb(run.root))
        .collect();
    let (stage, notes) = Stage::begin(out)?;
    for note in notes {
        say(printed, &note)?;
    }
    let staged = stage.path();
    let reduced_file = staged.with_file_name("meshy_reduced_input.glb");
    let baked = (|| {
        std::fs::write(&reduced_file, &reduced).map_err(|e| {
            ArtError::new(format!("could not write {}: {e}", reduced_file.display()))
        })?;
        let mut extra: Vec<String> = Vec::new();
        match &recipe.character {
            Some(character) => {
                extra.extend(script_args(run.root, run.item, &recipe, character)?);
            }
            None => {
                extra.extend(arg("item", run.item));
                extra.extend(arg("longest-side", recipe.longest_side_m));
            }
        }
        for pair in [
            arg("original", original_file.display()),
            arg("reduced", reduced_file.display()),
            arg("texture-px", texture_px),
            arg("cage", format!("{cage:.6}")),
            arg("reach", format!("{reach:.6}")),
        ] {
            extra.extend(pair);
        }
        if let Some(fit) = &fit {
            extra.extend(arg("fit", fit));
        }
        if let Some(stand) = &recipe.stand {
            let stand = serde_json::to_string(stand)
                .map_err(|e| ArtError::new(format!("could not encode the stand: {e}")))?;
            extra.extend(arg("stand", stand));
        }
        let result =
            blender::run_script(run.blender, &script, Some(run.root), Some(&staged), &extra)?
                .ok_or_else(|| ArtError::new("the bake reported no file"))?;
        std::fs::remove_file(&reduced_file).map_err(|e| {
            ArtError::new(format!("could not remove {}: {e}", reduced_file.display()))
        })?;
        let png = std::fs::read(&staged)
            .map_err(|e| ArtError::new(format!("could not read {}: {e}", staged.display())))?;
        let name = out.display().to_string();
        let bytes = reencode_textures(&png, &name, &settings.textures)?;
        std::fs::write(&staged, &bytes)
            .map_err(|e| ArtError::new(format!("could not write {}: {e}", staged.display())))?;
        let result = FileReport {
            bytes: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            ..result
        };
        let lines = check_budget(&bytes, &name, budget)?;
        let mut made = record(run, "bake", &script, &result, &recipe, &skeleton)?;
        made.reduce = Some(ReduceRecord {
            triangles: report.output_triangles,
            tolerance,
            deviation: report.deviation(),
        });
        made.texture_px = Some(texture_px);
        made.textures = Some(settings.textures.clone());
        write_record(&made, &staged)?;
        Ok((result, lines))
    })();
    let (result, lines) = match baked {
        Ok(baked) => baked,
        Err(error) => return Err(stage.discard(error)),
    };
    stage.commit()?;
    for line in lines {
        say(printed, &line)?;
    }
    say(
        printed,
        &FileReport {
            path: out.to_path_buf(),
            ..result
        }
        .line(),
    )?;
    say(printed, &format!("{}", sidecar_path(out).display()))
}

/// The refusal of a check picture whose baked `.glb` is not at `baked`.
pub fn no_baked_item(baked: &Path, item: &str) -> ArtError {
    ArtError::new(format!(
        "no baked item at {}: bake it first (`gfg-art meshy bake --item {item} --out <glb>`)",
        baked.display()
    ))
}

/// Refuses a baked file outside the checkout rooted at `root`: the check picture's record names
/// its inputs by their paths in the checkout, and a scratch file's absolute path names nothing
/// another machine can find.
pub fn baked_outside_problem(root: &Path, baked: &Path, item: &str) -> Result<()> {
    let inside = match (root.canonicalize(), baked.canonicalize()) {
        (Ok(root), Ok(baked)) => baked.starts_with(root),
        _ => false,
    };
    if inside {
        return Ok(());
    }
    Err(ArtError::new(format!(
        "{} is outside the checkout: the check picture's record names the baked file by its path \
         in the checkout, so bake it inside (art/blender/baked/meshy/{item}.glb, which git \
         ignores) and check that",
        baked.display()
    )))
}

/// Renders the check picture of `run.item`'s baked `.glb` at `baked` beside the model it was baked
/// from (its original, or the repainted model) into
/// `out`.
pub fn check(run: &Run<'_>, baked: &Path, out: &Path, printed: &mut dyn Write) -> Result<()> {
    let (recipe, _) = checked_model(run.root, run.item)?;
    if !baked.is_file() {
        return Err(no_baked_item(baked, run.item));
    }
    baked_outside_problem(run.root, baked, run.item)?;
    let script = check_script();
    let (stage, notes) = Stage::begin(out)?;
    for note in notes {
        say(printed, &note)?;
    }
    let staged = stage.path();
    let rendered = (|| {
        let mut extra: Vec<String> = Vec::new();
        for pair in [
            arg(
                "original",
                model_path(run.root, run.item, &recipe).display(),
            ),
            arg("baked", baked.display()),
            arg("longest-side", recipe.longest_side_m),
            arg("front", recipe.front.as_deref().unwrap_or("+y")),
        ] {
            extra.extend(pair);
        }
        let result =
            blender::run_script(run.blender, &script, Some(run.root), Some(&staged), &extra)?
                .ok_or_else(|| ArtError::new("the render reported no file"))?;
        let made = record(
            run,
            "check",
            &script,
            &result,
            &recipe,
            &[baked.to_path_buf()],
        )?;
        write_record(&made, &staged)?;
        Ok(result)
    })();
    let result = match rendered {
        Ok(result) => result,
        Err(error) => return Err(stage.discard(error)),
    };
    stage.commit()?;
    say(
        printed,
        &FileReport {
            path: out.to_path_buf(),
            ..result
        }
        .line(),
    )?;
    say(printed, &format!("{}", sidecar_path(out).display()))
}
