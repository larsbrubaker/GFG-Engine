// Finding the OpenAI key: the `.env` parser (quotes, comments, `export`, a missing key) and the
// order the key is looked for in, environment first, then the `.env` file; and the messages a
// developer gets when there is none, which name the variable and the file but never a key.

use std::path::Path;

use gfg_art::key::{env_file_to_read, find_root, parse_env_file, resolve_key, KEY_VAR};

use crate::support::{run, scratch};

#[test]
fn env_file_values_take_quotes_comments_and_export() {
    let text = "# the developer's keys\n\
                \n\
                OPEN_AI_API_KEY=\"sk-quoted # not a comment\"\n\
                export OTHER='single quoted'\n\
                PLAIN = bare value # a comment\n\
                not a pair\n\
                =no name\n\
                EMPTY=\n";
    let pairs = parse_env_file(text);
    assert_eq!(pairs["OPEN_AI_API_KEY"], "sk-quoted # not a comment");
    assert_eq!(pairs["OTHER"], "single quoted");
    assert_eq!(pairs["PLAIN"], "bare value");
    assert_eq!(pairs["EMPTY"], "");
    assert_eq!(pairs.len(), 4);
}

#[test]
fn the_environment_wins_over_the_env_file() {
    let dir = scratch("key-order");
    let file = dir.join(".env");
    std::fs::write(&file, format!("{KEY_VAR}=from-file\n")).expect("write .env");
    assert_eq!(
        resolve_key(Some("from-env".into()), Some(&file)),
        Ok("from-env".into())
    );
    assert_eq!(resolve_key(None, Some(&file)), Ok("from-file".into()));
    // An empty variable counts as unset.
    assert_eq!(
        resolve_key(Some(" ".into()), Some(&file)),
        Ok("from-file".into())
    );
}

#[test]
fn a_missing_key_names_the_variable_and_the_file() {
    let dir = scratch("key-missing");
    let file = dir.join("keys.env");
    std::fs::write(&file, "SOME_OTHER_KEY=sk-other\n").expect("write .env");
    let error = resolve_key(None, Some(&file))
        .expect_err("no key")
        .to_string();
    assert!(error.contains(KEY_VAR), "{error}");
    assert!(error.contains("keys.env"), "{error}");
    assert!(!error.contains("sk-other"), "{error}");
    let error = resolve_key(None, None).expect_err("no file").to_string();
    assert!(
        error.contains(KEY_VAR) && error.contains("--env-file"),
        "{error}"
    );
    let error = resolve_key(None, Some(&dir.join("absent.env")))
        .expect_err("unreadable file")
        .to_string();
    assert!(error.contains("absent.env"), "{error}");
}

#[test]
fn the_root_env_file_is_used_only_when_no_flag_names_one() {
    let dir = scratch("key-root");
    std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").expect("manifest");
    let nested = dir.join("crates/x/src");
    std::fs::create_dir_all(&nested).expect("nested folder");
    let root = find_root(&nested).expect("found the root");
    assert_eq!(root, dir);
    // No .env at the root yet: nothing to read.
    assert_eq!(env_file_to_read(None, Some(&root)), None);
    std::fs::write(dir.join(".env"), format!("{KEY_VAR}=root-key\n")).expect("write .env");
    assert_eq!(env_file_to_read(None, Some(&root)), Some(dir.join(".env")));
    let flag = Path::new("/elsewhere/.env");
    assert_eq!(
        env_file_to_read(Some(flag), Some(&root)),
        Some(flag.to_path_buf())
    );
}

#[test]
fn the_command_line_reads_the_key_from_env_file() {
    let dir = scratch("key-cli");
    // A settings file pointing nowhere: the key is looked for before any request is made, and
    // a missing one stops the run with the message.
    std::fs::write(
        dir.join("bridge.json"),
        "{\"format\": 1, \"model\": \"m\", \"endpoint\": \"http://127.0.0.1:9\", \
         \"size\": \"1024x1024\", \"quality\": \"low\", \"blender\": \"5.3\"}",
    )
    .expect("settings");
    std::fs::write(dir.join("empty.env"), "# nothing here\n").expect("env file");
    let error = run(
        &dir,
        None,
        &[
            "models",
            "--config",
            "bridge.json",
            "--env-file",
            "empty.env",
        ],
    )
    .expect_err("no key");
    assert!(
        error.contains(KEY_VAR) && error.contains("empty.env"),
        "{error}"
    );
}

#[test]
fn settings_with_another_format_are_refused() {
    let dir = scratch("settings-format");
    std::fs::write(
        dir.join("bridge.json"),
        "{\"format\": 7, \"model\": \"m\", \"endpoint\": \"e\", \"size\": \"s\", \
         \"quality\": \"q\", \"blender\": \"5.3\"}",
    )
    .expect("settings");
    let error = run(&dir, Some("k"), &["models", "--config", "bridge.json"])
        .expect_err("format 7 is refused");
    assert!(error.contains("format 7"), "{error}");
}
