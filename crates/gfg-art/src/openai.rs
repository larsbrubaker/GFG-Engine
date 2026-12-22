// The OpenAI API calls the bridge makes: `POST {endpoint}/images/generations`, whose reply holds
// the image as base64 (`data[0].b64_json`), `POST {endpoint}/images/edits` in its place when the
// request brings reference pictures (a figure to pose as, a portrait to match), sent as a
// multipart form with the same fields, and `GET {endpoint}/models`, the ids the account
// can use. The endpoint comes from `art/bridge.json` or `--endpoint` (config.rs), so tests run
// against a fake server on 127.0.0.1. An endpoint must be `https://`, or plain `http://` only to
// this machine (127.0.0.1, ::1, localhost), so the key never crosses a network in the clear. The
// key goes only into the `Authorization: Bearer` header; an HTTP failure becomes the status and
// the API's own `error.message`, with any copy of the key in it cut out. origin.rs writes what
// `generate_image` returns. meshy_api.rs reaches Meshy through the same agent, URL joining and
// reply reading.

use std::time::Duration;

use base64::Engine;
use serde_json::{json, Value};

use crate::{ArtError, Result};

/// The largest reply read: a 1536x1024 high-quality PNG in base64 is a few megabytes.
const REPLY_LIMIT_BYTES: u64 = 256 * 1024 * 1024;

/// How long one call may take: a high-quality image can take a few minutes to make.
const CALL_TIMEOUT: Duration = Duration::from_secs(600);

/// The first bytes of every PNG file.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// One image to ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRequest {
    pub model: String,
    pub prompt: String,
    /// `WIDTHxHEIGHT`, or `auto`.
    pub size: String,
    /// `low`, `medium`, `high` or `auto`.
    pub quality: String,
    /// A transparent background (for HUD art and sprites) instead of an opaque one.
    pub transparent: bool,
    /// The PNGs the image is drawn from, in the order the prompt speaks of them; none, it is
    /// drawn from the prompt alone.
    pub references: Vec<Vec<u8>>,
}

/// The most reference pictures one request may bring: the API's limit.
pub const REFERENCES_MAX: usize = 16;

impl ImageRequest {
    /// The multipart form of the edits call, its parts divided by `boundary`: the fields of
    /// `body` as text, then each reference picture.
    pub fn form(&self, boundary: &str) -> Vec<u8> {
        let mut form = Vec::new();
        if let Value::Object(fields) = self.body() {
            for (name, value) in fields {
                let text = value.as_str().map_or(value.to_string(), str::to_string);
                form.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; \
                         name=\"{name}\"\r\n\r\n{text}\r\n"
                    )
                    .as_bytes(),
                );
            }
        }
        for (k, picture) in self.references.iter().enumerate() {
            form.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"image[]\"; \
                     filename=\"reference_{k}.png\"\r\nContent-Type: image/png\r\n\r\n"
                )
                .as_bytes(),
            );
            form.extend_from_slice(picture);
            form.extend_from_slice(b"\r\n");
        }
        form.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        form
    }

    /// The JSON body of the generations call.
    pub fn body(&self) -> Value {
        json!({
            "model": self.model,
            "prompt": self.prompt,
            "n": 1,
            "size": self.size,
            "quality": self.quality,
            "output_format": "png",
            "background": self.background(),
        })
    }

    /// `transparent` or `opaque`: asked for explicitly either way, so the origin sidecar's record
    /// of it is what was requested, never the API's own choice.
    pub fn background(&self) -> &'static str {
        if self.transparent {
            "transparent"
        } else {
            "opaque"
        }
    }
}

/// What replaces the key wherever it shows up in text the bridge would print.
const KEY_REMOVED: &str = "[key removed]";

/// `text` with every copy of `key` cut out.
pub fn redact(text: &str, key: &str) -> String {
    if key.is_empty() {
        text.to_string()
    } else {
        text.replace(key, KEY_REMOVED)
    }
}

/// Whether `endpoint` is plain `http://` to this machine (127.0.0.1, ::1 or localhost), where a
/// test's fake server is.
pub fn is_local(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    ["127.0.0.1", "::1", "localhost"].contains(&host.to_ascii_lowercase().as_str())
}

/// Refuses an endpoint the key must not be sent to in the clear: anything but `https://`, except
/// plain `http://` to this machine (127.0.0.1, ::1 or localhost), where the tests' fake server is.
pub fn check_endpoint(endpoint: &str) -> Result<()> {
    if endpoint.starts_with("https://") {
        return Ok(());
    }
    let refused = || {
        ArtError::new(format!(
            "the endpoint {endpoint} is refused: the key goes only to an https:// endpoint, or \
             to http:// on this machine (127.0.0.1, ::1, localhost). Fix `endpoint` in \
             art/bridge.json or --endpoint"
        ))
    };
    if is_local(endpoint) {
        Ok(())
    } else {
        Err(refused())
    }
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(CALL_TIMEOUT))
        .build()
        .into()
}

