// A generated character's recipe and what `meshy bake` refuses of one before Blender is looked
// for, and what is asked of Meshy and of the image model for it: a figure is asked for in an A
// pose at the texture resolution its recipe wants, and a concept drawn from reference pictures
// goes to the edits route with them, its record naming each.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::Value;

use gfg_art::meshy_api::ConceptRequest;
use gfg_art::meshy_character::{
    character_problem, script_args, Character, CharacterSettings, POSE_MODE, SETTINGS_PATH,
};
use gfg_art::meshy_recipe::{parse_recipe, recipe_text, MeshyRecipe};
use gfg_art::origin::sha256_hex;

use crate::support::{fake_api, run, scratch, settings};

const KNIGHT: &str = r#"{
  "format": 1,
  "concept": [
    "art/generated/meshy/knight/concept_front.png",
    "art/generated/meshy/knight/concept_back.png"
  ],
  "hd_texture": true,
  "ai_model": "meshy-7.1",
  "longest_side_m": 1.95,
  "triangles": 40000,
  "texture_px": 2048,
  "character": {
    "body": "human_heavy",
    "shin_m": 0.09
  }
}
"#;

fn parsed(text: &str) -> Result<MeshyRecipe, String> {
    parse_recipe(text, Path::new("recipe.json")).map_err(|e| e.to_string())
}

fn refused(from: &str, to: &str) -> String {
    assert!(KNIGHT.contains(from), "the recipe has {from}");
    parsed(&KNIGHT.replace(from, to)).expect_err("refused")
}

#[test]
fn a_characters_recipe_loads_and_writes_back_the_same_text() {
    let recipe = parsed(KNIGHT).expect("loads");
    let character = recipe.character.as_ref().expect("a character");
    assert_eq!(character.body, "human_heavy");
    assert_eq!(character.shin_m, Some(0.09));
    assert_eq!(character.depth_m, None);
    assert_eq!(recipe_text(&recipe).expect("text"), KNIGHT);
}

#[test]
fn a_character_that_cannot_be_rigged_is_refused_naming_the_rule() {
    let why = refused("human_heavy", "Human Heavy");
    assert!(why.contains("character.body"), "{why}");
    let why = refused("\"shin_m\": 0.09", "\"shin_m\": 0.9");
    assert!(why.contains("character.shin_m 0.9"), "{why}");
    let why = refused("\"shin_m\": 0.09", "\"depth_m\": -0.5");
    assert!(why.contains("character.depth_m -0.5"), "{why}");
    let why = refused("\"texture_px\": 2048", "\"texture_px\": 4096");
    assert!(why.contains("512, 1024 or 2048"), "{why}");
    let why = refused("\"shin_m\": 0.09", "\"height\": 2");
    assert!(why.contains("unknown field"), "{why}");
}

#[test]
fn an_item_keeps_its_own_limits() {
    let item = KNIGHT.replace(
        "  \"texture_px\": 2048,\n  \"character\": {\n    \"body\": \"human_heavy\",\n    \"shin_m\": 0.09\n  }\n",
        "  \"texture_px\": 2048\n",
    );
    let why = parsed(&item).expect_err("an item's concept needs a texture prompt");
    assert!(why.contains("a concept needs a texture_prompt"), "{why}");
    let painted = item.replace(
        "\"hd_texture\"",
        "\"texture_prompt\": \"steel\",\n  \"hd_texture\"",
    );
    let why = parsed(&painted).expect_err("2048 is a character's");
    assert!(why.contains("2048 must be 512 or 1024"), "{why}");
}

#[test]
fn a_character_is_asked_for_in_an_a_pose_and_an_item_in_none() {
    let images = ["data:image/png;base64,AA==".to_string()];
    let item = ConceptRequest {
        images: &images,
        ai_model: "meshy-7.1",
        texture_prompt: "steel",
        image_enhancement: false,
        hd_texture: false,
        pose_mode: None,
    };
    let body = item.body();
    assert_eq!(body["texture_prompt"], "steel");
    assert!(body.get("pose_mode").is_none() && body.get("hd_texture").is_none());
    let figure = ConceptRequest {
        texture_prompt: "",
        hd_texture: true,
        pose_mode: Some(POSE_MODE),
        ..item
    };
    let body = figure.body();
    assert_eq!(body["pose_mode"], "a-pose");
    assert_eq!(body["hd_texture"], true);
    assert!(body.get("texture_prompt").is_none());
}

