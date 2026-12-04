// A bake's stage (`gfg_art::stage`) driven by hand, with no Blender: the staged pair moves into
// place and nothing is left; a rename failing at any step of the commit leaves the old pair
// exactly as it was, and when even putting it back fails the error says which file holds what;
// a staging folder holding anything besides the output and its record, or missing the record,
// is refused naming it; a file written outside the staging path is named; a commit whose undo
// fails too is reported by what each path holds, as looked at; the next bake puts back an
// earlier pair a stopped commit left, or clears what a finished one left; and one bake of an
// output at a time, under a lock the system frees when its holder dies and a bake frees the
// moment it ends, even while another process is starting with a copy of it, two outputs in one
// folder never blocking each other.

use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use gfg_art::origin::{sha256_hex, sidecar_path};
use gfg_art::stage::{lock_path, staging_dir, Stage};

use crate::support::scratch;

/// An output `door.glb` in a fresh folder, with an earlier mesh and record on disk.
fn earlier(name: &str) -> PathBuf {
    let out = scratch(name).join("door.glb");
    std::fs::write(&out, b"old mesh").expect("old mesh");
    std::fs::write(sidecar_path(&out), b"old record").expect("old record");
    out
}

/// Writes the staged pair a bake would.
fn bake(stage: &Stage) {
    std::fs::write(stage.path(), b"new mesh").expect("staged mesh");
    std::fs::write(sidecar_path(&stage.path()), b"new record").expect("staged record");
}

fn pair(out: &Path) -> (Vec<u8>, Vec<u8>) {
    (
        std::fs::read(out).expect("the mesh"),
        std::fs::read(sidecar_path(out)).expect("the record"),
    )
}

/// Whether no bake holds the lock of `out` (its file may stay; only the lock matters). A lock
/// the probe takes it releases itself, as a stage does, so a process another test is starting
/// cannot keep it held past the probe.
fn lock_free(out: &Path) -> bool {
    match std::fs::File::open(lock_path(out)) {
        Ok(file) => {
            let free = file.try_lock().is_ok();
            if free {
                file.unlock().expect("the probe releases the lock it took");
            }
            free
        }
        Err(_) => true,
    }
}

fn assert_clean(out: &Path) {
    assert!(!staging_dir(out).exists(), "the staging folder is left");
    assert!(lock_free(out), "the lock is still held");
}

#[test]
fn a_staged_pair_moves_into_place() {
    let out = earlier("stage-commit");
    let (stage, notes) = Stage::begin(&out).expect("the stage begins");
    assert!(notes.is_empty(), "{notes:?}");
    bake(&stage);
    std::fs::write(staging_dir(&out).join("._door.glb"), b"attributes").unwrap();
    stage.commit().expect("the commit");
    assert_eq!(pair(&out), (b"new mesh".to_vec(), b"new record".to_vec()));
    assert_clean(&out);
}

#[test]
fn a_commit_failing_at_any_step_leaves_the_old_pair() {
    // The moves: old mesh aside, old record aside, new mesh in, new record in.
    for failing in 0..4 {
        let out = earlier(&format!("stage-fail-{failing}"));
        let (stage, _) = Stage::begin(&out).expect("the stage begins");
        bake(&stage);
        let mut count = 0;
        let error = stage
            .commit_with(&mut |from, to| {
                count += 1;
                if count == failing + 1 {
                    Err(io::Error::other("the disk refused"))
                } else {
                    std::fs::rename(from, to)
                }
            })
            .expect_err("the commit fails")
            .to_string();
        assert!(error.contains("the disk refused"), "{failing}: {error}");
        assert!(
            error.contains("every move made is undone"),
            "{failing}: {error}"
        );
        assert!(
            error.contains("and its record are left as they were (checked"),
            "{failing}: {error}"
        );
        assert_eq!(
            pair(&out),
            (b"old mesh".to_vec(), b"old record".to_vec()),
            "{failing}"
        );
        assert_clean(&out);
    }
}

