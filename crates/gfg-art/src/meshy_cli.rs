// The flags of the `meshy` commands (`generate`, `adopt`, `bake`, `check`), parsed with cli.rs's
// parser and run by meshy.rs (generate, adopt) and meshy_bake.rs (bake, check). cli.rs holds
// the `--help` text and sends `meshy <sub>` here.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::blender;
use crate::cli::{load_config, required, resolve, say, Common, Context, Parsed};
use crate::key::{env_file_to_read, find_root, resolve_named_key, MESHY_KEY_VAR};
use crate::meshy;
use crate::meshy_bake;
use crate::meshy_character::{character_problem, character_script};
use crate::{ArtError, Result};

/// The root of the checkout the tool runs in, which every item's recipe is under.
fn checkout_root(context: &Context) -> Result<PathBuf> {
    find_root(&context.cwd).ok_or_else(|| {
        ArtError::new(
            "not inside a checkout (no Cargo.toml with [workspace] above the working folder): \
             run the tool in the repository",
        )
    })
}

pub(crate) fn generate(parsed: &mut Parsed, context: &Context, out: &mut dyn Write) -> Result<()> {
    let common = parsed.common();
    let item = required(parsed.take("--item"), "--item <id>", "meshy generate")?;
    let resume = parsed.switch("--resume");
    parsed.finish("meshy generate")?;
    if !parsed.rest.is_empty() {
        return Err(ArtError::new("`meshy generate` takes nothing after `--`"));
    }
    if common.endpoint.is_some() {
        return Err(ArtError::new(
            "`meshy generate` does not take --endpoint: its endpoints are the settings' \
             meshy.endpoint and meshy.image_endpoint (--config <path> for other settings)",
        ));
    }
    let settings = load_config(context, &common)?.meshy.ok_or_else(|| {
        ArtError::new(
            "the bridge settings have no `meshy` section: add one with its endpoint, \
             image_endpoint, poll_seconds, wait_seconds, ai_model, texture_px, textures and budget_bytes",
        )
    })?;
    let root = checkout_root(context)?;
    let env_file = common.env_file.as_ref().map(|p| resolve(context, p));
    let file = env_file_to_read(env_file.as_deref(), Some(&root));
    let key = resolve_named_key(
        MESHY_KEY_VAR,
        "Meshy",
        context.meshy_key_from_env.clone(),
        file.as_deref(),
    )?;
    meshy::generate(&root, &item, &settings, &key, resume, out)
}

pub(crate) fn adopt(parsed: &mut Parsed, context: &Context, out: &mut dyn Write) -> Result<()> {
    let item = required(parsed.take("--item"), "--item <id>", "meshy adopt")?;
    let original = required(
        parsed.take("--original"),
        "--original <model.glb>",
        "meshy adopt",
    )?;
    let tasks = required(parsed.take("--tasks"), "--tasks <task.json>", "meshy adopt")?;
    parsed.finish("meshy adopt")?;
    if !parsed.rest.is_empty() {
        return Err(ArtError::new("`meshy adopt` takes nothing after `--`"));
    }
    let root = checkout_root(context)?;
    meshy::adopt(
        &root,
        &item,
        &resolve(context, Path::new(&original)),
        &resolve(context, Path::new(&tasks)),
        out,
    )
}

pub(crate) fn blender(
    command: &str,
    parsed: &mut Parsed,
    context: &Context,
    out: &mut dyn Write,
) -> Result<()> {
    let common = Common {
        config: parsed.take("--config").map(PathBuf::from),
        ..Common::default()
    };
    let item = required(parsed.take("--item"), "--item <id>", command)?;
    let target = parsed.take("--out");
    let body = if command == "meshy bake" {
        parsed.take("--body")
    } else {
        None
    };
    let baked = if command == "meshy check" {
        Some(required(
            parsed.take("--baked"),
            "--baked <path.glb>",
            command,
        )?)
    } else {
        None
    };
    parsed.finish(command)?;
    if !parsed.rest.is_empty() {
        return Err(ArtError::new(format!(
            "`{command}` takes nothing after `--`"
        )));
    }
    let root = checkout_root(context)?;
    let config = load_config(context, &common)?;
    // The model (the original or its retexture), the fit and the body's script, the script's inputs and the baked file are
    // checked before Blender is looked for, so a machine without them, a recipe that cannot be
    // placed on that body, or a script reading a file not ours, hears so first.
    let (recipe, _) = meshy_bake::checked_model(&root, &item)?;
    if let Some(body) = body.as_ref().filter(|_| recipe.character.is_none()) {
        meshy_bake::fit_problem(&root, &item, &recipe, body, target.as_deref())?;
    }
    if let Some(character) = recipe.character.as_ref().filter(|_| baked.is_none()) {
        let target = target.as_deref().map(Path::new);
        character_problem(&root, &item, character, body.as_deref(), target)?;
    }
    let baked = baked.map(|b| resolve(context, Path::new(&b)));
    if let Some(baked) = baked.as_ref().filter(|b| !b.is_file()) {
        return Err(meshy_bake::no_baked_item(baked, &item));
    }
    if let Some(baked) = &baked {
        meshy_bake::baked_outside_problem(&root, baked, &item)?;
    }
    // The script actually run: the check's, the body's own bake script, or the unplaced bake's.
    let script = match (&baked, &body) {
        (Some(_), _) => meshy_bake::check_script(),
        (None, Some(body)) => root.join(meshy_bake::body_script(body)),
        (None, None) if recipe.character.is_some() => character_script(),
        (None, None) => meshy_bake::bake_script(),
    };
    meshy_bake::own_files_only(&root, &script)?;
    let blender = blender::find_blender(context.blender_from_env.clone());
    let version = blender::version(&blender)?;
    blender::check_version(&version, &config.blender, &blender)?;
    say(out, &format!("{version} at {}", blender.display()))?;
    let run = meshy_bake::Run {
        root: &root,
        item: &item,
        config: &config,
        blender: &blender,
        version_line: &version,
        body: body.as_deref(),
    };
    match baked {
        None => {
            let target = required(target, "--out <path.glb>", command)?;
            meshy_bake::bake(&run, &resolve(context, Path::new(&target)), out)
        }
        Some(baked) => {
            let target = target
                .map(|t| resolve(context, Path::new(&t)))
                .unwrap_or_else(|| meshy_bake::check_picture_path(&root, &item));
            meshy_bake::check(&run, &baked, &target, out)
        }
    }
}
