// A generated item built from drawn pictures (step 1 of making a generated item): a
// recipe's `concept` names one to four PNGs committed under `art/` (paths from the root of the
// checkout, the front first), and `meshy generate` sends them to Meshy's image-to-3D (one) or
// multi-image-to-3D (several) as one task that builds the mesh and paints it with the recipe's
// texture prompt (meshy_api.rs's `ConceptRequest`). Text-to-3D cannot hold an item to a drawn
// proportion; a concept can, so Meshy is asked not to enhance the pictures unless the recipe says
// `image_enhancement: true`. A character (`meshy_character.rs`) is asked for in an A pose.
//
// The task's route (its `kind`), its id, the sha256 of each picture and of the texture prompt are
// written into the recipe the moment Meshy gives the id, so `--resume` waits on that task and
// asks for no other; the wait and download are meshy.rs's `finish`, as for text. A resume or a
// bake refuses a recipe whose pictures are not the ones the task was asked with
// (`concept_asked_problem`), as a changed prompt is refused. `concept_list_problem` is the shape
// rule the recipe reader holds (meshy_recipe.rs); `concept_files` checks each picture exists and
// is a PNG Meshy takes (`picture_problem`: at most 20 MB, at least 32 pixels a side, read from
// its IHDR) before anything is asked.

use std::io::Write;
use std::path::Path;

use crate::config::MeshySettings;
use crate::meshy::{finish, say, Api, Finish};
use crate::meshy_api::{self, png_data_uri, ConceptRequest};
use crate::meshy_character::POSE_MODE;
use crate::meshy_recipe::{Generation, MeshyRecipe};
use crate::origin::sha256_hex;
use crate::{ArtError, Result};

/// The most pictures a concept may have: Meshy's multi-image-to-3D takes four.
pub const CONCEPT_MAX: usize = 4;

/// The folder every concept picture sits under, from the root of the checkout.
pub const CONCEPT_DIR: &str = "art/";

/// The first bytes of every PNG.
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The fewest pixels a side of a picture Meshy takes.
pub const PICTURE_SIDE_MIN: u32 = 32;

/// The most pixels a picture Meshy takes may hold, width times height.
pub const PICTURE_PIXELS_MAX: u64 = 178_956_970;

/// The most bytes a picture Meshy takes may be: 20 MB.
pub const PICTURE_BYTES_MAX: usize = 20_000_000;

/// Why the PNG `bytes` (named `name`) is not a picture Meshy takes, if it is not: a PNG, at most
/// 20 MB, at least 32 pixels a side and at most 178,956,970 pixels, read from its IHDR, so a
/// picture Meshy would refuse is refused before the task is paid for.
pub fn picture_problem(bytes: &[u8], name: &str) -> Option<String> {
    if !bytes.starts_with(PNG_MAGIC) {
        return Some(format!("the concept picture {name} is not a PNG"));
    }
    if bytes.len() > PICTURE_BYTES_MAX {
        return Some(format!(
            "the concept picture {name} is {} bytes: Meshy takes a picture of at most 20 MB \
             ({PICTURE_BYTES_MAX} bytes)",
            bytes.len()
        ));
    }
    let side = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(b"IHDR"), Some(width), Some(height)) = (bytes.get(12..16), side(16), side(20)) else {
        return Some(format!(
            "the concept picture {name} has no IHDR where a PNG keeps its size"
        ));
    };
    if width < PICTURE_SIDE_MIN || height < PICTURE_SIDE_MIN {
        return Some(format!(
            "the concept picture {name} is {width}x{height}: Meshy takes a picture of at least \
             {PICTURE_SIDE_MIN} pixels a side"
        ));
    }
    (u64::from(width) * u64::from(height) > PICTURE_PIXELS_MAX).then(|| {
        format!(
            "the concept picture {name} is {width}x{height}: Meshy takes a picture of at most \
             {PICTURE_PIXELS_MAX} pixels"
        )
    })
}

/// Why `concept` cannot be a recipe's list of pictures, if it cannot: one to four distinct paths
/// from the root of the checkout, each a `.png` under `art/`, with no `..`.
pub fn concept_list_problem(concept: &[String]) -> Option<String> {
    if concept.is_empty() || concept.len() > CONCEPT_MAX {
        return Some(format!(
            "concept has {} pictures: it names one to {CONCEPT_MAX} (Meshy's image-to-3D takes \
             one, its multi-image-to-3D up to {CONCEPT_MAX}), the front first",
            concept.len()
        ));
    }
    for (i, picture) in concept.iter().enumerate() {
        let plain = picture.starts_with(CONCEPT_DIR)
            && picture.ends_with(".png")
            && !picture.contains('\\')
            && picture
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if !plain {
            return Some(format!(
                "concept picture `{picture}` must be a .png path from the root of the checkout \
                 under {CONCEPT_DIR} (beside the recipe, or elsewhere in art/), with no `..`"
            ));
        }
        if concept[..i].contains(picture) {
            return Some(format!(
                "concept names `{picture}` twice: each picture is another view"
            ));
        }
    }
    None
}