#[test]
fn a_commit_that_cannot_put_things_back_says_where_they_are() {
    let out = earlier("stage-stuck");
    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    bake(&stage);
    let mut count = 0;
    // The first two moves work; every one after fails, putting back included.
    let error = stage
        .commit_with(&mut |from, to| {
            count += 1;
            if count <= 2 {
                std::fs::rename(from, to)
            } else {
                Err(io::Error::other("the disk refused"))
            }
        })
        .expect_err("the commit fails")
        .to_string();
    let aside = staging_dir(&out).join("previous");
    for held in [
        format!("{} holds nothing", out.display()),
        format!(
            "{} holds the earlier mesh",
            aside.join("door.glb").display()
        ),
        format!(
            "{} holds the earlier record",
            aside.join("door.glb.origin.json").display()
        ),
        "the output and its record do not match each other".to_string(),
        "is kept".to_string(),
    ] {
        assert!(error.contains(&held), "{held}: {error}");
    }
    assert!(lock_free(&out), "the lock is freed");

    // The next bake of the output puts the earlier pair back before anything else.
    let (stage, notes) = Stage::begin(&out).expect("the next bake begins");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("was stopped while moving into place: put back")),
        "{notes:?}"
    );
    assert_eq!(pair(&out), (b"old mesh".to_vec(), b"old record".to_vec()));
    drop(stage.discard(gfg_art::ArtError::new("stopped")));
    assert_clean(&out);
}

#[test]
fn a_commit_whose_undo_fails_too_reports_what_is_on_disk() {
    // The new record's move fails, then putting the new mesh back fails too; the undo carries
    // on and puts the earlier mesh back over the new one, so the earlier pair is whole again,
    // and the report says so from what it finds, not that the output holds the new mesh.
    let out = earlier("stage-double");
    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    bake(&stage);
    let mut count = 0;
    let error = stage
        .commit_with(&mut |from, to| {
            count += 1;
            if count == 4 || count == 5 {
                Err(io::Error::other("the disk refused"))
            } else {
                std::fs::rename(from, to)
            }
        })
        .expect_err("the commit fails")
        .to_string();
    assert_eq!(pair(&out), (b"old mesh".to_vec(), b"old record".to_vec()));
    assert!(error.contains("back failed"), "{error}");
    assert!(
        error.contains("the earlier pair is back in place"),
        "{error}"
    );
    assert!(
        error.contains("and its record are left as they were (checked"),
        "{error}"
    );
    assert!(!error.contains("holds the new mesh"), "{error}");
    assert_clean(&out);
}

/// Lays out on disk what a commit killed after the new mesh moved in leaves: the earlier pair
/// in the staging folder's `previous/`, the new mesh at the output and no record.
fn stopped_commit(name: &str) -> PathBuf {
    let out = scratch(name).join("door.glb");
    let aside = staging_dir(&out).join("previous");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("door.glb"), b"old mesh").unwrap();
    std::fs::write(aside.join("door.glb.origin.json"), b"old record").unwrap();
    std::fs::write(&out, b"new mesh").unwrap();
    out
}

#[test]
fn a_bake_puts_back_the_pair_a_killed_commit_left() {
    let out = stopped_commit("stage-recover");
    let (stage, notes) = Stage::begin(&out).expect("the bake begins");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("was stopped while moving into place: put back")),
        "{notes:?}"
    );
    assert_eq!(pair(&out), (b"old mesh".to_vec(), b"old record".to_vec()));
    bake(&stage);
    stage.commit().expect("the bake goes on and lands");
    assert_eq!(pair(&out), (b"new mesh".to_vec(), b"new record".to_vec()));
    assert_clean(&out);
}

#[test]
fn a_finished_pair_keeps_its_place_and_the_leftovers_go() {
    let out = stopped_commit("stage-finished");
    let record = format!("{{\"sha256\": \"{}\"}}", sha256_hex(b"new mesh"));
    std::fs::write(sidecar_path(&out), &record).unwrap();
    let (stage, notes) = Stage::begin(&out).expect("the bake begins");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("cleared the earlier pair a finished bake")),
        "{notes:?}"
    );
    assert_eq!(pair(&out), (b"new mesh".to_vec(), record.into_bytes()));
    drop(stage.discard(gfg_art::ArtError::new("stopped")));
    assert_clean(&out);
}

