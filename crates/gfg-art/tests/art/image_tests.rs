// `gfg-art image` and `gfg-art models` against the fake Images API: the request carries
// the prompt, size, model and the bearer key; the PNG and its origin sidecar land with the
// right hash; an API error reaches the developer with its message and without the key.

use base64::Engine;
use serde_json::Value;

use gfg_art::origin::sha256_hex;

use crate::support::{fake_api, run, scratch, settings};

/// A tiny byte string that starts like a PNG, which is all the bridge checks.
fn fake_png() -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    png.extend_from_slice(b"not really pixels, but bytes to hash");
    png
}

#[test]
fn image_sends_the_prompt_and_writes_the_png_with_its_origin() {
    let dir = scratch("image");
    let png = fake_png();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    let (endpoint, received) = fake_api(
        200,
        format!("{{\"data\": [{{\"b64_json\": \"{encoded}\"}}]}}"),
    );
    let config = settings(&dir, &endpoint);
    let printed = run(
        &dir,
        Some("sk-test-key"),
        &[
            "image",
            "--config",
            config.to_str().expect("UTF-8 path"),
            "--prompt",
            "a worn cobblestone texture",
            "--out",
            "textures/stone.png",
            "--size",
            "1536x1024",
            "--transparent",
        ],
    )
    .expect("image succeeds");

    let request = received.recv().expect("the server saw a request");
    assert_eq!(request.request_line, "POST /v1/images/generations HTTP/1.1");
    assert_eq!(request.header("authorization"), Some("Bearer sk-test-key"));
    let body: Value = serde_json::from_str(&request.body).expect("JSON body");
    assert_eq!(body["prompt"], "a worn cobblestone texture");
    assert_eq!(body["size"], "1536x1024");
    // Not given on the command line, so from the settings file.
    assert_eq!(body["model"], "test-image-model");
    assert_eq!(body["quality"], "medium");
    assert_eq!(body["background"], "transparent");
    assert_eq!(body["n"], 1);

    let out = dir.join("textures/stone.png");
    assert_eq!(std::fs::read(&out).expect("png written"), png);
    let hash = sha256_hex(&png);
    let sidecar: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("textures/stone.png.origin.json")).expect("sidecar"),
    )
    .expect("sidecar JSON");
    assert_eq!(sidecar["kind"], "generated");
    assert_eq!(sidecar["by"], "test-image-model");
    assert_eq!(sidecar["prompt"], "a worn cobblestone texture");
    assert_eq!(sidecar["size"], "1536x1024");
    assert_eq!(sidecar["sha256"], hash.as_str());
    assert_eq!(sidecar["bytes"], png.len() as u64);
    assert_eq!(sidecar["license"], "LicenseRef-Ours-Generated");
    assert_eq!(sidecar["format"], 1);
    assert_eq!(sidecar["background"], "transparent");
    // What the developer reads: the path, its size and its hash, never the key.
    assert!(
        printed.contains(&format!("{} bytes", png.len())),
        "{printed}"
    );
    assert!(printed.contains(&hash), "{printed}");
    assert!(!printed.contains("sk-test-key"), "{printed}");
}

#[test]
fn a_known_hash_is_the_sha256_of_the_bytes() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn an_api_error_surfaces_its_status_and_message_without_the_key() {
    let dir = scratch("api-error");
    let (endpoint, _received) = fake_api(
        400,
        "{\"error\": {\"message\": \"Invalid size '9x9'. Supported sizes are 1024x1024.\", \
         \"type\": \"invalid_request_error\"}}"
            .to_string(),
    );
    let config = settings(&dir, &endpoint);
    let error = run(
        &dir,
        Some("sk-secret-key"),
        &[
            "image",
            "--config",
            config.to_str().expect("UTF-8 path"),
            "--prompt",
            "x",
            "--out",
            "x.png",
            "--size",
            "9x9",
        ],
    )
    .expect_err("a 400 is an error");
    assert!(error.contains("400"), "{error}");
    assert!(error.contains("Invalid size '9x9'"), "{error}");
    assert!(!error.contains("sk-secret-key"), "{error}");
    assert!(
        !dir.join("x.png").exists(),
        "nothing is written on an error"
    );
}

#[test]
fn a_reply_that_is_not_a_png_is_refused() {
    let dir = scratch("not-png");
    let encoded = base64::engine::general_purpose::STANDARD.encode(b"GIF89a");
    let (endpoint, _received) = fake_api(
        200,
        format!("{{\"data\": [{{\"b64_json\": \"{encoded}\"}}]}}"),
    );
    let config = settings(&dir, &endpoint);
    let config = config.to_str().expect("UTF-8 path");
    let args = [
        "image", "--config", config, "--prompt", "x", "--out", "x.png",
    ];
    let error = run(&dir, Some("k"), &args).expect_err("not a PNG");
    assert!(error.contains("not a PNG"), "{error}");
}

#[test]
fn endpoint_flag_overrides_the_settings() {
    let dir = scratch("endpoint");
    let (endpoint, received) = fake_api(
        200,
        "{\"data\": [{\"id\": \"gpt-4o\"}, {\"id\": \"gpt-image-1\"}, {\"id\": \"dall-e-3\"}, \
         {\"id\": \"chatgpt-image-latest\"}]}"
            .to_string(),
    );
    // The settings point nowhere; the flag points at the fake server.
    let config = settings(&dir, "http://127.0.0.1:9/unreachable");
    let printed = run(
        &dir,
        Some("sk-models"),
        &[
            "models",
            "--config",
            config.to_str().expect("UTF-8 path"),
            "--endpoint",
            &endpoint,
        ],
    )
    .expect("models succeeds");
    let request = received.recv().expect("the server saw a request");
    assert_eq!(request.request_line, "GET /v1/models HTTP/1.1");
    assert_eq!(request.header("authorization"), Some("Bearer sk-models"));
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines,
        [
            "chatgpt-image-latest",
            "gpt-image-1",
            "(4 model ids in all; the image models are listed above)"
        ]
    );
}

#[test]
fn image_without_a_prompt_says_what_is_missing() {
    let dir = scratch("usage");
    let error = run(&dir, Some("k"), &["image", "--out", "x.png"]).expect_err("needs a prompt");
    assert!(error.contains("--prompt"), "{error}");
    let error = run(&dir, Some("k"), &["paint"]).expect_err("unknown command");
    assert!(
        error.contains(
            "image, models, reduce, meshy generate, meshy adopt, meshy bake and meshy check"
        ),
        "{error}"
    );
    let help = run(&dir, None, &["--help"]).expect("help prints");
    assert!(help.contains("OPEN_AI_API_KEY"), "{help}");
}
