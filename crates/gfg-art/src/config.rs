// The bridge's settings, `art/bridge.json` at the root of the game's checkout: which image model
// to ask, the API's base URL, the default size and quality of an image, the Blender version
// bakes run under (a bake gives the same bytes only on the same Blender), how far a reduced
// model may stray from its original (`reduce.rs`), and how Meshy's text-to-3D and image-to-3D
// routes are reached (each its own base URL, as Meshy versions them apart), what a recipe leaves
// out defaults to and how a baked item's maps are encoded (`meshy_recipe.rs`, `meshy_api.rs`,
// `glb_jpeg.rs`). They are data so a newer model, another endpoint or a Blender upgrade is a file
// change, and so a test can point the tool at a fake server. key.rs finds the root; cli.rs loads
// this and lets flags override each field.
//
// A game's own art commands may keep their own sections in the same file (a collision or scan
// bake's settings): the game names them to `BridgeConfig::parse_with`, which hands them over
// unread in `game`; any other key the file holds is refused, as a misspelt one would be.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{ArtError, Result};

/// The settings file, relative to the root of the checkout.
pub const CONFIG_PATH: &str = "art/bridge.json";

/// The one `format` of `art/bridge.json` this tool reads.
pub const CONFIG_FORMAT: u32 = 1;

/// `art/bridge.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeConfig {
    pub format: u32,
    /// The image model's id, as `gfg-art models` lists it.
    pub model: String,
    /// The API's base URL, without a trailing slash: `https://api.openai.com/v1`.
    pub endpoint: String,
    /// The default `--size`, `WIDTHxHEIGHT`.
    pub size: String,
    /// The default `--quality`: `low`, `medium`, `high` or `auto`.
    pub quality: String,
    /// The Blender `major.minor` every bake runs under: `5.3`.
    pub blender: String,
    /// How `gfg-art reduce` checks a reduced model; a settings file without it needs
    /// `--tolerance` on every run.
    #[serde(default)]
    pub reduce: Option<ReduceSettings>,
    /// How `gfg-art meshy` reaches Meshy and what a recipe leaves out; a settings file without
    /// it runs no `meshy` command.
    #[serde(default)]
    pub meshy: Option<MeshySettings>,
    /// The sections the game named (`parse_with`), unread, by name.
    #[serde(skip)]
    pub game: serde_json::Map<String, serde_json::Value>,
}

/// How `gfg-art meshy` talks to Meshy's text-to-3D and image-to-3D APIs (`meshy_api.rs`), and the defaults of
/// what an item's recipe leaves out (`meshy_recipe.rs`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshySettings {
    /// The text-to-3D route's base URL, without a trailing slash:
    /// `https://api.meshy.ai/openapi/v2`.
    pub endpoint: String,
    /// The image-to-3D and multi-image-to-3D routes' base URL, without a trailing slash:
    /// `https://api.meshy.ai/openapi/v1`. Meshy versions each route on its own.
    pub image_endpoint: String,
    /// The seconds between two looks at a running task.
    pub poll_seconds: f64,
    /// The seconds a run waits on one task before it stops, saying how to resume.
    pub wait_seconds: f64,
    /// The Meshy model a recipe without `ai_model` asks for.
    pub ai_model: String,
    /// The texture side a recipe without `texture_px` is baked at.
    pub texture_px: u32,
    /// How `meshy bake` encodes each of an item's maps as JPEG (`glb_jpeg.rs`).
    pub textures: crate::glb_jpeg::TextureEncoding,
    /// The most bytes a baked item's `.glb` may be: a bake over it is refused.
    pub budget_bytes: u64,
    /// The same for a prop (a recipe with a `stand`), which stands larger on the screen than what
    /// a hand holds and is one of tens and not of hundreds; absent, `budget_bytes`.
    #[serde(default)]
    pub prop_budget_bytes: Option<u64>,
}

