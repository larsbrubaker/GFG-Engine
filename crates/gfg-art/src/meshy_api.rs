// The Meshy calls `gfg-art meshy generate` makes (meshy.rs and meshy_concept.rs drive them).
// Text-to-3D: `POST {endpoint}/text-to-3d` with a preview body (the mesh) or a refine body (PBR
// textures on that mesh). Image-to-3D from a recipe's drawn concept: `POST
// {image_endpoint}/image-to-3d` with one image or `{image_endpoint}/multi-image-to-3d` with two
// to four (the first the front), one task that makes the mesh and paints it, its images sent as
// base64 `data:` URIs so a committed picture needs no hosting. Retexture: `POST
// {image_endpoint}/retexture` with the generation's original as a `data:` URI and the recipe's
// retexture prompt, a task that paints the same mesh again (meshy_retexture.rs drives it). Each reply to a creation is the new
// task's id (`{"result": "<id>"}`); `GET <base>/<route>/<id>` is the task's state, the same shape
// on every route; and the finished task's `model_urls.glb` is downloaded. The bodies and the
// reading of each reply are functions of their own, so a test checks them against canned JSON and
// a fake server on 127.0.0.1 without paying for a task.
//
// The endpoints are `art/bridge.json`'s `meshy.endpoint` and `meshy.image_endpoint` (config.rs),
// held to the rule the OpenAI endpoint is (`openai::check_endpoint`): `https://`, or `http://`
// only to this machine. The key goes only into the `Authorization: Bearer` header of the API
// calls, never to the download (a signed URL that needs none), and any copy of it in an error is
// cut out.

use serde_json::{json, Value};

use crate::meshy_recipe::utc_from_millis;
use crate::openai::{agent, check_endpoint, read_reply, redact, url};
use crate::{ArtError, Result};

/// The largest model downloaded: Meshy's originals run to tens of megabytes.
const MODEL_LIMIT_BYTES: u64 = 512 * 1024 * 1024;

/// The first bytes of every binary glTF file.
const GLB_MAGIC: &[u8; 4] = b"glTF";

/// What a preview asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRequest<'a> {
    pub prompt: &'a str,
    pub ai_model: &'a str,
}

impl PreviewRequest<'_> {
    /// The JSON body of the preview call.
    pub fn body(&self) -> Value {
        json!({
            "mode": "preview",
            "prompt": self.prompt,
            "ai_model": self.ai_model,
            "target_formats": ["glb"],
        })
    }
}

/// What a refine asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefineRequest<'a> {
    pub preview_task: &'a str,
    /// Left out of the body when absent, so Meshy paints from the preview's prompt.
    pub texture_prompt: Option<&'a str>,
}

impl RefineRequest<'_> {
    /// The JSON body of the refine call: PBR maps on, so the model carries colour, normal,
    /// roughness and metal for the bake to read.
    pub fn body(&self) -> Value {
        let mut body = json!({
            "mode": "refine",
            "preview_task_id": self.preview_task,
            "enable_pbr": true,
            "target_formats": ["glb"],
        });
        if let Some(texture) = self.texture_prompt {
            body["texture_prompt"] = json!(texture);
        }
        body
    }
}

/// The text-to-3D route.
pub const TEXT_ROUTE: &str = "text-to-3d";

/// The route of a concept of one image.
pub const IMAGE_ROUTE: &str = "image-to-3d";

/// The route of a concept of two to four images.
pub const MULTI_IMAGE_ROUTE: &str = "multi-image-to-3d";

/// What a concept generation asks for: one task that builds the item from its drawn pictures and
/// paints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConceptRequest<'a> {
    /// Each picture as a `data:image/png;base64,` URI, the front first.
    pub images: &'a [String],
    pub ai_model: &'a str,
    /// What the model is painted as; empty, it is painted from the pictures alone.
    pub texture_prompt: &'a str,
    /// Whether Meshy may redraw the pictures before it builds: off keeps a drawn concept exact.
    pub image_enhancement: bool,
    /// Whether Meshy paints at its highest texture resolution.
    pub hd_texture: bool,
    /// The pose a figure is built in (`a-pose`); an item has none.
    pub pose_mode: Option<&'a str>,
}

