// The origin record of a Blender bake: `<out>.origin.json`, written beside the file a bake
// script made (`blender.rs` runs the script; a bake command calls `write_bake_record`, or
// `bake_record` to build on it as meshy_bake.rs does). It says the file was derived by which tool
// under which Blender, from which script (its path under the repository and its sha256), from
// which helper modules (`inputs`), that the script is our own authored work, and the output's
// sha256 and bytes, so whoever finds a mesh can rebuild it and tell whether it still matches its
// source.
//
// A path is shown relative to the game's repository, `/`-separated; a file in this crate's
// `blender/` folder (`crate::scripts_dir`), which every game's bakes share, is shown as
// `gfg-engine:crates/gfg-art/blender/<name>` (`ENGINE_PREFIX` and its path in GFG-Engine), the same
// on every machine wherever the engine is checked out, and `engine_file` finds it again.
//
// `inputs` are found and declared: every module the script imports by an `import x` or
// `from x import ...` line that is a `x.py` beside the script or, failing that, in this crate's
// `blender/` folder (where the shared helpers are), and in turn the modules those import, each
// once; and every other file the script itself reads (a texture it paints from),
// which it names on a `# bake-input: <repository-relative path>` comment line (`BAKE_INPUT`;
// the bake helpers refuse to read a file the script has not declared). A declared path is plain
// parts under the repository: an absolute path or a `..` is refused. All of them are listed
// once, sorted by their shown path. A rebake is checked against a record by comparing hashes:
// the scripts are deterministic, so the same sources under the same Blender give the same bytes.
// A game may check its committed records against its repository (a `stale` command and its gate
// test): a script, helper or declared file changed after the bake, or a replaced output, leaves
// the record stale until the bake is run again.
// The record is a file format with its own `format` number, the same layout of
// `kind: "derived"` the texture tool's records use (`texture.rs`). Format 2
// (`THIRD_PARTY_RECORD_FORMAT`) is exactly format 1 (`BAKE_RECORD_FORMAT`) with `third_party`
// added: a record with third-party inputs is written as format 2, one without as format 1, byte
// for byte as before, so a format-1 file stays a current output and both load
// (`load_bake_record`, which refuses a `third_party` in a format-1 file and a format-2 file
// without one).
//
// A raw scan the script reads from this machine's scan archive (`# bake-scan:`, bake_scan.rs) is
// listed among the inputs as `archive:<sha256>.<glb|zip>` with its sha256, since it is not in
// the repository; the record is given the scans the bake was handed and refuses a script whose
// declared scans are not those, so it never names a scan the bake did not read or leaves one out.
//
// An input under a licence not ours is listed again under `third_party` with that licence and
// its source, and the mesh takes that licence, since what it was made from binds it; the script
// stays our authored work (`source_origin`). Such an input is a declared file with its own origin
// record whose licence is not one of ours (not `LicenseRef-Ours…`: a Fab surface's
// `Fab-Standard`, its source the listing the record names), or an archived scan (`Fab-Standard`,
// its source its listing), so a raw scan and a texture baked from a scanned set are recorded the
// same way. A declared file whose record gives a licence not ours but no `source` is refused, as
// one naming no licence is: the record would not say where it came from. Two different licences
// not ours in one bake are refused, as no one licence would then say what binds the mesh. A
// record with no such input writes no `third_party`, so records of bakes from our own files read
// as before.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bake_scan::{declared_scans, ArchivedScan, ARCHIVE_LICENSE, BAKE_SCAN};
use crate::origin::{sha256_hex, sidecar_path, FileReport};
use crate::{ArtError, Result};

/// The `format` of a bake record with no input under a licence not ours.
pub const BAKE_RECORD_FORMAT: u32 = 1;

/// The `format` of a bake record with inputs under a licence not ours: format 1 with
/// `third_party`.
pub const THIRD_PARTY_RECORD_FORMAT: u32 = 2;

/// The licence id of what we make ourselves, by hand or by a script we wrote.
pub const AUTHORED_LICENSE: &str = "LicenseRef-Ours";

/// The comment that declares a file a bake script reads besides its Python modules, followed by
/// the file's path relative to the repository's root.
pub const BAKE_INPUT: &str = "# bake-input:";

/// A file a bake read, by its path (repository-relative, `/`-separated) and sha256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BakeInput {
    pub path: String,
    pub sha256: String,
}

