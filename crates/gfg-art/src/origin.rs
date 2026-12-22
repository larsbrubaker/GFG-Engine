// What the bridge records about a file it made: its sha256 and size (the file reference a
// game's asset entry records) and, for a generated image, the `origin` sidecar
// `<file>.origin.json` written beside it. The sidecar carries the origin fields an asset entry
// will take when the image is imported, plus the file reference, so nothing about where the
// image came from is lost between generation and import. The sidecar is a file format: it
// carries `format` (`SIDECAR_FORMAT`), and `load_sidecar` refuses a number it does not know.
// openai.rs makes the bytes; cli.rs calls `write_generated` to put them on disk. An image a
// person made (painted, or made by hand in an image tool from their own prompt) has a sidecar
// they write themselves, kind `authored` (`AuthoredImageOrigin`); `load_source_sidecar` reads
// either kind, for texture.rs, which takes a source of either.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{ArtError, Result};

/// The licence id of an image the bridge generated: ours, made by a tool at our request. An
/// SPDX-style `LicenseRef-` id, so a licence check can match it like any other id.
pub const GENERATED_LICENSE: &str = "LicenseRef-Ours-Generated";

/// The meshy commands' name as their records' `made_by` begins with it, followed by their step
/// (`gfg-art meshy bake`, `gfg-art meshy check`): a game's check of its records finds by it how a
/// record's `source` is held, so renaming it here renames it there.
pub const MESHY_TOOL: &str = "gfg-art meshy";

/// The `format` of the sidecar this bridge writes and reads.
pub const SIDECAR_FORMAT: u32 = 1;

/// A file's size and hash, as an asset entry's file reference records them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReport {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
}

impl FileReport {
    /// The line the tool prints for a file it wrote.
    pub fn line(&self) -> String {
        format!(
            "{}  {} bytes  sha256 {}",
            self.path.display(),
            self.bytes,
            self.sha256
        )
    }
}

/// The lowercase hex sha256 of `bytes`: the same number Git LFS uses as an object's id.
pub fn sha256_hex(bytes: &[u8]) -> String {
    digest_hex(&Sha256::digest(bytes))
}

/// A digest as lowercase hex, how every sha256 this tool prints or records is written.
pub fn digest_hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads the file at `path` and reports its size and hash.
pub fn report_file(path: &Path) -> Result<FileReport> {
    let bytes = fs::read(path)
        .map_err(|e| ArtError::new(format!("could not read {}: {e}", path.display())))?;
    Ok(FileReport {
        path: path.to_path_buf(),
        bytes: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
    })
}

/// A picture a generated image was drawn from: its path from the root of the checkout, and its
/// sha256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferencePicture {
    pub path: String,
    pub sha256: String,
}

/// The `origin` sidecar of a generated image, in the key order it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedOrigin {
    pub format: u32,
    pub kind: String,
    pub by: String,
    pub prompt: String,
    pub size: String,
    pub quality: String,
    /// `transparent` or `opaque`: what the image's background was asked to be (`auto`, left to
    /// the model).
    pub background: String,
    /// The pictures it was drawn from, in the order the prompt speaks of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<ReferencePicture>,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
}

/// The `origin` sidecar of an image a person made, in the key order it is written: who made it
/// (`by`), how in words (`made_by`), the prompt they wrote when they made it in an image tool,
/// and a note, either left out when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredImageOrigin {
    pub format: u32,
    pub kind: String,
    pub by: String,
    pub made_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
}

/// The origin of a source image, of either kind; written as the sidecar itself, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceOrigin {
    Generated(GeneratedOrigin),
    Authored(AuthoredImageOrigin),
}

impl SourceOrigin {
    /// The sha256 the sidecar records for its image.
    pub fn sha256(&self) -> &str {
        match self {
            SourceOrigin::Generated(origin) => &origin.sha256,
            SourceOrigin::Authored(origin) => &origin.sha256,
        }
    }

    /// The image's licence.
    pub fn license(&self) -> &str {
        match self {
            SourceOrigin::Generated(origin) => &origin.license,
            SourceOrigin::Authored(origin) => &origin.license,
        }
    }
}