impl MeshySettings {
    /// What makes the settings unusable, if anything.
    pub fn problem(&self) -> Option<String> {
        // Only a test's fake server on this machine may be asked without a pause; Meshy itself
        // is looked at no more than once a second.
        let local = crate::openai::is_local(&self.endpoint)
            && crate::openai::is_local(&self.image_endpoint);
        let floor = if local { 0.0 } else { 1.0 };
        if !(self.poll_seconds >= floor && self.poll_seconds <= 600.0) {
            return Some(format!(
                "meshy.poll_seconds {} must be from {floor} to 600 seconds for {}",
                self.poll_seconds, self.endpoint
            ));
        }
        if !(self.wait_seconds > 0.0 && self.wait_seconds <= 86_400.0) {
            return Some(format!(
                "meshy.wait_seconds {} must be above 0 and at most 86400 seconds (a day)",
                self.wait_seconds
            ));
        }
        if let Some(why) = crate::meshy_recipe::ai_model_problem(&self.ai_model) {
            return Some(format!("meshy.ai_model {why}"));
        }
        if let Some(why) = crate::meshy_recipe::texture_px_problem(self.texture_px) {
            return Some(format!("meshy.texture_px {why}"));
        }
        if let Some(why) = self.textures.problem() {
            return Some(format!("meshy.textures.{why}"));
        }
        if self.prop_budget_bytes == Some(0) {
            return Some("meshy.prop_budget_bytes must be above 0".to_string());
        }
        (self.budget_bytes == 0).then(|| "meshy.budget_bytes must be above 0".to_string())
    }
}

/// How `gfg-art reduce` checks what it made (`reduce.rs`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReduceSettings {
    /// The default `--tolerance`: the farthest the reduced surface may lie from the original's,
    /// either way, as a percent of the original's largest bounding-box side.
    pub tolerance: f64,
}

impl ReduceSettings {
    /// What makes the settings unusable, if anything.
    pub fn problem(&self) -> Option<String> {
        tolerance_problem(self.tolerance).map(|why| format!("reduce.tolerance {why}"))
    }
}

/// Why `percent` cannot be a reduce tolerance, if it cannot: it must be above 0 and at most 100.
pub fn tolerance_problem(percent: f64) -> Option<String> {
    if percent > 0.0 && percent <= 100.0 {
        None
    } else {
        Some(format!(
            "{percent} must be a percent above 0 and at most 100"
        ))
    }
}

impl BridgeConfig {
    /// Parses the text of a settings file holding no game's sections; `path` names it in errors.
    pub fn parse(text: &str, path: &Path) -> Result<BridgeConfig> {
        BridgeConfig::parse_with(text, path, &[])
    }

    /// Parses the text of a settings file whose sections named in `game_sections` are a game's
    /// own, handed over unread in `game`; `path` names it in errors.
    pub fn parse_with(text: &str, path: &Path, game_sections: &[String]) -> Result<BridgeConfig> {
        let invalid =
            |e: serde_json::Error| ArtError::new(format!("{} is not valid: {e}", path.display()));
        let mut value: serde_json::Value = serde_json::from_str(text).map_err(invalid)?;
        let mut game = serde_json::Map::new();
        if let Some(object) = value.as_object_mut() {
            for name in game_sections {
                if let Some(section) = object.remove(name) {
                    game.insert(name.clone(), section);
                }
            }
        }
        let mut config: BridgeConfig = serde_json::from_value(value).map_err(invalid)?;
        config.game = game;
        if config.format != CONFIG_FORMAT {
            return Err(ArtError::new(format!(
                "{} has format {}, and this tool reads format {CONFIG_FORMAT}: update the tool \
                 or the file",
                path.display(),
                config.format
            )));
        }
        if let Some(why) = config.reduce.as_ref().and_then(ReduceSettings::problem) {
            return Err(ArtError::new(format!("{}: {why}", path.display())));
        }
        if let Some(why) = config.meshy.as_ref().and_then(MeshySettings::problem) {
            return Err(ArtError::new(format!("{}: {why}", path.display())));
        }
        Ok(config)
    }

    /// Loads the settings file at `path`, holding no game's sections.
    pub fn load(path: &Path) -> Result<BridgeConfig> {
        BridgeConfig::load_with(path, &[])
    }

    /// Loads the settings file at `path`, with `game_sections` the game's own (`parse_with`).
    pub fn load_with(path: &Path, game_sections: &[String]) -> Result<BridgeConfig> {
        let text = fs::read_to_string(path).map_err(|e| {
            ArtError::new(format!(
                "could not read the bridge settings {}: {e}. Run the tool inside the checkout \
                 (it looks for {CONFIG_PATH} at the root) or pass --config <path>",
                path.display()
            ))
        })?;
        BridgeConfig::parse_with(&text, path, game_sections)
    }
}

/// The settings file of the checkout rooted at `root`.
pub fn default_config_path(root: &Path) -> PathBuf {
    root.join(CONFIG_PATH)
}