/// An input under a licence not ours: its path as `inputs` shows it, that licence and the
/// source its record names (a listing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThirdPartyInput {
    pub path: String,
    pub license: String,
    pub source: String,
}

/// Where the script itself came from: authored by us.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredOrigin {
    pub kind: String,
    pub license: String,
}

/// The bake record, in the key order it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BakeRecord {
    pub format: u32,
    pub kind: String,
    pub made_by: String,
    pub source: String,
    pub source_sha256: String,
    pub inputs: Vec<BakeInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub third_party: Vec<ThirdPartyInput>,
    pub source_origin: AuthoredOrigin,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
}

/// How a record names a file in GFG-Engine: this prefix, then its path in the engine's repository.
pub const ENGINE_PREFIX: &str = "gfg-engine:";

/// This crate's `blender/` folder's path in GFG-Engine's repository.
pub const ENGINE_SCRIPTS: &str = "crates/gfg-art/blender";

fn joined(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// `path` as a record shows it (see the header): under this crate's `blender/` folder as
/// `gfg-engine:crates/gfg-art/blender/...`, else relative to `root` with `/` between parts, else
/// the whole path (a script outside the repository).
pub fn shown(path: &Path, root: Option<&Path>) -> String {
    let scripts = crate::scripts_dir();
    let in_engine = path
        .strip_prefix(&scripts)
        .ok()
        .map(Path::to_path_buf)
        .or_else(|| {
            let real = path.canonicalize().ok()?;
            let scripts = scripts.canonicalize().ok()?;
            real.strip_prefix(scripts).ok().map(Path::to_path_buf)
        });
    if let Some(rest) = in_engine {
        return format!("{ENGINE_PREFIX}{ENGINE_SCRIPTS}/{}", joined(&rest));
    }
    joined(
        root.and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path),
    )
}

/// The file a record's `gfg-engine:` path names in this build's engine checkout, None for a path
/// that is not one or not under this crate's `blender/` folder.
pub fn engine_file(shown: &str) -> Option<PathBuf> {
    let rest = shown
        .strip_prefix(ENGINE_PREFIX)?
        .strip_prefix(ENGINE_SCRIPTS)?
        .strip_prefix('/')?;
    let plain = !rest.is_empty()
        && Path::new(rest)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    plain.then(|| crate::scripts_dir().join(rest))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| ArtError::new(format!("could not read {}: {e}", path.display())))
}

