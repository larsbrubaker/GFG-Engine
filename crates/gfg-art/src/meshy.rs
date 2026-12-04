// `gfg-art meshy`: a generated item's original brought onto this machine and recorded in its
// recipe (the recipe is `meshy_recipe.rs`, the API calls
// `meshy_api.rs`). cli.rs parses the command line and calls these.
//
// - `generate` asks Meshy for the item. From a prompt: a preview task (the mesh), then a refine
//   task on it (PBR textures), each waited on until it succeeds, then downloads the refine's
//   `.glb` to `original.glb` beside the recipe. From a concept: one image-to-3D task
//   (meshy_concept.rs asks for it), waited on and downloaded the same way (`finish`). Then, when
//   the recipe asks for one, the retexture (meshy_retexture.rs): one task painting the
//   original again, its model downloaded to `retextured.glb` once its surface is checked to be
//   the original's. Each task id is written into the recipe the moment Meshy
//   gives it, so a run stopped at any point is finished by `--resume`, which asks for no task
//   the recipe already names: it waits on the one it has and carries on. A recipe that already
//   records a generation is refused without `--resume`, so a second run never pays twice by
//   mistake. A resume whose original is already here with the recorded hash does nothing; one
//   whose original is missing downloads it again while Meshy still keeps the task (three days),
//   and refuses one whose hash is not the recorded one; the retexture's model is held the same
//   way, and a recipe whose generation is complete and asks for a retexture with none recorded
//   asks for that one task.
// - `adopt` takes a text generation's original made earlier, outside this tool (a concept recipe
//   is refused, naming `generate --resume`, which finishes a concept task by its recorded id): it copies the `.glb` into place
//   and records its hash and the task ids from the task file that run wrote (`preview`,
//   `refine`, `prompt`, `ai_model`, and the refine task itself under `task`). The task file must
//   name the recipe's prompt, texture prompt and model, so an original is never recorded under a
//   recipe that did not make it, and an original already recorded for those tasks is never
//   replaced by another file.
//
// Both record the sha256 of the prompts (and a concept's pictures) the tasks were asked with; a
// resume refuses a recipe whose prompts or pictures have changed since
// (`MeshyRecipe::asked_problem`, `meshy_concept::concept_asked_problem`), as `meshy bake` does.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::config::MeshySettings;
use crate::meshy_api::{self, PreviewRequest, RefineRequest, TaskState, TEXT_ROUTE};
use crate::meshy_recipe::{
    item_problem, load_recipe, original_path, recipe_path, save_recipe, utc_from_millis,
    write_whole, Generation, MeshyRecipe, OriginalRecord,
};
use crate::origin::{sha256_hex, FileReport};
use crate::{ArtError, Result};

pub(crate) fn say(out: &mut dyn Write, line: &str) -> Result<()> {
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(|e| ArtError::new(format!("could not print: {e}")))
}

/// The recipe of `item` under `root`, with its path, refusing an item id that cannot be one.
fn item_recipe(root: &Path, item: &str) -> Result<(std::path::PathBuf, MeshyRecipe)> {
    if let Some(why) = item_problem(item) {
        return Err(ArtError::new(why));
    }
    let path = recipe_path(root, item);
    let recipe = load_recipe(&path)?;
    Ok((path, recipe))
}

/// Generates `item`'s original as its recipe asks, or with `resume` finishes a generation the
/// recipe records. `key` is the Meshy key; progress lines go to `out`.
pub fn generate(
    root: &Path,
    item: &str,
    settings: &MeshySettings,
    key: &str,
    resume: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let (path, recipe) = item_recipe(root, item)?;
    match (&recipe.generation, resume) {
        (Some(generation), false) => {
            return Err(ArtError::new(format!(
                "{} already records a generation (task {}): run with --resume to finish it \
                 without paying again, or take the generation out of the recipe to pay for a \
                 new one",
                path.display(),
                generation.first_task()
            )))
        }
        (None, true) => {
            return Err(ArtError::new(format!(
                "{} records no generation, so there is nothing to resume: run without --resume",
                path.display()
            )))
        }
        _ => {}
    }
    if let Some(why) = recipe.asked_problem() {
        return Err(ArtError::new(format!("{}: {why}", path.display())));
    }
    if recipe.concept.is_some() {
        crate::meshy_concept::generate(root, item, &path, recipe, settings, key, out)?;
    } else {
        generate_text(root, item, &path, recipe, settings, key, out)?;
    }
    crate::meshy_retexture::generate(root, item, &path, settings, key, out)
}