impl ConceptRequest<'_> {
    /// The route the request goes to: one picture or several.
    pub fn route(&self) -> &'static str {
        if self.images.len() == 1 {
            IMAGE_ROUTE
        } else {
            MULTI_IMAGE_ROUTE
        }
    }

    /// The JSON body of the call: textured with PBR maps in the same task, so the model carries
    /// colour, normal, roughness and metal for the bake to read, and not remeshed, since the bake
    /// reduces the full original itself.
    pub fn body(&self) -> Value {
        let mut body = json!({
            "ai_model": self.ai_model,
            "should_texture": true,
            "enable_pbr": true,
            "image_enhancement": self.image_enhancement,
            "should_remesh": false,
            "target_formats": ["glb"],
        });
        if !self.texture_prompt.is_empty() {
            body["texture_prompt"] = json!(self.texture_prompt);
        }
        if self.hd_texture {
            body["hd_texture"] = json!(true);
        }
        if let Some(pose) = self.pose_mode {
            body["pose_mode"] = json!(pose);
        }
        match self.images {
            [one] => body["image_url"] = json!(one),
            many => body["image_urls"] = json!(many),
        }
        body
    }
}

/// The route of a retexture of a model already made.
pub const RETEXTURE_ROUTE: &str = "retexture";

/// What a retexture asks for: the model, sent whole as a `data:` URI, painted again from a
/// prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetextureRequest<'a> {
    /// The model as a `data:application/octet-stream;base64,` URI.
    pub model_url: &'a str,
    /// What it is painted as (Meshy's `text_style_prompt`).
    pub prompt: &'a str,
    pub ai_model: &'a str,
}

impl RetextureRequest<'_> {
    /// The JSON body of the call: the model's own UVs kept, since Meshy made them and the
    /// docs advise keeping a Meshy model's, and PBR maps on, so the model carries colour,
    /// normal, roughness and metal for the bake to read.
    pub fn body(&self) -> Value {
        json!({
            "model_url": self.model_url,
            "text_style_prompt": self.prompt,
            "ai_model": self.ai_model,
            "enable_original_uv": true,
            "enable_pbr": true,
            "target_formats": ["glb"],
        })
    }
}

/// `bytes` of a PNG as the `data:` URI Meshy takes in place of an image's address.
pub fn png_data_uri(bytes: &[u8]) -> String {
    use base64::Engine;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Where a task stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskState {
    /// Waiting or running, with Meshy's percent done.
    Running { status: String, progress: u64 },
    /// Done: the model's download URL (absent for a task that made no `.glb`) and when it
    /// finished, UTC.
    Succeeded {
        glb_url: Option<String>,
        finished_at: Option<String>,
    },
}

/// The id in the reply to a task's creation.
pub fn read_created(text: &str) -> Result<String> {
    let reply: Value = serde_json::from_str(text)
        .map_err(|e| ArtError::new(format!("Meshy's reply to a new task is not JSON: {e}")))?;
    reply["result"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            ArtError::new("Meshy's reply to a new task has no `result` id: the API's shape changed")
        })
}

/// What a failed generation task's error tells the developer to do to pay for another.
pub const GENERATION_CLEAR: &str = "clear the recipe's generation to pay for a new one";

/// What a developer may do when a task's creation did not complete: Meshy may have made the task
/// (and charged for it) before the reply was lost.
pub const MAYBE_MADE: &str = "Meshy may have made the task and charged for it before the reply \
     was lost: look in Meshy's task list (its dashboard) before running again, and if the task is \
     there, record it in the recipe by hand so it is not paid for twice";

/// The state in a task's reply; a failed or cancelled task is an error carrying Meshy's
/// `task_error.message` and saying to clear the recipe's generation (`GENERATION_CLEAR`).
pub fn read_task(id: &str, text: &str) -> Result<TaskState> {
    read_task_clearing(id, text, GENERATION_CLEAR)
}

/// `read_task`, a failed or cancelled task's error saying `clear`: what to take out of the
/// recipe to pay for that stage again, so a later stage's failure never sends the developer to
/// pay for the stages before it.
pub fn read_task_clearing(id: &str, text: &str, clear: &str) -> Result<TaskState> {
    let task: Value = serde_json::from_str(text)
        .map_err(|e| ArtError::new(format!("Meshy's reply on task {id} is not JSON: {e}")))?;
    let status = task["status"].as_str().unwrap_or("");
    match status {
        "PENDING" | "IN_PROGRESS" => Ok(TaskState::Running {
            status: status.to_string(),
            progress: task["progress"].as_u64().unwrap_or(0),
        }),
        "SUCCEEDED" => Ok(TaskState::Succeeded {
            glb_url: task["model_urls"]["glb"]
                .as_str()
                .filter(|u| !u.is_empty())
                .map(str::to_string),
            finished_at: task["finished_at"]
                .as_u64()
                .filter(|ms| *ms > 0)
                .map(utc_from_millis),
        }),
        "FAILED" | "CANCELED" => {
            let why = task["task_error"]["message"]
                .as_str()
                .filter(|m| !m.is_empty())
                .unwrap_or("Meshy gave no reason");
            Err(ArtError::new(format!(
                "Meshy task {id} ended {status}: {why}. Nothing more is asked of it; {clear}"
            )))
        }
        other => Err(ArtError::new(format!(
            "Meshy task {id} has status `{other}`, which this tool does not know: the API's \
             shape changed"
        ))),
    }
}