#[test]
fn a_staging_folder_with_more_than_the_pair_or_no_record_is_refused() {
    let out = earlier("stage-extra");
    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    bake(&stage);
    // macOS's AppleDouble companions (`._<name>`, made on volumes such as exFAT) are the
    // system's: passed over, while an extra file is named by its own name.
    for name in [
        "._door.glb",
        "._door.glb.origin.json",
        "preview.png",
        "._preview.png",
    ] {
        std::fs::write(staging_dir(&out).join(name), b"x").unwrap();
    }
    let error = stage.commit().expect_err("refused").to_string();
    assert!(
        error.contains("the bake wrote preview.png besides door.glb in"),
        "{error}"
    );
    assert_eq!(pair(&out), (b"old mesh".to_vec(), b"old record".to_vec()));
    assert_clean(&out);

    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    std::fs::write(stage.path(), b"new mesh").unwrap();
    let error = stage.commit().expect_err("refused").to_string();
    assert!(error.contains("the staged record"), "{error}");
    assert!(error.contains("is not a file"), "{error}");
    assert_eq!(pair(&out), (b"old mesh".to_vec(), b"old record".to_vec()));
    assert_clean(&out);
}

#[test]
fn a_file_written_outside_the_staging_path_is_named() {
    let out = earlier("stage-outside");
    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    std::fs::write(&out, b"written directly").unwrap();
    let error = stage
        .discard(gfg_art::ArtError::new("the bake failed"))
        .to_string();
    assert!(
        error.contains(&format!(
            "the script wrote outside its staging path: {} changed during the bake",
            out.display()
        )),
        "{error}"
    );
    assert!(!error.contains("left as they were"), "{error}");
    assert_clean(&out);

    // A commit refuses too, rather than replace what the script wrote unseen.
    let (stage, _) = Stage::begin(&out).expect("the stage begins");
    bake(&stage);
    std::fs::write(sidecar_path(&out), b"record written directly").unwrap();
    let error = stage.commit().expect_err("refused").to_string();
    assert!(error.contains("wrote outside its staging path"), "{error}");
    assert_eq!(std::fs::read(&out).unwrap(), b"written directly");
    assert_clean(&out);
}

#[test]
fn a_second_bake_of_an_output_is_refused_while_the_first_runs() {
    let out = earlier("stage-lock");
    let (first, _) = Stage::begin(&out).expect("the first bake begins");
    let error = Stage::begin(&out)
        .expect_err("a second is refused")
        .to_string();
    assert!(
        error.contains(&format!("another bake of {} is running", out.display())),
        "{error}"
    );
    assert!(
        staging_dir(&out).exists(),
        "the first bake's folder is left alone"
    );
    // Another output in the same folder is a bake of its own.
    let other = out.with_file_name("gate.glb");
    let (second, notes) = Stage::begin(&other).expect("another output bakes alongside");
    assert!(notes.is_empty(), "{notes:?}");
    drop(second.discard(gfg_art::ArtError::new("stopped")));
    drop(first.discard(gfg_art::ArtError::new("stopped")));
    let (again, _) = Stage::begin(&out).expect("a bake begins once the first is over");
    drop(again.discard(gfg_art::ArtError::new("stopped")));
    assert_clean(&out);
}

/// A child process killed (and waited for) when dropped.
struct KilledOnDrop(Child);

