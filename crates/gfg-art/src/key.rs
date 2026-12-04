// Finding the checkout's root and an API key: the OpenAI key `OPEN_AI_API_KEY` (`image`,
// `models`) or the Meshy key `MESHY_API_KEY` (`meshy generate`). A key comes from the
// environment when it is set, else from a `.env` file, either one named by `--env-file` or the
// one at the root of the checkout (the workspace's Cargo.toml marks the root; a slot worktree has
// its own root and no `.env`, which is what `--env-file` is for). The `.env` parser takes the
// usual shape: `KEY=value` lines, `#` comment lines, an optional `export `, values in double or
// single quotes, and a ` #` comment after an unquoted value. The key itself never appears in a
// message: errors name the variable and the file only.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{ArtError, Result};

/// The environment variable, and the `.env` name, of the OpenAI key.
pub const KEY_VAR: &str = "OPEN_AI_API_KEY";

/// The environment variable, and the `.env` name, of the Meshy key.
pub const MESHY_KEY_VAR: &str = "MESHY_API_KEY";

/// The root of the checkout holding `start`: the nearest folder at or above it whose Cargo.toml
/// has a `[workspace]` table.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(|dir| {
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).ok()?;
        manifest
            .lines()
            .any(|line| line.trim() == "[workspace]")
            .then(|| dir.to_path_buf())
    })
}

/// The `KEY=value` pairs of a `.env` file's text, later lines winning.
pub fn parse_env_file(text: &str) -> BTreeMap<String, String> {
    let mut pairs = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        pairs.insert(name.to_string(), env_value(value.trim()));
    }
    pairs
}

/// One value: the text inside matching quotes, or an unquoted value up to a ` #` comment.
fn env_value(value: &str) -> String {
    for quote in ['"', '\''] {
        if let Some(rest) = value.strip_prefix(quote) {
            if let Some(end) = rest.find(quote) {
                return rest[..end].to_string();
            }
        }
    }
    match value.find(" #") {
        Some(comment) => value[..comment].trim_end().to_string(),
        None => value.to_string(),
    }
}

/// The OpenAI key: `from_env` (the variable's value, when set and not empty), else the variable
/// in the `.env` at `env_file`. Errors say which variable and file were tried and what to do.
pub fn resolve_key(from_env: Option<String>, env_file: Option<&Path>) -> Result<String> {
    resolve_named_key(KEY_VAR, "OpenAI", from_env, env_file)
}

/// The key of `service` held in the variable `var`: `from_env` (its value, when set and not
/// empty), else `var` in the `.env` at `env_file`. Errors name the variable and the file tried,
/// never a key.
pub fn resolve_named_key(
    var: &str,
    service: &str,
    from_env: Option<String>,
    env_file: Option<&Path>,
) -> Result<String> {
    if let Some(key) = from_env.filter(|k| !k.trim().is_empty()) {
        return Ok(key.trim().to_string());
    }
    let hint = format!(
        "set {var} in the environment, or put `{var}=<key>` in the checkout's .env \
         (or the file given with --env-file <path>)"
    );
    let Some(path) = env_file else {
        return Err(ArtError::new(format!(
            "no {service} key: {var} is not set and no .env was found: {hint}"
        )));
    };
    let text = fs::read_to_string(path).map_err(|e| {
        ArtError::new(format!(
            "no {service} key: {var} is not set and {} could not be read ({e}): {hint}",
            path.display()
        ))
    })?;
    parse_env_file(&text)
        .remove(var)
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| {
            ArtError::new(format!(
                "no {service} key: {var} is not set and {} has no {var} line: {hint}",
                path.display()
            ))
        })
}

/// The `.env` the tool reads: `--env-file` when given, else the root's when it exists.
pub fn env_file_to_read(flag: Option<&Path>, root: Option<&Path>) -> Option<PathBuf> {
    match flag {
        Some(path) => Some(path.to_path_buf()),
        None => root.map(|r| r.join(".env")).filter(|p| p.is_file()),
    }
}