/// Each of the recipe's pictures with its bytes, refusing one that is missing or not a PNG.
pub fn concept_files(root: &Path, recipe: &MeshyRecipe) -> Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    for picture in recipe.concept.iter().flatten() {
        let path = root.join(picture);
        let bytes = std::fs::read(&path).map_err(|e| {
            ArtError::new(format!(
                "could not read the concept picture {}: {e}. A concept names PNGs committed \
                 under art/, from the root of the checkout",
                path.display()
            ))
        })?;
        if let Some(why) = picture_problem(&bytes, &path.display().to_string()) {
            return Err(ArtError::new(why));
        }
        files.push((picture.clone(), bytes));
    }
    Ok(files)
}

/// The sha256 of each of the recipe's pictures, in its order.
pub fn concept_hashes(root: &Path, recipe: &MeshyRecipe) -> Result<Vec<String>> {
    Ok(concept_files(root, recipe)?
        .iter()
        .map(|(_, bytes)| sha256_hex(bytes))
        .collect())
}

/// Why a concept recipe no longer describes the original its generation records, if it does not:
/// its pictures are not the ones the task was asked with (or no longer readable as PNGs).
pub fn concept_asked_problem(root: &Path, recipe: &MeshyRecipe) -> Result<Option<String>> {
    let Some(asked) = recipe
        .generation
        .as_ref()
        .and_then(|g| g.concept_sha256.as_ref())
    else {
        return Ok(None);
    };
    let now = concept_hashes(root, recipe)?;
    if &now == asked {
        return Ok(None);
    }
    let changed: Vec<&str> = recipe
        .concept
        .iter()
        .flatten()
        .enumerate()
        .filter(|(i, _)| asked.get(*i) != now.get(*i))
        .map(|(_, p)| p.as_str())
        .collect();
    Ok(Some(format!(
        "its concept is not the one that made its original ({} differ from \
         generation.concept_sha256): put the pictures back as they were, or take the generation \
         out to pay for a new one",
        if changed.is_empty() {
            "the pictures".to_string()
        } else {
            changed.join(", ")
        }
    )))
}

/// Generates (or with a recorded task, finishes) a concept recipe's original: asks for the one
/// task unless the recipe records it, records it at once, then waits and downloads (`finish`).
/// meshy.rs's `generate` has already refused a recipe whose run would pay twice or whose prompts
/// changed.
pub fn generate(
    root: &Path,
    item: &str,
    path: &Path,
    mut recipe: MeshyRecipe,
    settings: &MeshySettings,
    key: &str,
    out: &mut dyn Write,
) -> Result<()> {
    let files = concept_files(root, &recipe)?;
    if let Some(why) = concept_asked_problem(root, &recipe)? {
        return Err(ArtError::new(format!("{}: {why}", path.display())));
    }
    if recipe.generation.is_none() {
        let ai_model = recipe
            .ai_model
            .clone()
            .unwrap_or_else(|| settings.ai_model.clone());
        let images: Vec<String> = files.iter().map(|(_, b)| png_data_uri(b)).collect();
        let request = ConceptRequest {
            images: &images,
            ai_model: &ai_model,
            texture_prompt: recipe.texture_prompt.as_deref().unwrap_or_default(),
            image_enhancement: recipe.image_enhancement.unwrap_or(false),
            hd_texture: recipe.hd_texture.unwrap_or(false),
            pose_mode: recipe.character.as_ref().map(|_| POSE_MODE),
        };
        let route = request.route();
        let id = meshy_api::create_task(&settings.image_endpoint, route, key, &request.body())?;
        recipe.ai_model = Some(ai_model);
        let (_, texture_prompt_sha256) = recipe.asked_hashes();
        recipe.generation = Some(Generation {
            kind: Some(route.to_string()),
            task: Some(id.clone()),
            preview_task: None,
            prompt_sha256: None,
            concept_sha256: Some(files.iter().map(|(_, b)| sha256_hex(b)).collect()),
            texture_prompt_sha256,
            refine_task: None,
            finished_at: None,
            original: None,
            retexture: None,
        });
        crate::meshy::record_new_task(path, &recipe, route, &id, "generation", &recipe.generation)?;
        say(out, &format!("{route} task {id} asked for (recorded)"))?;
    }
    let generation = recipe
        .generation
        .clone()
        .ok_or_else(|| ArtError::new("the recipe lost its generation"))?;
    let route = generation.kind.clone().unwrap_or_default();
    let task = generation.first_task().to_string();
    let api = Api {
        endpoint: &settings.image_endpoint,
        route: &route,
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
            stage: &route,
            task: &task,
        },
        recipe,
        generation,
        out,
    )
}