impl Drop for KilledOnDrop {
    fn drop(&mut self) {
        // Already ended when the test killed it itself; nothing then to report.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The environment variable naming the output the helper below holds the lock of.
const HOLD: &str = "XRPG_ART_TEST_HOLD_LOCK";

/// Run only as the child of the test below: begins a bake of the output `HOLD` names, says so
/// and waits to be killed.
#[test]
#[ignore = "the child process of a_lock_whose_holder_was_killed_is_free_again"]
fn hold_a_bake_lock_until_killed() {
    let Some(out) = std::env::var_os(HOLD) else {
        return;
    };
    let (_stage, _) = Stage::begin(Path::new(&out)).expect("the child's bake begins");
    println!("lock held by the child");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn a_lock_whose_holder_was_killed_is_free_again() {
    let out = earlier("stage-killed");
    let child = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "--exact",
            "stage_tests::hold_a_bake_lock_until_killed",
            "--ignored",
            "--nocapture",
        ])
        .env(HOLD, &out)
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts");
    // Killed however this test ends, a failed assertion included, so it never outlives it.
    let mut child = KilledOnDrop(child);
    let stdout = child.0.stdout.take().expect("its output");
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let held = BufReader::new(stdout)
            .lines()
            .map_while(|line| line.ok())
            .any(|line| line.contains("lock held by the child"));
        let _ = said.send(held);
    });
    let held = heard.recv_timeout(Duration::from_secs(30));
    assert_eq!(held, Ok(true), "the child took the lock within 30 s");
    let error = Stage::begin(&out)
        .expect_err("the child's bake holds the output")
        .to_string();
    assert!(error.contains("another bake of"), "{error}");
    child.0.kill().expect("the child is killed");
    child.0.wait().expect("it ends");
    // Killed, it ran no clean-up of its own: the system freed its lock.
    let (stage, notes) = Stage::begin(&out).expect("the lock is free again");
    assert!(notes.is_empty(), "{notes:?}");
    drop(stage.discard(gfg_art::ArtError::new("stopped")));
    assert_clean(&out);
}

/// A process started from another thread, between its fork and its exec, holds a copy of every
/// descriptor the bake had open, the lock's included, as a test thread starting the CLI or
/// Blender does for a moment at any time. This one stays in that gap for a while: its
/// `pre_exec` runs in the forked child, before the exec closes the copies. `spawn` returns
/// only once the child has exec'd, so it runs on a thread of its own, and the child says it is
/// in the gap by writing a byte down a pipe before it sleeps; this returns once it has.
#[cfg(unix)]
fn forked_child_in_its_gap() -> std::thread::JoinHandle<KilledOnDrop> {
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    let (mut heard, said) = io::pipe().expect("a pipe");
    let spawner = std::thread::spawn(move || {
        let mut command = Command::new("true");
        // SAFETY: the closure runs in the forked child before exec and makes only a `write`
        // and a `nanosleep` (std's sleep) system call, each safe to make there: it allocates
        // nothing and takes no lock.
        unsafe {
            command.pre_exec(move || {
                (&said).write_all(b"x")?;
                std::thread::sleep(Duration::from_millis(500));
                Ok(())
            });
        }
        KilledOnDrop(command.spawn().expect("the child starts"))
    });
    let mut byte = [0u8; 1];
    heard
        .read_exact(&mut byte)
        .expect("the child is in its gap");
    spawner
}

#[cfg(unix)]
#[test]
fn a_bake_that_ends_while_a_process_is_starting_frees_its_lock() {
    for ends in ["discard", "commit", "failed commit"] {
        let out = earlier(&format!("stage-forked-{}", ends.replace(' ', "-")));
        let (stage, _) = Stage::begin(&out).expect("the stage begins");
        bake(&stage);
        let child = forked_child_in_its_gap();
        match ends {
            "discard" => drop(stage.discard(gfg_art::ArtError::new("stopped"))),
            "commit" => stage.commit().expect("the commit"),
            _ => drop(
                stage
                    .commit_with(&mut |_, _| Err(io::Error::other("the disk refused")))
                    .expect_err("the commit fails"),
            ),
        }
        // The child still holds its copy of the lock's descriptor; the bake is over all the same.
        assert_clean(&out);
        let (again, _) = Stage::begin(&out).expect("the next bake begins at once");
        drop(again.discard(gfg_art::ArtError::new("stopped")));
        drop(child.join().expect("the child was started"));
    }
}
