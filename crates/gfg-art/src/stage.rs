// Staging a bake, so a failed, refused or killed one never leaves a mesh and its record out of
// step. A bake (`meshy bake` and `meshy check`, meshy_bake.rs, or a game's own bake command) runs a
// bake script into `.<file name>.baking/<file name>`
// beside its `--out`: beside it so the finished file moves into place by a rename on the same
// disk, under the output's own name because a bake may name what it makes after it. The record
// is written there too, and only once every check has passed does `Stage::commit` move the pair
// in.
//
// What the stage holds to:
// - One bake of an output at a time. `Stage::begin` holds an operating-system lock on
//   `.<file name>.baking.lock` beside the output (`File::try_lock`: flock on Unix, LockFileEx
//   on Windows) for the stage's whole life; the kernel frees it however the tool ends, a kill
//   included, so there is nothing to clear afterwards, and the file itself stays (git ignores
//   it). A stage that ends releases the lock itself (`BakeLock`) rather than leave it to the
//   file's closing: a process another thread is starting holds a copy of every open descriptor
//   between its fork and its exec, and an flock lasts until its last copy closes, so a lock
//   left to the close would still read as held for that moment. A second bake of the same
//   output is refused while the first runs. Where the lock is
//   weaker: some network filesystems (older NFS without a lock daemon, some SMB shares) grant
//   it locally without telling other machines, so two machines baking one output on a share are
//   not kept apart. Where the filesystem has no locks at all (`try_lock` reports Unsupported,
//   or `ENOLCK`, as Linux does on NFS without a lock daemon), the bake goes ahead unguarded and
//   says so: the guard only keeps two bakes of one output
//   apart, everything below still never loses the last good pair, and refusing would leave a
//   whole volume unbakeable.
// - The disk is described only after looking at it. The output and its record are hashed when
//   the bake begins and again whenever something is reported, so a script that wrote outside
//   its staging path (a fixed path, say) is named, file by file, and an undo that went wrong is
//   reported by what each path holds, never by what was meant to happen.
// - The commit is all or nothing as far as renames allow: the staging folder must hold exactly
//   the output and its record (anything else is refused, named, save what the operating system
//   writes beside them, `is_system_file`), both are flushed to the disk,
//   the old pair moves aside into the staging folder's `previous/` and the new pair in, and on a
//   failure every move made is undone. If the undo goes wrong, the staging folder is kept.
// - A commit killed half-way is recovered by the next bake of the output: `begin` finds the
//   staging folder's `previous/` and, unless the output and its record are a finished pair (the
//   record's sha256 is the output's), puts the earlier pair back and says so; it never throws a
//   `previous/` away while it holds the last good pair.

use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use crate::origin::{sha256_hex, sidecar_path};
use crate::{ArtError, Result};

