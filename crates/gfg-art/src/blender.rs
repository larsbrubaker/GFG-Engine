// Running Blender headless. A bake script (this crate's `blender/` folder, or a game's own under
// its `art/blender/`) runs as `blender --background --factory-startup --python-expr <path> --python
// <script> -- [--out <path>] <extra args>`, the expression putting this crate's `blender/` folder
// (`crate::scripts_dir`) on Python's module path, so a game's script imports the shared helper
// modules (`bake_common` and the rest) from the one copy here; a script puts its own folder ahead
// of it, as each does on its first lines. Two of those modules find the game's checkout from
// their own place (`body_dims.ROOT`, `check_gear.REPO`: two folders up, where they lay before
// they moved here), so for a script that imports either (`bake_record::imported_siblings`) the
// expression imports it first and sets that to the checkout's root (`ROOTED`). That is carried
// until those modules take the root from the runner, at their next rebake.
// the factory startup keeps a developer's own Blender preferences and add-ons out of the bake,
// so it gives the same file on every machine with the same Blender. The script reads its
// arguments after the `--` (Blender ignores them), writes `--out`, and the bridge reports that
// file's bytes and sha256 (origin.rs); the command then records how it was made beside it
// (bake_record.rs). An `--out` already on disk is removed first, so a file
// left by an earlier bake never passes for this one's output. The command gives it a staged
// path (`stage.rs`), so a failed or refused bake leaves the previous good mesh and its record
// exactly as they were. Bakes run only under the Blender
// `major.minor` that `art/bridge.json` pins (`check_version`): another Blender can write other
// bytes. Blender is found from the `BLENDER` variable, else the
// platform's usual install path, else `blender` on PATH. A game may hand a script values in its
// environment (`run_script_with`: such as the paths of the raw scans a script reads), each
// either set or removed, so one the developer's shell happens to hold never reaches a bake.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::origin::{report_file, FileReport};
use crate::{ArtError, Result};

/// The environment variable naming the Blender executable.
pub const BLENDER_VAR: &str = "BLENDER";

/// Where Blender usually is on each platform, tried after `BLENDER`.
fn usual_paths() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(
        "/Applications/Blender.app/Contents/MacOS/Blender",
    )];
    if cfg!(windows) {
        let base = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        let foundation = base.join("Blender Foundation");
        // The newest installed version first: folders are named `Blender 4.2`, `Blender 4.5`...
        let mut found: Vec<PathBuf> = std::fs::read_dir(&foundation)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok().map(|e| e.path().join("blender.exe")))
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        found.reverse();
        paths.extend(found);
    }
    paths
}

/// The Blender to run: `from_env` (the `BLENDER` variable) when set, else the first usual path
/// that exists, else `blender`, left for the system to find on PATH.
pub fn find_blender(from_env: Option<OsString>) -> PathBuf {
    if let Some(path) = from_env.filter(|p| !p.is_empty()) {
        return PathBuf::from(path);
    }
    usual_paths()
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("blender"))
}

fn start_error(blender: &Path, e: std::io::Error) -> ArtError {
    ArtError::new(format!(
        "could not start Blender at {}: {e}. Install Blender, or set {BLENDER_VAR} to its \
         executable",
        blender.display()
    ))
}

/// The last `lines` lines of `text`.
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The first line of `blender --version`: `Blender 4.5.1 LTS`.
pub fn version(blender: &Path) -> Result<String> {
    let output = Command::new(blender)
        .arg("--version")
        .output()
        .map_err(|e| start_error(blender, e))?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        return Err(ArtError::new(format!(
            "{} --version failed ({}): {}",
            blender.display(),
            output.status,
            tail(&String::from_utf8_lossy(&output.stderr), 20)
        )));
    }
    text.lines()
        .map(str::trim)
        .find(|l| l.starts_with("Blender"))
        .map(str::to_string)
        .ok_or_else(|| {
            ArtError::new(format!(
                "{} --version printed no `Blender <version>` line: is it Blender?",
                blender.display()
            ))
        })
}

/// `major.minor` of a `Blender 5.3.0` version line.
pub fn major_minor(version_line: &str) -> Option<String> {
    let number = version_line
        .strip_prefix("Blender")?
        .split_whitespace()
        .next()?;
    let mut parts = number.split('.');
    let major = parts
        .next()
        .filter(|p| p.chars().all(|c| c.is_ascii_digit()))?;
    let minor = parts
        .next()
        .filter(|p| p.chars().all(|c| c.is_ascii_digit()))?;
    (!major.is_empty() && !minor.is_empty()).then(|| format!("{major}.{minor}"))
}