/// The URL of `path` under `endpoint`, however its slashes are written.
pub(crate) fn url(endpoint: &str, path: &str) -> String {
    format!("{}/{path}", endpoint.trim_end_matches('/'))
}

/// A reply's status and body, read as text.
pub(crate) fn read_reply(
    what: &str,
    key: &str,
    reply: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, String)> {
    let mut reply = reply.map_err(|e| {
        let message = format!("{what}: the request did not complete: {e}");
        ArtError::new(redact(&message, key))
    })?;
    let status = reply.status().as_u16();
    let text = reply
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT_BYTES)
        .read_to_string()
        .map_err(|e| {
            ArtError::new(redact(
                &format!("{what}: could not read the reply: {e}"),
                key,
            ))
        })?;
    Ok((status, text))
}

/// The error a non-success reply means: its status and the API's `error.message` when it has
/// one, else the start of its body, with any copy of `key` cut out.
pub fn api_error(what: &str, key: &str, status: u16, text: &str) -> ArtError {
    let message = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| text.chars().take(400).collect());
    let hint = match status {
        401 => " (the key was refused: check OPEN_AI_API_KEY)",
        403 => " (the account may need verifying for this model, or lacks access to it)",
        429 => " (rate limit or quota: wait, or check the account's billing)",
        _ => "",
    };
    let message = format!("{what}: the API answered {status}{hint}: {message}");
    ArtError::new(redact(&message, key))
}

/// Asks for one image and returns its PNG bytes.
pub fn generate_image(endpoint: &str, key: &str, request: &ImageRequest) -> Result<Vec<u8>> {
    let what = "image generation";
    check_endpoint(endpoint)?;
    let reply = if request.references.is_empty() {
        agent()
            .post(url(endpoint, "images/generations"))
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", "application/json")
            .send(request.body().to_string())
    } else {
        // The form's own hash divides its parts, so no picture can hold the divider.
        let boundary = crate::origin::sha256_hex(&request.form(""));
        agent()
            .post(url(endpoint, "images/edits"))
            .header("Authorization", format!("Bearer {key}"))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .send(&request.form(&boundary)[..])
    };
    let (status, text) = read_reply(what, key, reply)?;
    if !(200..300).contains(&status) {
        return Err(api_error(what, key, status, &text));
    }
    decode_image_reply(&text)
}

/// The PNG bytes in a generations reply: `data[0].b64_json`, decoded and checked to be a PNG.
pub fn decode_image_reply(text: &str) -> Result<Vec<u8>> {
    let reply: Value = serde_json::from_str(text)
        .map_err(|e| ArtError::new(format!("the image reply is not JSON: {e}")))?;
    let encoded = reply["data"][0]["b64_json"].as_str().ok_or_else(|| {
        ArtError::new("the image reply has no data[0].b64_json: the API's reply shape changed")
    })?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| ArtError::new(format!("the image reply's base64 is not valid: {e}")))?;
    if !png.starts_with(&PNG_SIGNATURE) {
        return Err(ArtError::new(
            "the image reply is not a PNG (the request asks for output_format png)",
        ));
    }
    Ok(png)
}

/// The ids of the models the key can use, sorted.
pub fn list_models(endpoint: &str, key: &str) -> Result<Vec<String>> {
    let what = "listing models";
    check_endpoint(endpoint)?;
    let reply = agent()
        .get(url(endpoint, "models"))
        .header("Authorization", format!("Bearer {key}"))
        .call();
    let (status, text) = read_reply(what, key, reply)?;
    if !(200..300).contains(&status) {
        return Err(api_error(what, key, status, &text));
    }
    let reply: Value = serde_json::from_str(&text)
        .map_err(|e| ArtError::new(format!("{what}: the reply is not JSON: {e}")))?;
    let data = reply["data"]
        .as_array()
        .ok_or_else(|| ArtError::new(format!("{what}: the reply has no `data` array")))?;
    let mut ids: Vec<String> = data
        .iter()
        .filter_map(|m| m["id"].as_str().map(str::to_string))
        .collect();
    ids.sort();
    Ok(ids)
}

/// The model ids that make images: those whose id says `image`.
pub fn image_models(ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| id.contains("image"))
        .cloned()
        .collect()
}