/// Whether `name` is a file the operating system writes beside a user's own (macOS's
/// `.DS_Store` and `._<name>` on non-Apple disks, Windows' `Thumbs.db` and `desktop.ini`), never
/// a file a bake made.
pub fn is_system_file(name: &str) -> bool {
    name.starts_with("._")
        || name == ".DS_Store"
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

/// The folder a bake of `out` is staged in: `.<file name>.baking` beside it.
pub fn staging_dir(out: &Path) -> PathBuf {
    out.with_file_name(format!(".{}.baking", file_name(out)))
}

/// The file whose lock a bake of `out` holds: `.<file name>.baking.lock` beside it.
pub fn lock_path(out: &Path) -> PathBuf {
    out.with_file_name(format!(".{}.baking.lock", file_name(out)))
}

fn file_name(out: &Path) -> String {
    out.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn record_name(out: &Path) -> String {
    format!("{}.origin.json", file_name(out))
}

fn io_error(what: &str, path: &Path, e: io::Error) -> ArtError {
    ArtError::new(format!("could not {what} {}: {e}", path.display()))
}

/// What is at a path, as far as the stage cares: nothing, a file with these bytes' hash, or
/// something that is not a readable file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Absent,
    File(String),
    Other,
}

fn look(path: &Path) -> Seen {
    match fs::read(path) {
        Ok(bytes) => Seen::File(sha256_hex(&bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && fs::symlink_metadata(path).is_err() => {
            Seen::Absent
        }
        Err(_) => Seen::Other,
    }
}

/// Whether the mesh at `out` and the record beside it are a finished pair: the record says the
/// mesh's sha256, and the mesh has it.
fn finished_pair(out: &Path) -> bool {
    let Seen::File(hash) = look(out) else {
        return false;
    };
    let Ok(text) = fs::read_to_string(sidecar_path(out)) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|record| record["sha256"].as_str().map(|s| s == hash))
        .unwrap_or(false)
}

/// Whether `e` says the filesystem keeps no locks: Unsupported, or `ENOLCK` ("no locks
/// available"), which Linux gives on NFS mounted without a lock daemon and which has no
/// `ErrorKind` of its own. No crate this tool depends on gives the number, so it is written
/// here for the platforms whose headers say it: Linux and Android on x86, ARM, RISC-V,
/// PowerPC, s390x and LoongArch (37), MIPS (46) and SPARC (79); macOS, iOS and the BSDs (77).
/// Anywhere else the error is not recognised and the bake is refused with it, the safe side.
fn no_locks(e: &io::Error) -> bool {
    let linux = cfg!(any(target_os = "linux", target_os = "android"));
    let enolck = if linux && cfg!(any(target_arch = "mips", target_arch = "mips64")) {
        Some(46)
    } else if linux && cfg!(any(target_arch = "sparc", target_arch = "sparc64")) {
        Some(79)
    } else if linux
        && cfg!(any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "arm",
            target_arch = "aarch64",
            target_arch = "riscv32",
            target_arch = "riscv64",
            target_arch = "powerpc",
            target_arch = "powerpc64",
            target_arch = "s390x",
            target_arch = "loongarch64"
        ))
    {
        Some(37)
    } else if cfg!(any(
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    )) {
        Some(77)
    } else {
        None
    };
    e.kind() == io::ErrorKind::Unsupported || (enolck.is_some() && e.raw_os_error() == enolck)
}

/// The lock a bake holds: the open, locked file, released when the stage ends. The release is
/// explicit because closing the file is not enough while a copy of its descriptor lives on in
/// a process being started (between its fork and its exec): unlocking frees the lock for every
/// copy at once.
#[derive(Debug)]
struct BakeLock(File);

impl Drop for BakeLock {
    fn drop(&mut self) {
        // A failed unlock has nowhere to be reported from a drop, and loses nothing: the lock
        // is freed all the same once the last copy of the descriptor closes, this one now.
        let _ = self.0.unlock();
    }
}

/// Takes the lock for a bake of `out`: the open, locked file, or None (with the line saying
/// so) where the filesystem has no locks.
fn take_lock(out: &Path) -> Result<(Option<BakeLock>, Option<String>)> {
    let path = lock_path(out);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| io_error("open the lock", &path, e))?;
    match file.try_lock() {
        Ok(()) => Ok((Some(BakeLock(file)), None)),
        Err(TryLockError::WouldBlock) => Err(ArtError::new(format!(
            "another bake of {} is running (it holds {}): wait for it to finish",
            out.display(),
            path.display()
        ))),
        Err(TryLockError::Error(e)) if no_locks(&e) => Ok((
            None,
            Some(format!(
                "the filesystem of {} has no file locks, so this bake is not kept apart from \
                 another of the same output",
                out.display()
            )),
        )),
        Err(TryLockError::Error(e)) => Err(io_error("lock", &path, e)),
    }
}

/// A bake of one output in progress: its lock held, its staging folder made, and what the
/// output and its record held when it began.
#[derive(Debug)]
pub struct Stage {
    out: PathBuf,
    dir: PathBuf,
    mesh_before: Seen,
    record_before: Seen,
    /// Held for the stage's life and released when it ends; the kernel frees it too when the
    /// tool dies.
    _lock: Option<BakeLock>,
}