/// Generates (or with a recorded preview, finishes) a text recipe's original: the preview task
/// unless the recipe records it, then the refine on it unless recorded, each recorded at once,
/// then waits and downloads (`finish`).
fn generate_text(
    root: &Path,
    item: &str,
    path: &Path,
    mut recipe: MeshyRecipe,
    settings: &MeshySettings,
    key: &str,
    out: &mut dyn Write,
) -> Result<()> {
    let prompt = recipe.prompt.clone().unwrap_or_default();
    if recipe.generation.is_none() {
        let ai_model = recipe
            .ai_model
            .clone()
            .unwrap_or_else(|| settings.ai_model.clone());
        let body = PreviewRequest {
            prompt: &prompt,
            ai_model: &ai_model,
        }
        .body();
        let id = meshy_api::create_task(&settings.endpoint, TEXT_ROUTE, key, &body)?;
        recipe.ai_model = Some(ai_model);
        let (prompt_sha256, texture_prompt_sha256) = recipe.asked_hashes();
        recipe.generation = Some(Generation {
            kind: None,
            task: None,
            preview_task: Some(id.clone()),
            prompt_sha256,
            concept_sha256: None,
            texture_prompt_sha256,
            refine_task: None,
            finished_at: None,
            original: None,
            retexture: None,
        });
        record_new_task(
            path,
            &recipe,
            "preview",
            &id,
            "generation",
            &recipe.generation,
        )?;
        say(out, &format!("preview task {id} asked for (recorded)"))?;
    }
    let mut generation = recipe
        .generation
        .clone()
        .ok_or_else(|| ArtError::new("the recipe lost its generation"))?;
    let preview = generation.first_task().to_string();
    let refine = match generation.refine_task.clone() {
        Some(id) => id,
        None => {
            let api = Api {
                endpoint: &settings.endpoint,
                route: TEXT_ROUTE,
                key,
                clear: meshy_api::GENERATION_CLEAR,
            };
            wait(settings, &api, "preview", &preview, out)?;
            let body = RefineRequest {
                preview_task: &preview,
                texture_prompt: recipe.texture_prompt.as_deref(),
            }
            .body();
            let id = meshy_api::create_task(&settings.endpoint, TEXT_ROUTE, key, &body)?;
            generation.refine_task = Some(id.clone());
            recipe.generation = Some(generation.clone());
            record_new_task(path, &recipe, "refine", &id, "generation", &generation)?;
            say(out, &format!("refine task {id} asked for (recorded)"))?;
            id
        }
    };
    let api = Api {
        endpoint: &settings.endpoint,
        route: TEXT_ROUTE,
        key,
        clear: meshy_api::GENERATION_CLEAR,
    };
    finish(
        settings,
        &api,
        Finish {
            root,
            item,
            path,
            stage: "refine",
            task: &refine,
        },
        recipe,
        generation,
        out,
    )
}

/// Where a task's calls go: its base URL, its route and the key, and what a failure of the
/// task tells the developer to clear to pay for its stage again (`meshy_api::GENERATION_CLEAR`
/// for the generation's tasks).
pub(crate) struct Api<'a> {
    pub endpoint: &'a str,
    pub route: &'a str,
    pub key: &'a str,
    pub clear: &'a str,
}

/// Saves `recipe` at `path` just after Meshy made `stage` task `id`, whose record is `record` at
/// `field` of the recipe (`generation`, `generation.retexture`): a failed save prints that whole
/// record as JSON, so the task just paid for can be pasted in by hand.
pub(crate) fn record_new_task<T: serde::Serialize>(
    path: &Path,
    recipe: &MeshyRecipe,
    stage: &str,
    id: &str,
    field: &str,
    record: &T,
) -> Result<()> {
    save_recipe(path, recipe).map_err(|e| {
        let json = serde_json::to_string_pretty(record)
            .unwrap_or_else(|_| format!("{{\"task\": \"{id}\"}}"));
        ArtError::new(format!(
            "Meshy made {stage} task {id}, which is paid for, but it could not be recorded: {e}. \
             Before running again, put this into {} as its `{field}` by hand, so the task is not \
             paid for twice:\n{json}",
            path.display()
        ))
    })
}

/// The item and task a finished generation is downloaded for.
pub(crate) struct Finish<'a> {
    pub root: &'a Path,
    pub item: &'a str,
    pub path: &'a Path,
    /// The task's name in lines (`refine`, `image-to-3d`).
    pub stage: &'a str,
    pub task: &'a str,
}