/// Refuses a Blender whose version line is not the pinned `major.minor`.
pub fn check_version(version_line: &str, pinned: &str, blender: &Path) -> Result<()> {
    match major_minor(version_line) {
        Some(found) if found == pinned => Ok(()),
        found => Err(ArtError::new(format!(
            "bakes run under Blender {pinned} (`blender` in art/bridge.json), and {} is {}: \
             install Blender {pinned} and point {BLENDER_VAR} at it, or move the pin (and \
             re-bake what depends on it)",
            blender.display(),
            found.map_or_else(|| format!("`{version_line}`"), |v| format!("Blender {v}"))
        ))),
    }
}

/// Runs `script` in a headless Blender with `out` and `extra` after the `--`, for the checkout at
/// `root`. Returns the report of `out` when one was given, which the script must have written.
pub fn run_script(
    blender: &Path,
    script: &Path,
    root: Option<&Path>,
    out: Option<&Path>,
    extra: &[String],
) -> Result<Option<FileReport>> {
    run_script_with(blender, script, root, out, extra, &[])
}

/// The shared modules that find the game's checkout from their own place, and the name each
/// keeps it under (see the header).
pub const ROOTED: [(&str, &str); 2] = [("body_dims", "ROOT"), ("check_gear", "REPO")];

/// `path` as a Python string literal.
fn quoted(path: &Path) -> Result<String> {
    serde_json::to_string(&path.to_string_lossy())
        .map_err(|e| ArtError::new(format!("could not quote {}: {e}", path.display())))
}

/// The Python expression that puts `folder` first on the module path and, given the checkout's
/// `root`, sets it in each of `ROOTED` that `script` imports (see the header).
pub fn module_path_expr(folder: &Path, script: &Path, root: Option<&Path>) -> Result<String> {
    let mut expr = format!("import sys; sys.path.insert(0, {})", quoted(folder)?);
    let Some(root) = root else {
        return Ok(expr);
    };
    let imported = crate::bake_record::imported_siblings(script)?;
    for (module, name) in ROOTED {
        let shared = folder.join(format!("{module}.py"));
        if imported.contains(&shared) {
            expr.push_str(&format!(
                "; import {module}; {module}.{name} = {}",
                quoted(root)?
            ));
        }
    }
    Ok(expr)
}

/// `run_script`, with `env`'s variables set (`Some`) or removed (`None`) for the script (see the
/// header).
pub fn run_script_with(
    blender: &Path,
    script: &Path,
    root: Option<&Path>,
    out: Option<&Path>,
    extra: &[String],
    env: &[(&str, Option<String>)],
) -> Result<Option<FileReport>> {
    if !script.is_file() {
        return Err(ArtError::new(format!(
            "no Blender script at {}: a game's bake scripts live under its art/blender/, the \
             shared ones in GFG-Engine's crates/gfg-art/blender/",
            script.display()
        )));
    }
    let mut command = Command::new(blender);
    command
        .args(["--background", "--factory-startup", "--python-expr"])
        .arg(module_path_expr(&crate::scripts_dir(), script, root)?)
        .arg("--python")
        .arg(script)
        .arg("--");
    if let Some(out) = out {
        if out.exists() {
            std::fs::remove_file(out).map_err(|e| {
                ArtError::new(format!(
                    "could not remove the old {} before the bake: {e}",
                    out.display()
                ))
            })?;
        }
        if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| ArtError::new(format!("could not create {}: {e}", dir.display())))?;
        }
        command.arg("--out").arg(out);
    }
    command.args(extra);
    for (name, value) in env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let output = command.output().map_err(|e| start_error(blender, e))?;
    // Blender exits 0 when a script raises unless told otherwise, so a Python traceback on
    // stderr counts as a failure too.
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || stderr.contains("Traceback (most recent call last)") {
        return Err(ArtError::new(format!(
            "Blender failed running {} ({}). The end of what it printed:\n{}\n{}",
            script.display(),
            output.status,
            tail(&String::from_utf8_lossy(&output.stdout), 10),
            tail(&stderr, 30)
        )));
    }
    match out {
        Some(out) if !out.is_file() => Err(ArtError::new(format!(
            "Blender ran {} but wrote nothing at {}: the script must write the path it is \
             given after --out",
            script.display(),
            out.display()
        ))),
        Some(out) => report_file(out).map(Some),
        None => Ok(None),
    }
}