/// A checkout with the heavy body's mesh, under `license`.
fn with_body(name: &str, license: &str) -> PathBuf {
    let dir = scratch(name);
    let meshes = dir.join("assets/meshes");
    fs::create_dir_all(&meshes).expect("meshes");
    fs::write(meshes.join("body_human_heavy.glb"), b"glTF").expect("body");
    fs::write(
        meshes.join("body_human_heavy.glb.origin.json"),
        format!("{{\"format\": 1, \"license\": \"{license}\"}}"),
    )
    .expect("record");
    dir
}

#[test]
fn a_bake_refuses_a_wrong_name_a_body_flag_and_a_body_not_ours() {
    let recipe = parsed(KNIGHT).expect("loads");
    let character: &Character = recipe.character.as_ref().expect("a character");
    let ours = with_body("character", "LicenseRef-Ours");
    let right = Path::new("assets/meshes/body_knight.glb");
    let check = |root: &Path, body, out| {
        character_problem(root, "knight", character, body, out).map_err(|e| e.to_string())
    };
    check(&ours, None, Some(right)).expect("a bake that can be made");
    let why = check(&ours, Some("elf_slim"), Some(right)).expect_err("--body");
    assert!(why.contains("Leave --body out"), "{why}");
    let why = check(&ours, None, Some(Path::new("gear_knight.glb"))).expect_err("name");
    assert!(why.contains("body_knight.glb"), "{why}");
    let bought = with_body("character-bought", "Fab-Standard");
    let why = check(&bought, None, Some(right)).expect_err("licence");
    assert!(why.contains("Fab-Standard"), "{why}");
    let bare = scratch("character-bare");
    let why = check(&bare, None, Some(right)).expect_err("no body");
    assert!(why.contains("no body at"), "{why}");
}

#[test]
fn the_script_is_told_the_figures_height_body_and_measures() {
    let recipe = parsed(KNIGHT).expect("loads");
    let character = recipe.character.as_ref().expect("a character");
    let args = script_args(Path::new("/game"), "knight", &recipe, character).expect("args");
    let expected = [
        "--name",
        "body_knight.body",
        "--body",
        "/game/assets/meshes/body_human_heavy.glb",
        "--height",
        "1.95",
        "--shin",
        "0.09",
    ];
    assert_eq!(args, expected);
}

#[test]
fn a_characters_regions_are_checked_and_given_to_the_script() {
    let with = |regions: &str| {
        parsed(&KNIGHT.replace(
            "\"shin_m\": 0.09",
            &format!("\"shin_m\": 0.09, \"regions\": {regions}"),
        ))
        .map_err(|e| e.to_string())
    };
    let hood = r#"{"name": "hood", "above_m": 1.7, "keep": {"at": [0.0, 0.1, 1.8],
        "radii": [0.1, 0.1, 0.1]}}"#;
    let recipe = with(&format!("[{hood}]")).expect("loads");
    let character = recipe.character.as_ref().expect("a character");
    let args = script_args(Path::new("/game"), "knight", &recipe, character).expect("args");
    let given = args.iter().position(|a| a == "--regions").expect("given") + 1;
    let given: Value = serde_json::from_str(&args[given]).expect("JSON");
    assert_eq!(
        given,
        serde_json::json!([serde_json::from_str::<Value>(hood).expect("JSON")])
    );
    for (regions, wanted) in [
        (format!("[{hood}, {hood}]"), "names `hood` twice"),
        (hood_as(hood, "\"hood\"", "\"rest\""), "`rest`"),
        (hood_as(hood, "\"hood\"", "\"The hood\""), "`The hood`"),
        (hood_as(hood, "1.7", "0.0"), "above_m 0"),
        (
            hood_as(hood, "[0.1, 0.1, 0.1]", "[0.1, 0.0, 0.1]"),
            "`radii` above 0",
        ),
    ] {
        let why = with(&regions).expect_err(wanted);
        assert!(why.contains(wanted), "want `{wanted}` in: {why}");
    }
}