/// The sidecar at `path` as JSON, refusing a `format` this bridge does not know.
fn read_sidecar_value(path: &Path) -> Result<serde_json::Value> {
    let text = fs::read_to_string(path)
        .map_err(|e| ArtError::new(format!("could not read {}: {e}", path.display())))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| ArtError::new(format!("{} is not JSON: {e}", path.display())))?;
    match value["format"].as_u64() {
        Some(n) if n == u64::from(SIDECAR_FORMAT) => Ok(value),
        found => Err(ArtError::new(format!(
            "{} has origin sidecar format {}, and this bridge reads format \
             {SIDECAR_FORMAT}: update the tool",
            path.display(),
            found.map_or("(none)".to_string(), |n| n.to_string())
        ))),
    }
}

fn invalid(path: &Path, e: serde_json::Error) -> ArtError {
    ArtError::new(format!(
        "{} is not a valid origin sidecar: {e}",
        path.display()
    ))
}

/// Reads the sidecar of a generated image at `path`, refusing a `format` this bridge does not
/// know.
pub fn load_sidecar(path: &Path) -> Result<GeneratedOrigin> {
    let value = read_sidecar_value(path)?;
    serde_json::from_value(value).map_err(|e| invalid(path, e))
}

/// Reads the sidecar of a source image at `path`, generated or authored as its `kind` says,
/// refusing a `format` this bridge does not know and any other kind.
pub fn load_source_sidecar(path: &Path) -> Result<SourceOrigin> {
    let value = read_sidecar_value(path)?;
    match value["kind"].as_str() {
        Some("generated") => serde_json::from_value(value)
            .map(SourceOrigin::Generated)
            .map_err(|e| invalid(path, e)),
        Some("authored") => serde_json::from_value(value)
            .map(SourceOrigin::Authored)
            .map_err(|e| invalid(path, e)),
        found => Err(ArtError::new(format!(
            "{} has origin kind {}: a source image is `generated` (by a tool at our request) \
             or `authored` (by a person)",
            path.display(),
            found.map_or("(none)".to_string(), |k| format!("`{k}`"))
        ))),
    }
}

/// Where the sidecar of `image` goes: the image's own path with `.origin.json` appended.
pub fn sidecar_path(image: &Path) -> PathBuf {
    let mut name = image.as_os_str().to_os_string();
    name.push(".origin.json");
    PathBuf::from(name)
}

/// What was asked for when an image was generated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance<'a> {
    pub model: &'a str,
    pub prompt: &'a str,
    pub size: &'a str,
    pub quality: &'a str,
    pub transparent: bool,
}

/// Writes a generated image to `out` (making its folder) and its origin sidecar beside it.
/// Returns the image's report; the sidecar's path is [`sidecar_path`].
pub fn write_generated(out: &Path, png: &[u8], asked: &Provenance<'_>) -> Result<FileReport> {
    write_generated_from(out, png, asked, Vec::new())
}

/// As [`write_generated`], for an image drawn from `references`, which its sidecar names.
pub fn write_generated_from(
    out: &Path,
    png: &[u8],
    asked: &Provenance<'_>,
    references: Vec<ReferencePicture>,
) -> Result<FileReport> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)
            .map_err(|e| ArtError::new(format!("could not create {}: {e}", dir.display())))?;
    }
    fs::write(out, png)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", out.display())))?;
    let report = FileReport {
        path: out.to_path_buf(),
        bytes: png.len() as u64,
        sha256: sha256_hex(png),
    };
    let origin = GeneratedOrigin {
        format: SIDECAR_FORMAT,
        kind: "generated".to_string(),
        by: asked.model.to_string(),
        prompt: asked.prompt.to_string(),
        size: asked.size.to_string(),
        quality: asked.quality.to_string(),
        background: if asked.transparent {
            "transparent"
        } else {
            "opaque"
        }
        .to_string(),
        references,
        sha256: report.sha256.clone(),
        bytes: report.bytes,
        license: GENERATED_LICENSE.to_string(),
    };
    let mut text = serde_json::to_string_pretty(&origin)
        .map_err(|e| ArtError::new(format!("could not encode the origin sidecar: {e}")))?;
    text.push('\n');
    let sidecar = sidecar_path(out);
    fs::write(&sidecar, text)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", sidecar.display())))?;
    Ok(report)
}