/// Waits on the generation's last task, downloads the model it made to `original.glb` and records
/// it, or does nothing when the recorded original is already here.
pub(crate) fn finish(
    settings: &MeshySettings,
    api: &Api<'_>,
    at: Finish<'_>,
    mut recipe: MeshyRecipe,
    mut generation: Generation,
    out: &mut dyn Write,
) -> Result<()> {
    let Finish {
        root,
        item,
        path,
        stage,
        task,
    } = at;
    let original = original_path(root, item);
    if let Some(record) = &generation.original {
        if let Ok(bytes) = std::fs::read(&original) {
            if sha256_hex(&bytes) == record.sha256 {
                // A recipe asking for a retexture has a stage after this one, which may pay.
                let next = match recipe.retexture {
                    Some(_) => "",
                    None => ": nothing to do",
                };
                say(
                    out,
                    &format!(
                        "{} is already here with the recorded sha256{next}",
                        original.display()
                    ),
                )?;
                return Ok(());
            }
        }
    }
    let (glb_url, finished_at) = wait(settings, api, stage, task, out)?;
    let glb_url = glb_url.ok_or_else(|| {
        ArtError::new(format!(
            "Meshy's {stage} task {task} succeeded with no .glb in its model_urls"
        ))
    })?;
    say(out, &format!("downloading the original of {item}"))?;
    let bytes = meshy_api::download_model(&glb_url)?;
    let sha256 = sha256_hex(&bytes);
    if let Some(record) = &generation.original {
        if record.sha256 != sha256 {
            return Err(ArtError::new(format!(
                "the downloaded original's sha256 is {sha256}, and {} records {}: not written",
                path.display(),
                record.sha256
            )));
        }
    }
    write_whole(&original, &bytes)?;
    generation.finished_at = finished_at.or(generation.finished_at);
    generation.original = Some(OriginalRecord {
        sha256: sha256.clone(),
        bytes: bytes.len() as u64,
    });
    recipe.generation = Some(generation);
    save_recipe(path, &recipe)?;
    say(
        out,
        &FileReport {
            path: original,
            bytes: bytes.len() as u64,
            sha256,
        }
        .line(),
    )?;
    say(out, &format!("{} (recorded)", path.display()))
}

/// Waits on Meshy task `id` (`stage` names it in lines) until it succeeds, printing its progress
/// as it changes. Gives up after the settings' `wait_seconds`, saying how to resume.
pub(crate) fn wait(
    settings: &MeshySettings,
    api: &Api<'_>,
    stage: &str,
    id: &str,
    out: &mut dyn Write,
) -> Result<(Option<String>, Option<String>)> {
    let started = Instant::now();
    let mut last = None;
    loop {
        match meshy_api::get_task(api.endpoint, api.route, api.key, id, api.clear)? {
            TaskState::Succeeded {
                glb_url,
                finished_at,
            } => {
                say(out, &format!("{stage} task {id}: SUCCEEDED"))?;
                return Ok((glb_url, finished_at));
            }
            TaskState::Running { status, progress } => {
                let now = (status.clone(), progress);
                if last.as_ref() != Some(&now) {
                    say(out, &format!("{stage} task {id}: {status} {progress}%"))?;
                    last = Some(now);
                }
            }
        }
        if started.elapsed().as_secs_f64() >= settings.wait_seconds {
            return Err(ArtError::new(format!(
                "{stage} task {id} is not done after {} seconds (meshy.wait_seconds): run \
                 `gfg-art meshy generate --item <item> --resume` to keep waiting, without \
                 paying again",
                settings.wait_seconds
            )));
        }
        std::thread::sleep(Duration::from_secs_f64(settings.poll_seconds));
    }
}

/// A non-empty string field of the task file.
fn task_field<'a>(tasks: &'a Value, field: &str, file: &Path) -> Result<&'a str> {
    tasks[field]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            ArtError::new(format!(
                "{} has no `{field}`: a task file names its `preview` and `refine` task ids, \
                 its `prompt` and its `ai_model`",
                file.display()
            ))
        })
}