/// The one-region list of `hood` with `from` made `to`.
fn hood_as(hood: &str, from: &str, to: &str) -> String {
    format!("[{}]", hood.replace(from, to))
}

#[test]
fn the_settings_check_a_characters_side_and_budget() {
    let dir = scratch("character_settings");
    fs::create_dir_all(dir.join("art")).expect("art");
    let load = |format: u32, px: u32, bytes: u64| {
        let text =
            format!(r#"{{"format": {format}, "texture_px": {px}, "budget_bytes": {bytes}}}"#);
        fs::write(dir.join(SETTINGS_PATH), text).expect("settings");
        CharacterSettings::load(&dir).map_err(|e| e.to_string())
    };
    let own = load(1, 2048, 9_000_000).expect("loads");
    assert_eq!((own.texture_px, own.budget_bytes), (2048, 9_000_000));
    let why = load(2, 2048, 9_000_000).expect_err("format");
    assert!(why.contains("format 2"), "{why}");
    let why = load(1, 4096, 9_000_000).expect_err("side");
    assert!(why.contains("texture_px 4096"), "{why}");
    let why = load(1, 2048, 0).expect_err("budget");
    assert!(why.contains("budget_bytes"), "{why}");
    fs::remove_file(dir.join(SETTINGS_PATH)).expect("remove");
    let why = CharacterSettings::load(&dir)
        .map_err(|e| e.to_string())
        .expect_err("missing");
    assert!(why.contains("character.json"), "{why}");
}

#[test]
fn a_concept_drawn_from_pictures_goes_to_the_edits_route_and_names_them() {
    let dir = scratch("references");
    // Text after the signature, since the fake server reads a request as UTF-8 text.
    let encoded = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nmade");
    let reply = format!("{{\"data\": [{{\"b64_json\": \"{encoded}\"}}]}}");
    let config = settings(&dir, "https://unused.invalid/v1");
    fs::write(dir.join("pose.png"), b"not a picture").expect("pose");
    let ask = |config: &Path| {
        run(
            &dir,
            Some("sk-test-key"),
            &[
                "image",
                "--config",
                config.to_str().expect("UTF-8 path"),
                "--prompt",
                "the pose of the first image",
                "--reference",
                "pose.png",
                "--out",
                "knight.png",
            ],
        )
    };
    let why = ask(&config).expect_err("not a PNG");
    assert!(why.contains("is not a PNG"), "{why}");

    let pose = b"\x89PNG\r\n\x1a\nthe pose";
    fs::write(dir.join("pose.png"), pose).expect("pose");
    let (endpoint, received) = fake_api(200, reply);
    ask(&settings(&dir, &endpoint)).expect("image succeeds");
    let request = received.recv().expect("the server saw a request");
    assert_eq!(request.request_line, "POST /v1/images/edits HTTP/1.1");
    let kind = request.header("content-type").expect("a content type");
    let boundary = kind
        .strip_prefix("multipart/form-data; boundary=")
        .expect("a form");
    assert_eq!(request.body.matches(&format!("--{boundary}")).count(), 9);
    assert!(request
        .body
        .contains("name=\"prompt\"\r\n\r\nthe pose of the first image\r\n"));
    assert!(request
        .body
        .contains("name=\"image[]\"; filename=\"reference_0.png\""));
    assert!(request.body.contains("the pose\r\n"));

    let record = fs::read_to_string(dir.join("knight.png.origin.json")).expect("sidecar");
    let record: Value = serde_json::from_str(&record).expect("JSON");
    assert!(record["references"][0]["path"]
        .as_str()
        .is_some_and(|p| p.ends_with("pose.png")));
    assert_eq!(record["references"][0]["sha256"], sha256_hex(pose));
}
