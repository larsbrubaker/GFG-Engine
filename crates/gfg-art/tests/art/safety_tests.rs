// The origin sidecar as a file format (its `format` number, a written one loading back) and
// the key's safety: no endpoint but https or this machine,
// and no copy of the key in an error the API sends back.

use gfg_art::openai::{api_error, check_endpoint};
use gfg_art::origin::{load_sidecar, sidecar_path, write_generated, Provenance};

use crate::support::{fake_api, run, scratch, settings};

#[test]
fn a_written_sidecar_loads_back_and_records_an_opaque_background() {
    let dir = scratch("sidecar-roundtrip");
    let out = dir.join("plain.png");
    let asked = Provenance {
        model: "m",
        prompt: "p",
        size: "1024x1024",
        quality: "low",
        transparent: false,
    };
    let report = write_generated(&out, b"\x89PNG bytes", &asked).expect("written");
    let origin = load_sidecar(&sidecar_path(&out)).expect("loads back");
    assert_eq!(origin.background, "opaque");
    assert_eq!(origin.sha256, report.sha256);
    assert_eq!(origin.license, "LicenseRef-Ours-Generated");
}

#[test]
fn a_sidecar_of_an_unknown_format_is_refused() {
    let dir = scratch("sidecar-format");
    let path = dir.join("x.png.origin.json");
    std::fs::write(&path, "{\"format\": 2, \"kind\": \"generated\"}").expect("write");
    let error = load_sidecar(&path)
        .expect_err("format 2 is unknown")
        .to_string();
    assert!(error.contains("format 2"), "{error}");
    std::fs::write(&path, "{\"kind\": \"generated\"}").expect("write");
    let error = load_sidecar(&path).expect_err("no format").to_string();
    assert!(error.contains("(none)"), "{error}");
}

#[test]
fn only_https_or_this_machine_may_receive_the_key() {
    for allowed in [
        "https://api.openai.com/v1",
        "http://127.0.0.1:4000/v1",
        "http://localhost/v1",
        "http://LOCALHOST:80",
        "http://[::1]:8080/v1",
    ] {
        assert!(check_endpoint(allowed).is_ok(), "{allowed} is allowed");
    }
    for refused in [
        "http://api.openai.com/v1",
        "http://127.0.0.1.evil.example/v1",
        "http://localhost.example:80",
        "ftp://127.0.0.1",
        "api.openai.com/v1",
    ] {
        assert!(check_endpoint(refused).is_err(), "{refused} is refused");
    }
    // Through the command line: refused before any request, with what to fix.
    let dir = scratch("endpoint-refused");
    let config = settings(&dir, "http://example.com/v1");
    let error = run(
        &dir,
        Some("sk-plain"),
        &["models", "--config", config.to_str().expect("UTF-8 path")],
    )
    .expect_err("plain http to another host is refused");
    assert!(error.contains("https://"), "{error}");
    assert!(!error.contains("sk-plain"), "{error}");
}

#[test]
fn an_api_error_that_echoes_the_key_has_it_cut_out() {
    let key = "sk-echoed-secret-1234";
    let error = api_error(
        "image generation",
        key,
        401,
        &format!("{{\"error\": {{\"message\": \"Incorrect API key provided: {key}.\"}}}}"),
    )
    .to_string();
    assert!(!error.contains(key), "{error}");
    assert!(error.contains("[key removed]"), "{error}");
    assert!(error.contains("401"), "{error}");

    // The same through a real reply from the fake API.
    let dir = scratch("key-echo");
    let (endpoint, _received) = fake_api(
        401,
        format!("{{\"error\": {{\"message\": \"Incorrect API key provided: {key}\"}}}}"),
    );
    let config = settings(&dir, &endpoint);
    let error = run(
        &dir,
        Some(key),
        &["models", "--config", config.to_str().expect("UTF-8 path")],
    )
    .expect_err("401");
    assert!(!error.contains(key), "{error}");
    assert!(error.contains("Incorrect API key provided"), "{error}");
}