/// Adopts the original at `source`, made by the tasks the file at `tasks_path` names, into
/// `item`'s recipe: copies it into place and records its hash and the tasks.
pub fn adopt(
    root: &Path,
    item: &str,
    source: &Path,
    tasks_path: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    let (path, mut recipe) = item_recipe(root, item)?;
    if recipe.concept.is_some() {
        return Err(ArtError::new(format!(
            "{} is a concept recipe, and adopt takes a text generation's task file (its preview \
             and refine): a concept's one task is finished by `gfg-art meshy generate --item \
             {item} --resume`, which waits on and downloads the task the recipe records",
            path.display()
        )));
    }
    let text = std::fs::read_to_string(tasks_path).map_err(|e| {
        ArtError::new(format!(
            "could not read the task file {}: {e}",
            tasks_path.display()
        ))
    })?;
    let tasks: Value = serde_json::from_str(&text).map_err(|e| {
        ArtError::new(format!(
            "the task file {} is not JSON: {e}",
            tasks_path.display()
        ))
    })?;
    let preview = task_field(&tasks, "preview", tasks_path)?;
    let refine = task_field(&tasks, "refine", tasks_path)?;
    let prompt = task_field(&tasks, "prompt", tasks_path)?;
    let ai_model = task_field(&tasks, "ai_model", tasks_path)?;
    if Some(prompt) != recipe.prompt.as_deref() {
        return Err(ArtError::new(format!(
            "the task file {} was made from another prompt than {}'s: a recipe records the \
             prompt that made its original",
            tasks_path.display(),
            path.display()
        )));
    }
    if recipe.ai_model.as_deref().is_some_and(|m| m != ai_model) {
        return Err(ArtError::new(format!(
            "the task file {} was made by {ai_model}, and {} asks for {}",
            tasks_path.display(),
            path.display(),
            recipe.ai_model.as_deref().unwrap_or("")
        )));
    }
    // A refine with no texture prompt of its own paints from the prompt. A recipe that names one
    // must find it in the task file: one that names none may have been painted without it.
    let painted = tasks["task"]["texture_prompt"]
        .as_str()
        .filter(|t| !t.is_empty());
    let asked_paint = recipe
        .texture_prompt
        .as_deref()
        .or(recipe.prompt.as_deref())
        .unwrap_or_default();
    let differs = match painted {
        Some(painted) => painted != asked_paint,
        None => recipe.texture_prompt.is_some(),
    };
    if differs {
        return Err(ArtError::new(format!(
            "the task file {} was painted from another texture prompt than {}'s (it names {})",
            tasks_path.display(),
            path.display(),
            if painted.is_some() { "another" } else { "none" }
        )));
    }
    if let Some(earlier) = &recipe.generation {
        if earlier.preview_task.as_deref() != Some(preview)
            || earlier.refine_task.as_deref() != Some(refine)
        {
            return Err(ArtError::new(format!(
                "{} already records preview task {}: take its generation out to adopt another",
                path.display(),
                earlier.first_task()
            )));
        }
    }
    let bytes = std::fs::read(source).map_err(|e| {
        ArtError::new(format!(
            "could not read the original {}: {e}",
            source.display()
        ))
    })?;
    if !meshy_api::is_glb(&bytes) {
        return Err(ArtError::new(format!(
            "{} is not a binary glTF (.glb)",
            source.display()
        )));
    }
    let original = original_path(root, item);
    let sha256 = sha256_hex(&bytes);
    // The same tasks made one model: another file under them is not their original.
    if let Some(recorded) = recipe.generation.as_ref().and_then(|g| g.original.as_ref()) {
        if recorded.sha256 != sha256 {
            return Err(ArtError::new(format!(
                "{} already records original {} ({} bytes) for these tasks, and {} is {sha256}: \
                 not adopted. Take the generation out to adopt another",
                path.display(),
                recorded.sha256,
                recorded.bytes,
                source.display()
            )));
        }
    }
    let (prompt_sha256, texture_prompt_sha256) = recipe.asked_hashes();
    recipe.ai_model = Some(ai_model.to_string());
    recipe.generation = Some(Generation {
        kind: None,
        task: None,
        preview_task: Some(preview.to_string()),
        prompt_sha256,
        concept_sha256: None,
        texture_prompt_sha256,
        refine_task: Some(refine.to_string()),
        finished_at: tasks["task"]["finished_at"]
            .as_u64()
            .filter(|ms| *ms > 0)
            .map(utc_from_millis),
        original: Some(OriginalRecord {
            sha256: sha256.clone(),
            bytes: bytes.len() as u64,
        }),
        // The same tasks made the same original, so a retexture of it still stands.
        retexture: recipe.generation.as_ref().and_then(|g| g.retexture.clone()),
    });
    if let Some(why) = recipe.problem() {
        return Err(ArtError::new(format!(
            "{}: not adopted, because {why}",
            tasks_path.display()
        )));
    }
    write_whole(&original, &bytes)?;
    save_recipe(&path, &recipe)?;
    say(
        out,
        &FileReport {
            path: original,
            bytes: bytes.len() as u64,
            sha256,
        }
        .line(),
    )?;
    say(out, &format!("{} (recorded)", path.display()))
}