/// The modules a Python source names on its `import x` and `from x import` lines.
fn imported_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines().map(str::trim_start) {
        let rest = if let Some(rest) = line.strip_prefix("import ") {
            rest
        } else if let Some(rest) = line.strip_prefix("from ") {
            rest.split(" import").next().unwrap_or("")
        } else {
            continue;
        };
        for item in rest.split(',') {
            if let Some(name) = item.split_whitespace().next() {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// The module `name` a script in `folder` imports, as Python finds it: `name.py` beside the
/// script, else in this crate's `blender/` folder; None for one it finds elsewhere (Blender's own).
fn module_file(folder: &Path, name: &str) -> Option<PathBuf> {
    [folder.to_path_buf(), crate::scripts_dir()]
        .into_iter()
        .map(|dir| dir.join(format!("{name}.py")))
        .find(|candidate| candidate.is_file())
}

/// Every module `script` imports from beside it or from this crate's `blender/` folder, directly
/// or through another such module, sorted.
pub fn imported_siblings(script: &Path) -> Result<Vec<PathBuf>> {
    let mut found = BTreeSet::new();
    let mut pending = vec![script.to_path_buf()];
    while let Some(file) = pending.pop() {
        // A module imports as Python finds it from the script's folder first (each script puts
        // its own folder first), then from the shared one.
        let folder = script.parent().unwrap_or(Path::new("."));
        let text = String::from_utf8_lossy(&read(&file)?).into_owned();
        for name in imported_names(&text) {
            let Some(candidate) = module_file(folder, &name) else {
                continue;
            };
            if candidate != script && found.insert(candidate.clone()) {
                pending.push(candidate);
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// The files `script` declares on its `# bake-input:` lines, resolved against `root`, the
/// repository, in the order written. A path that is absolute or steps out with `..` is
/// refused, as is a declared file that does not exist, so a record names only files inside the
/// repository that the bake could have read. A declared `art/blender/<name>.py` the repository
/// does not hold that is one of this crate's shared scripts is that script (`moved_script`):
/// scripts written before the shared helpers moved into GFG-Engine name them where they lay.
pub fn declared_inputs(script: &Path, root: Option<&Path>) -> Result<Vec<PathBuf>> {
    let text = String::from_utf8_lossy(&read(script)?).into_owned();
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix(BAKE_INPUT) else {
            continue;
        };
        let relative = rest.trim();
        let plain = !relative.is_empty()
            && Path::new(relative)
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
        if !plain {
            return Err(ArtError::new(format!(
                "{} declares the input \"{relative}\": name it by its path under the repository, \
                 with no leading /, drive or `..`",
                script.display()
            )));
        }
        let Some(root) = root else {
            return Err(ArtError::new(format!(
                "{} declares the input {relative}, which needs the repository's root to find",
                script.display()
            )));
        };
        let path = moved_script(root, relative).unwrap_or_else(|| root.join(relative));
        if !path.is_file() {
            return Err(ArtError::new(format!(
                "{} declares the input {relative}, and {} is not a file",
                script.display(),
                path.display()
            )));
        }
        found.push(path);
    }
    Ok(found)
}

/// This crate's shared script that `relative`, a declared `art/blender/<name>.py` the repository
/// at `root` does not hold, named before the shared scripts moved into GFG-Engine; None for any
/// other path.
pub fn moved_script(root: &Path, relative: &str) -> Option<PathBuf> {
    let name = relative.strip_prefix("art/blender/")?;
    if name.contains('/') || !name.ends_with(".py") || root.join(relative).exists() {
        return None;
    }
    Some(crate::scripts_dir().join(name)).filter(|shared| shared.is_file())
}

/// The declared inputs among `files` whose origin record (`<file>.origin.json`) gives a licence
/// not ours; an origin record that is not JSON or names no licence is refused.
fn third_party_inputs(files: &[PathBuf], root: Option<&Path>) -> Result<Vec<ThirdPartyInput>> {
    let mut found = Vec::new();
    for path in files {
        let sidecar = sidecar_path(path);
        if !sidecar.is_file() {
            continue;
        }
        let text = String::from_utf8_lossy(&read(&sidecar)?).into_owned();
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| ArtError::new(format!("{} is not JSON: {e}", sidecar.display())))?;
        let license = value["license"]
            .as_str()
            .ok_or_else(|| ArtError::new(format!("{} names no license", sidecar.display())))?;
        if license.starts_with(AUTHORED_LICENSE) {
            continue;
        }
        let source = value["source"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                ArtError::new(format!(
                    "{} gives the licence {license} and names no source: say where the file \
                     came from (its listing) before a bake reads it",
                    sidecar.display()
                ))
            })?;
        found.push(ThirdPartyInput {
            path: shown(path, root),
            license: license.to_string(),
            source: source.to_string(),
        });
    }
    Ok(found)
}

/// The licence of a bake that read `third_party`: ours when it read nothing that is not, else
/// the one licence those inputs share; two different ones are refused.
fn bake_license(third_party: &[ThirdPartyInput]) -> Result<String> {
    let mut licenses: Vec<&str> = third_party.iter().map(|i| i.license.as_str()).collect();
    licenses.sort_unstable();
    licenses.dedup();
    match licenses.as_slice() {
        [] => Ok(AUTHORED_LICENSE.to_string()),
        [one] => Ok((*one).to_string()),
        many => Err(ArtError::new(format!(
            "the bake reads files under {}: one mesh can carry only one licence, so bake from \
             files under one of them",
            many.join(" and ")
        ))),
    }
}

/// The files `script` declares on its `# bake-input:` lines whose own origin record gives a
/// licence not ours, sorted by path.
pub fn declared_third_party(script: &Path, root: Option<&Path>) -> Result<Vec<ThirdPartyInput>> {
    let mut found = third_party_inputs(&declared_inputs(script, root)?, root)?;
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Refuses `scans` unless they are the ones `script` declares, in its order.
fn check_scans(script: &Path, scans: &[ArchivedScan]) -> Result<()> {
    let declared: Vec<String> = declared_scans(script)?
        .into_iter()
        .map(|s| s.sha256)
        .collect();
    let given: Vec<String> = scans.iter().map(|s| s.sha256.clone()).collect();
    if declared == given {
        return Ok(());
    }
    Err(ArtError::new(format!(
        "{} declares the scans {declared:?} on its `{BAKE_SCAN}` lines, and the bake was given \
         {given:?}: bake it with the game's bake command, which finds them in the archive",
        script.display()
    )))
}

/// The record of `output`, which `tool` (its `made_by` name) had Blender `version_line` bake
/// from `script` handed `scans` from the archive; paths are shown relative to `root`, the
/// repository.
pub fn bake_record(
    tool: &str,
    script: &Path,
    output: &FileReport,
    version_line: &str,
    root: Option<&Path>,
    scans: &[ArchivedScan],
) -> Result<BakeRecord> {
    check_scans(script, scans)?;
    let mut files = imported_siblings(script)?;
    let declared = declared_inputs(script, root)?;
    let mut third_party = third_party_inputs(&declared, root)?;
    files.extend(declared);
    let mut inputs = files
        .iter()
        .map(|path| {
            Ok(BakeInput {
                path: shown(path, root),
                sha256: sha256_hex(&read(path)?),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    for scan in scans {
        inputs.push(BakeInput {
            path: scan.shown(),
            sha256: scan.sha256.clone(),
        });
        third_party.push(ThirdPartyInput {
            path: scan.shown(),
            license: ARCHIVE_LICENSE.to_string(),
            source: scan.listing.clone(),
        });
    }
    inputs.sort_by(|a, b| a.path.cmp(&b.path));
    inputs.dedup_by(|a, b| a.path == b.path);
    third_party.sort_by(|a, b| a.path.cmp(&b.path));
    third_party.dedup_by(|a, b| a.path == b.path);
    let license = bake_license(&third_party)?;
    Ok(BakeRecord {
        format: if third_party.is_empty() {
            BAKE_RECORD_FORMAT
        } else {
            THIRD_PARTY_RECORD_FORMAT
        },
        kind: "derived".to_string(),
        made_by: format!("{tool}, {version_line}"),
        source: shown(script, root),
        source_sha256: sha256_hex(&read(script)?),
        inputs,
        third_party,
        source_origin: AuthoredOrigin {
            kind: "authored".to_string(),
            license: AUTHORED_LICENSE.to_string(),
        },
        sha256: output.sha256.clone(),
        bytes: output.bytes,
        license,
    })
}

/// Writes `tool`'s record of `output` beside it as `<output>.origin.json`; returns its path.
pub fn write_bake_record(
    tool: &str,
    script: &Path,
    output: &FileReport,
    version_line: &str,
    root: Option<&Path>,
    scans: &[ArchivedScan],
) -> Result<PathBuf> {
    let record = bake_record(tool, script, output, version_line, root, scans)?;
    let mut text = serde_json::to_string_pretty(&record)
        .map_err(|e| ArtError::new(format!("could not write the bake record: {e}")))?;
    text.push('\n');
    let path = sidecar_path(&output.path);
    fs::write(&path, text)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", path.display())))?;
    Ok(path)
}

/// Reads a bake record of format 1 or 2, refusing a `format` this tool does not know and one
/// whose `third_party` is not what its format says (see the header).
pub fn load_bake_record(path: &Path) -> Result<BakeRecord> {
    let text = String::from_utf8_lossy(&read(path)?).into_owned();
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| ArtError::new(format!("{} is not JSON: {e}", path.display())))?;
    let format = value["format"].as_u64();
    let known = [BAKE_RECORD_FORMAT, THIRD_PARTY_RECORD_FORMAT].map(u64::from);
    if !format.is_some_and(|f| known.contains(&f)) {
        return Err(ArtError::new(format!(
            "{} has bake record format {}, and this tool reads formats {BAKE_RECORD_FORMAT} and \
             {THIRD_PARTY_RECORD_FORMAT}: update the tool",
            path.display(),
            value["format"]
        )));
    }
    let record: BakeRecord = serde_json::from_value(value).map_err(|e| {
        ArtError::new(format!(
            "{} is not a valid bake record: {e}",
            path.display()
        ))
    })?;
    let third_party = !record.third_party.is_empty();
    if third_party != (record.format == THIRD_PARTY_RECORD_FORMAT) {
        return Err(ArtError::new(format!(
            "{} is bake record format {}, {}: format {THIRD_PARTY_RECORD_FORMAT} is the one \
             with third_party, format {BAKE_RECORD_FORMAT} the one without",
            path.display(),
            record.format,
            if third_party {
                "and lists third_party inputs"
            } else {
                "and lists no third_party inputs"
            }
        )));
    }
    Ok(record)
}