/// The error a non-success reply from Meshy means: its status, what it usually means, and
/// Meshy's own `message`, with any copy of `key` cut out.
pub fn meshy_error(what: &str, key: &str, status: u16, text: &str) -> ArtError {
    let message = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| text.chars().take(400).collect());
    let hint = match status {
        401 => " (the key was refused: check MESHY_API_KEY)",
        402 => " (the account is out of credits)",
        404 => " (no such task: Meshy keeps a task three days)",
        429 => " (rate limit: wait and resume)",
        _ => "",
    };
    ArtError::new(redact(
        &format!("{what}: Meshy answered {status}{hint}: {message}"),
        key,
    ))
}

/// Asks Meshy for a new task on `route` under `endpoint` with `body` and returns its id. A
/// request that did not complete, a reply that could not be read, a server error (5xx: a
/// gateway may time out after Meshy took the task) and a success with no readable id each say
/// Meshy may have made the task (`MAYBE_MADE`): the body can be tens of megabytes, and a reply
/// lost after Meshy took it is a task paid for with no id here.
pub fn create_task(endpoint: &str, route: &str, key: &str, body: &Value) -> Result<String> {
    let what = match body.get("mode") {
        Some(mode) => format!("asking Meshy for a {mode} task"),
        None => format!("asking Meshy for an {route} task"),
    };
    check_endpoint(endpoint)?;
    let reply = agent()
        .post(url(endpoint, route))
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .send(body.to_string());
    let maybe_made = |e: ArtError| ArtError::new(format!("{e}. {MAYBE_MADE}"));
    let (status, text) = read_reply(&what, key, reply).map_err(maybe_made)?;
    if (500..600).contains(&status) {
        return Err(maybe_made(meshy_error(&what, key, status, &text)));
    }
    if !(200..300).contains(&status) {
        return Err(meshy_error(&what, key, status, &text));
    }
    read_created(&text).map_err(maybe_made)
}

/// The state of the task `id` on `route` under `endpoint`; a failed task's error says `clear`
/// (`read_task_clearing`).
pub fn get_task(
    endpoint: &str,
    route: &str,
    key: &str,
    id: &str,
    clear: &str,
) -> Result<TaskState> {
    let what = format!("looking at Meshy task {id}");
    check_endpoint(endpoint)?;
    let reply = agent()
        .get(url(endpoint, &format!("{route}/{id}")))
        .header("Authorization", format!("Bearer {key}"))
        .call();
    let (status, text) = read_reply(&what, key, reply)?;
    if !(200..300).contains(&status) {
        return Err(meshy_error(&what, key, status, &text));
    }
    read_task_clearing(id, &text, clear)
}

/// Downloads the model at `model_url` (no key is sent) and checks it is a binary glTF.
pub fn download_model(model_url: &str) -> Result<Vec<u8>> {
    let what = "downloading the model";
    check_endpoint(model_url).map_err(|_| {
        ArtError::new(format!(
            "{what}: Meshy gave a model URL that is not https:// ({}...)",
            model_url.chars().take(40).collect::<String>()
        ))
    })?;
    let mut reply = agent()
        .get(model_url)
        .call()
        .map_err(|e| ArtError::new(format!("{what}: the request did not complete: {e}")))?;
    let status = reply.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(ArtError::new(format!(
            "{what}: the server answered {status} (Meshy's links last three days: run \
             `meshy generate --resume` for a fresh one)"
        )));
    }
    let bytes = reply
        .body_mut()
        .with_config()
        .limit(MODEL_LIMIT_BYTES)
        .read_to_vec()
        .map_err(|e| ArtError::new(format!("{what}: could not read it: {e}")))?;
    if !bytes.starts_with(GLB_MAGIC) {
        return Err(ArtError::new(format!(
            "{what}: the file is not a binary glTF (.glb)"
        )));
    }
    Ok(bytes)
}

/// Whether `bytes` start as a binary glTF does.
pub fn is_glb(bytes: &[u8]) -> bool {
    bytes.starts_with(GLB_MAGIC)
}