impl Stage {
    /// Begins a bake of `out`: takes its lock, recovers the earlier pair from a commit that was
    /// stopped half-way, clears what else a dead bake left, makes a fresh staging folder and
    /// notes what is on disk. Returns the stage and the lines saying what it did besides.
    pub fn begin(out: &Path) -> Result<(Stage, Vec<String>)> {
        if out.file_name().is_none() {
            return Err(ArtError::new(format!(
                "--out {} names no file",
                out.display()
            )));
        }
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| io_error("create", parent, e))?;
        }
        let (lock, note) = take_lock(out)?;
        let mut notes: Vec<String> = note.into_iter().collect();
        let dir = staging_dir(out);
        if fs::symlink_metadata(&dir).is_ok() {
            notes.extend(recover(out, &dir)?);
            fs::remove_dir_all(&dir)
                .map_err(|e| io_error("clear the old staging folder", &dir, e))?;
        }
        fs::create_dir_all(&dir).map_err(|e| io_error("create", &dir, e))?;
        Ok((
            Stage {
                out: out.to_path_buf(),
                dir,
                mesh_before: look(out),
                record_before: look(&sidecar_path(out)),
                _lock: lock,
            },
            notes,
        ))
    }

    /// The path the bake writes: in the staging folder, under the output's own name.
    pub fn path(&self) -> PathBuf {
        self.dir.join(file_name(&self.out))
    }

    /// The files the bake changed outside its staging folder: the output or its record when
    /// either differs from what it held when the bake began.
    fn written_outside(&self) -> Vec<PathBuf> {
        let record = sidecar_path(&self.out);
        let mut changed = Vec::new();
        if look(&self.out) != self.mesh_before {
            changed.push(self.out.clone());
        }
        if look(&record) != self.record_before {
            changed.push(record);
        }
        changed
    }

    /// What is on disk now, as looked at: the pair as it was, nothing, or which file a script
    /// changed outside its staging path.
    fn left(&self) -> String {
        let changed = self.written_outside();
        if !changed.is_empty() {
            let names: Vec<String> = changed.iter().map(|p| p.display().to_string()).collect();
            return format!(
                "the script wrote outside its staging path: {} changed during the bake, so {} \
                 and its record may no longer match (a bake script writes only the path given \
                 after --out)",
                names.join(" and "),
                self.out.display()
            );
        }
        match (&self.mesh_before, &self.record_before) {
            (Seen::Absent, Seen::Absent) => {
                format!("nothing is written at {} (checked)", self.out.display())
            }
            (_, Seen::Absent) => format!(
                "{} is left as it was (checked: its bytes are unchanged)",
                self.out.display()
            ),
            _ => format!(
                "{} and its record are left as they were (checked: their bytes are unchanged)",
                self.out.display()
            ),
        }
    }

    /// Ends a failed bake: throws its staging folder away, frees the lock, and returns `error`
    /// with what is on disk, as looked at.
    pub fn discard(self, error: ArtError) -> ArtError {
        let mut text = format!("{error}\n{}", self.left());
        if fs::symlink_metadata(&self.dir).is_ok() {
            if let Err(e) = fs::remove_dir_all(&self.dir) {
                text.push_str(&format!(
                    "\nthe staging folder {} could not be removed: {e}",
                    self.dir.display()
                ));
            }
        }
        ArtError::new(text)
    }

    /// Moves the bake into place (`commit_with` by the system's rename).
    pub fn commit(self) -> Result<()> {
        self.commit_with(&mut |from, to| fs::rename(from, to))
    }

    /// Moves the staged output and its record into place by `rename`, all or nothing: the
    /// staging folder must hold exactly the two, flushed to the disk, the output and record must
    /// be as they were when the bake began, the old pair moves aside and the new pair in, and on
    /// any failure every move made is undone. Every error says what is on disk, as looked at.
    pub fn commit_with(self, rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>) -> Result<()> {
        if let Err(error) = self.check_staged() {
            return Err(self.discard(error));
        }
        let aside = self.dir.join("previous");
        if let Err(e) = fs::create_dir(&aside) {
            return Err(self.discard(io_error("create", &aside, e)));
        }
        let record = sidecar_path(&self.out);
        let staged_record = self.dir.join(record_name(&self.out));
        let new_mesh = look(&self.path());
        let new_record = look(&staged_record);
        let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
        if self.mesh_before != Seen::Absent {
            moves.push((self.out.clone(), aside.join(file_name(&self.out))));
        }
        if self.record_before != Seen::Absent {
            moves.push((record.clone(), aside.join(record_name(&self.out))));
        }
        moves.push((self.path(), self.out.clone()));
        moves.push((staged_record.clone(), record.clone()));
        for (at, (from, to)) in moves.iter().enumerate() {
            let Err(e) = rename(from, to) else {
                continue;
            };
            let failure = io_error(&format!("move {} to", from.display()), to, e);
            // Undo every move made, newest first, carrying on past one that fails: each later
            // undo puts an earlier file back over what is in its way, so running to the end
            // leaves the most of the earlier pair in place.
            let undo_failures: Vec<String> = moves[..at]
                .iter()
                .rev()
                .filter_map(|(back, here)| {
                    rename(here, back)
                        .err()
                        .map(|e| format!("moving {} back failed ({e})", here.display()))
                })
                .collect();
            if self.written_outside().is_empty() {
                let undone = if undo_failures.is_empty() {
                    "every move made is undone".to_string()
                } else {
                    format!(
                        "{}, but the earlier pair is back in place",
                        undo_failures.join("; ")
                    )
                };
                return Err(self.discard(ArtError::new(format!("{failure}; {undone}"))));
            }
            let held = [
                &self.out,
                &record,
                &aside.join(file_name(&self.out)),
                &aside.join(record_name(&self.out)),
                &self.path(),
                &staged_record,
            ]
            .map(|path| {
                format!(
                    "{} holds {}",
                    path.display(),
                    self.describe(&look(path), &new_mesh, &new_record)
                )
            });
            let matched = if finished_pair(&self.out) {
                "the output and its record match each other"
            } else {
                "the output and its record do not match each other"
            };
            return Err(ArtError::new(format!(
                "{failure}; {}. What each path holds now, as looked at: {}; {matched}. The \
                 staging folder {} is kept: the next bake of this output puts the earlier pair \
                 back from it",
                undo_failures.join("; "),
                held.join("; "),
                self.dir.display()
            )));
        }
        fs::remove_dir_all(&self.dir).map_err(|e| {
            ArtError::new(format!(
                "the bake is in place, but its staging folder {} could not be removed: {e}",
                self.dir.display()
            ))
        })
    }

    /// What `seen` is, in the terms of this bake: the earlier or the new mesh or record,
    /// nothing, or other bytes.
    fn describe(&self, seen: &Seen, new_mesh: &Seen, new_record: &Seen) -> &'static str {
        match seen {
            Seen::Absent => "nothing",
            Seen::Other => "something that is not a readable file",
            s if s == new_mesh => "the new mesh",
            s if s == new_record => "the new record",
            s if *s == self.mesh_before => "the earlier mesh",
            s if *s == self.record_before => "the earlier record",
            _ => "bytes that are neither the earlier nor the new pair's",
        }
    }

    /// Refuses a staging folder that holds anything but the output and its record, or lacks
    /// either, and an output or record changed since the bake began; flushes the two to disk.
    fn check_staged(&self) -> Result<()> {
        let name = file_name(&self.out);
        let wanted: BTreeSet<String> = [name.clone(), record_name(&self.out)].into();
        let found: BTreeSet<String> = fs::read_dir(&self.dir)
            .map_err(|e| io_error("read", &self.dir, e))?
            .map(|entry| {
                entry
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .map_err(|e| io_error("read", &self.dir, e))
            })
            .collect::<Result<_>>()?;
        // What the operating system writes here (macOS's `._<name>` beside each file on exFAT,
        // `is_system_file`) is the system's, never the script's: passed over, while
        // an extra file is still named by its own name.
        let extra: Vec<&str> = found
            .difference(&wanted)
            .map(String::as_str)
            .filter(|n| !is_system_file(n))
            .collect();
        if !extra.is_empty() {
            return Err(ArtError::new(format!(
                "the bake wrote {} besides {name} in {}: a bake script writes only the path \
                 given after --out",
                extra.join(", "),
                self.dir.display()
            )));
        }
        for (path, what) in [
            (self.path(), "output"),
            (sidecar_path(&self.path()), "record"),
        ] {
            if !matches!(look(&path), Seen::File(_)) {
                return Err(ArtError::new(format!(
                    "the staged {what} {} is not a file",
                    path.display()
                )));
            }
            // Flushed before it is renamed, so a power cut cannot leave a renamed file empty.
            File::open(&path)
                .and_then(|file| file.sync_all())
                .map_err(|e| io_error("flush", &path, e))?;
        }
        if !self.written_outside().is_empty() {
            return Err(ArtError::new("the bake is not moved into place"));
        }
        Ok(())
    }
}

