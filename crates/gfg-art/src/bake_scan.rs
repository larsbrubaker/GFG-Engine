// Raw third-party downloads a Blender bake reads straight from a machine's archive, never from
// the repository: a game files them there (Megascans from Fab, `ARCHIVE_LICENSE`, filed by the game's own
// commands) and finds each before Blender starts. A bake script
// names each on a comment line `# bake-scan: <sha256> <Fab listing>` (`BAKE_SCAN`), beside its
// `# bake-input:` lines (bake_record.rs): the sha256 is the file's name in the archive, the
// listing where anyone on the team downloads the same one with their own account.
//
// This file reads those lines (`declared_scans`) and says how a found one is named
// (`ArchivedScan`); where the archive is and how a declared scan is looked up and handed to the
// script is the game's, which passes the found scans to the Blender runner's
// environment (`blender::run_script_with`) and to the bake record. The record lists each as
// `archive:<sha256>.<glb|zip>` (`ArchivedScan::shown`) with its sha256 among the inputs, and again
// under `third_party` with `ARCHIVE_LICENSE` and its listing, so the mesh takes Fab's licence
// (bake_record.rs).

use std::path::{Path, PathBuf};

use crate::{ArtError, Result};

/// The comment that declares a raw scan a bake script reads from the archive, followed by its
/// sha256 and its Fab listing.
pub const BAKE_SCAN: &str = "# bake-scan:";

/// The licence of everything the archive holds: Megascans from Fab, under Fab's standard licence.
pub const ARCHIVE_LICENSE: &str = "Fab-Standard";

/// A raw scan a bake script declares: its sha256 and the listing it is downloaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredScan {
    pub sha256: String,
    pub listing: String,
}

/// A declared scan found in the archive, at `path` (`<sha256>.glb` or `<sha256>.zip`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedScan {
    pub sha256: String,
    pub listing: String,
    pub path: PathBuf,
}

impl ArchivedScan {
    /// How a bake record names it: `archive:` and its file name in the archive, the same on
    /// every machine wherever the archive is.
    pub fn shown(&self) -> String {
        let name = self
            .path
            .file_name()
            .map_or_else(|| self.sha256.clone(), |n| n.to_string_lossy().into_owned());
        format!("archive:{name}")
    }
}

pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The scans `script` declares on its `# bake-scan:` lines, in the order written. A line that
/// is not a lowercase sha256 and an `https://` listing, or names a scan twice, is refused.
pub fn declared_scans(script: &Path) -> Result<Vec<DeclaredScan>> {
    let bytes = std::fs::read(script)
        .map_err(|e| ArtError::new(format!("could not read {}: {e}", script.display())))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut found: Vec<DeclaredScan> = Vec::new();
    for line in text.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix(BAKE_SCAN) else {
            continue;
        };
        let words: Vec<&str> = rest.split_whitespace().collect();
        let [sha256, listing] = words.as_slice() else {
            return Err(ArtError::new(format!(
                "{} declares the scan \"{}\": write `{BAKE_SCAN} <sha256> <Fab listing>`, the \
                 raw scan's sha256 (its name in the scan archive) and the https:// listing it \
                 is downloaded from",
                script.display(),
                rest.trim()
            )));
        };
        if !is_sha256(sha256) || !listing.starts_with("https://") {
            return Err(ArtError::new(format!(
                "{} declares the scan \"{sha256} {listing}\": its sha256 is 64 lowercase hex \
                 digits and its listing an https:// address",
                script.display()
            )));
        }
        if found.iter().any(|s| s.sha256 == *sha256) {
            return Err(ArtError::new(format!(
                "{} declares the scan {sha256} twice: name each scan once",
                script.display()
            )));
        }
        found.push(DeclaredScan {
            sha256: (*sha256).to_string(),
            listing: (*listing).to_string(),
        });
    }
    Ok(found)
}