/// Puts back the earlier pair a commit stopped half-way left in `dir`'s `previous/`, unless the
/// output and its record are a finished pair, and says what it did. Refuses, saying what the
/// folder holds, when the pair cannot be put back, so the folder is never thrown away with it.
fn recover(out: &Path, dir: &Path) -> Result<Vec<String>> {
    let aside = dir.join("previous");
    let held: Vec<(PathBuf, PathBuf)> = [
        (aside.join(file_name(out)), out.to_path_buf()),
        (aside.join(record_name(out)), sidecar_path(out)),
    ]
    .into_iter()
    .filter(|(from, _)| fs::symlink_metadata(from).is_ok())
    .collect();
    if held.is_empty() {
        return Ok(Vec::new());
    }
    if finished_pair(out) {
        return Ok(vec![format!(
            "cleared the earlier pair a finished bake of {} left in {}",
            out.display(),
            aside.display()
        )]);
    }
    for (from, to) in &held {
        fs::rename(from, to).map_err(|e| {
            ArtError::new(format!(
                "a bake of {} was stopped while moving into place, and its earlier pair in {} \
                 could not be put back ({} to {}: {e}): move the files in {} beside {} by hand, \
                 then bake again",
                out.display(),
                aside.display(),
                from.display(),
                to.display(),
                aside.display(),
                out.display()
            ))
        })?;
    }
    Ok(vec![format!(
        "a bake of {} was stopped while moving into place: put back {} from {}",
        out.display(),
        held.iter()
            .map(|(_, to)| to.display().to_string())
            .collect::<Vec<_>>()
            .join(" and "),
        aside.display()
    )])
}
