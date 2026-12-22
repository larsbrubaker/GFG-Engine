// The usage text `gfg-art --help` prints: the documentation of the engine's art commands, one
// paragraph per command, kept true with the code each runs (cli.rs dispatches; each job's file
// holds how it works). A game's own art tool that runs these commands too joins their
// paragraphs into its own help (`art_commands_help!`).

/// The engine's commands' paragraphs as a string literal, so `HELP`, and a game's art tool that
/// runs these commands, can join them into its own help with `concat!`.
#[macro_export]
macro_rules! art_commands_help {
    () => {
        "\
  image --prompt <text> --out <path.png> [--size WxH] [--quality low|medium|high|auto]
        [--transparent] [--model <id>] [--reference <path.png>]...
      Generates one image with the OpenAI Images API and writes it as a PNG, with
      <path.png>.origin.json beside it (format, kind, model, prompt, size, quality,
      background, sha256, bytes, license). Each --reference (at most 16 PNGs) is a picture the
      image is drawn from, in the order the prompt speaks of them (a pose to stand in, a
      portrait to match), sent with the prompt and named in the record with its sha256. Prints the path, its bytes and its sha256.
  models
      Lists the model ids the key can use whose id says `image`, then the count of all ids.
  reduce --in <full.glb> --out <small.glb> --triangles <N> [--tolerance <percent>]
         [--config <path>]
      Brings a generated item's full-detail model down to N triangles with solidmesh's
      quadric reducer, as a geometry-only .glb (positions and triangles, no textures; the
      bake textures it) in the input's own axes and units. Every mesh of the input's scene is
      read with its node's transform applied, and corners at exactly equal positions are
      welded (a generated model splits them along its UV seams). An input that is then not
      closed and manifold is refused, naming its open and non-manifold edges. The reduced mesh
      must be closed, manifold and in as many shells as the input, and stray from the original
      surface by at most --tolerance percent of the original's largest bounding-box side
      (default: the settings' reduce.tolerance), measured both ways from each surface's
      vertices and triangle centres to the other surface; a refusal names the measured value.
      Nothing is written unless every check passed; the same input and N give the same bytes.
      Prints the input's triangles, welded vertices, dropped degenerate triangles, edges and
      shells, the output's, the deviation (the largest, and each way's largest and 99th
      percentile), the file's path, bytes and sha256, and the seconds the run took.
  meshy generate --item <id> [--resume] [--config <path>] [--env-file <path>]
      Asks Meshy for the item its recipe describes, art/generated/meshy/<id>/recipe.json
      (format; a prompt of at most 800 characters, or a concept: one to four PNG paths from
      the root under art/, the front first, with a texture_prompt and an optional
      image_enhancement, false unless set; never both; an optional texture_prompt of at most
      800, ai_model, longest_side_m, triangles, texture_px 512 or 1024, an optional front and
      reduce tolerance; a field left out takes the settings' meshy or reduce value). From a
      prompt, text-to-3D at meshy.endpoint: a preview task (the mesh), then a refine task on
      it with PBR textures. From a concept, at meshy.image_endpoint: one image-to-3d task (one
      picture) or multi-image-to-3d task (two to four), each picture (at least 32 pixels a
      side, at most 20 MB, or refused before anything is asked) sent as a PNG data URI,
      textured with PBR maps in the same task. Each task is waited on (a line as its status or
      percent changes; a FAILED or CANCELED task stops the run with Meshy's reason), then its
      .glb is downloaded to original.glb beside the recipe, which git ignores. Each task id goes
      into the recipe's generation the moment Meshy gives it (a concept's with its kind, the
      route), with the sha256 of the prompts and of each picture asked, and at the end when
      the last task finished and the original's sha256 and bytes. A recipe that already
      records a generation is refused unless --resume, which refuses a recipe whose prompts or
      pictures changed since, and asks for no task the recipe names: it waits on the one it
      has and carries on, and downloads a missing original again while Meshy keeps the task
      (three days), refusing one whose sha256 is not the recorded one. Prints the original's
      path, bytes and sha256. A recipe's optional retexture ({\"prompt\": at most 800
      characters, \"ai_model\": meshy-6-lite, meshy-6, meshy-7, meshy-n1 or latest}) is the
      stage after the generation: once the original is here at its recorded sha256, one
      retexture task at meshy.image_endpoint paints that same mesh again from the prompt (the
      original sent as a data URI, refused over Meshy's 100 MB; its UVs kept; PBR maps), its id
      recorded at once in generation.retexture with the prompt's and the original's sha256; its
      .glb is downloaded to retextured.glb beside the original (never overwritten; git ignores
      both) and recorded only when its surface lies within 0.1 mm of the original's, both
      scaled as the bake scales them (the longest extent along their principal axes to
      longest_side_m) and centred, else refused naming the distance (the fit was measured on
      the original's mesh); a compressed mesh (Draco, meshopt) or a position that is not a
      number is refused. A resume asks for no retexture the recipe records, does nothing when
      retextured.glb is here at its sha256, and refuses a retexture prompt or model changed
      since its task; a FAILED retexture says to take generation.retexture out, keeping the
      generation. A creation whose reply was lost, answered with a server error or with no task
      id says Meshy may have made the task: look in its task list before running again; a task
      made but not recorded prints its whole record to put into the recipe by hand.
  meshy adopt --item <id> --original <model.glb> --tasks <task.json>
      Takes a text generation's original made earlier into the item's recipe without paying
      again (a concept recipe is refused: generate --resume finishes its task): copies the
      .glb to art/generated/meshy/<id>/original.glb and records its sha256 and bytes, and the
      preview and refine task ids, from the task file (`preview`, `refine`, `prompt`,
      `ai_model`, and the refine task under `task`, whose finished_at is recorded). Refuses a
      task file without those ids, one made from another prompt or model than the recipe's, a
      recipe that already records other tasks, and a file that is not a .glb.
  meshy bake --item <id> [--body <body>] --out <path.glb> [--config <path>]
      Makes the item's game mesh from its original (or, for a recipe asking for a retexture,
      from retextured.glb, refusing one not made yet and naming generate --resume): refuses a
      recipe that records no original, a machine without that model, one whose sha256 is not
      the recipe's, and a bake (or
      check) script that reads a raw scan or a declared file under a licence not ours (a
      Meshy item's bake reads only our own files). Reduces it as `reduce` does (the recipe's
      triangles, its tolerance or the settings' reduce.tolerance),
      then runs its bake_meshy.py (crates/gfg-art/blender/) in the pinned Blender, staged in a folder beside --out and moved into place with its record only
      when every check passed: both scaled so the original's longest extent along its own principal axes is
      longest_side_m (an item Meshy delivers lying diagonally keeps its real length) and
      centred on the origin, the reduced mesh unwrapped and given the original's base colour, normal and
      occlusion/roughness/metal baked at texture_px (the recipe's or meshy.texture_px), written
      with tangents and PNG textures, each then re-encoded as JPEG with its map's quality and
      chroma subsampling (meshy.textures: colour, normal, orm). Refuses a recipe whose prompt
      or concept pictures are not the ones that made its original. A result over meshy.budget_bytes is refused,
      naming each texture's bytes and the mesh's. The record <out>.origin.json
      lists the script, its modules, the recipe and the original with their sha256, the
      reduction (triangles, tolerance, deviation), the texture side and JPEG settings, and the
      source origin (generated by Meshy text-to-3D: model, task ids, prompt; or by Meshy
      image-to-3D or multi-image-to-3D: model, task id, each concept picture with its sha256,
      the pictures also among the inputs; with the texture prompt; and a retexture's task,
      prompt and model, the repainted model the input in the original's place), licence
      LicenseRef-Ours-Meshy. With --body, the item is placed on that body as the recipe's
      `fit` says (meshy_fit.rs) by the game's own art/blender/bake_meshy.<body>.py, which names the
      body's glb, and --out must be named gear_<id>.<body>.glb; refused before Blender runs without
      a fit, that script or that name. Prints the reduction's lines, each texture's bytes, the mesh's,
      the total, the file's bytes and sha256 and the record's path.
      A recipe with a `character` ({\"body\": a body's id, with an optional depth_m, shin_m and
      regions, the parts a worn piece hides)
      is a whole figure drawn in an A pose, longest_side_m its height: Meshy is asked to build
      it in that pose, and the bake runs bake_character.py instead, which skins the reduced
      mesh to that body's skeleton (assets/meshes/body_<body>.glb, which must be ours and is
      among the record's inputs), brings it to its rest and writes it with the body's nodes,
      skin and clips. --out must then be named body_<id>.glb, --body is refused, texture_px may
      be 2048, and the default side and the budget are art/character.json's.
  meshy check --item <id> --baked <path.glb> [--out <path.png>] [--config <path>]
      Renders the baked mesh (left, or below for a wide item) beside the model it was baked
      from (its original or retextured.glb), both turned
      so the recipe's `front` (an axis: +x, -x, +y, -y, +z or -z) faces the camera
      (check_meshy.py beside bake_meshy.py, lit as check_gear.py lights gear) into --out (default
      art/generated/checks/meshy_<id>.blender.png), with its record, staged the same way. The
      baked file must be inside the checkout (art/blender/baked/meshy/<id>.glb, which git
      ignores), since the record names it by its path there; one outside is refused.
"
    };
}

/// The usage text `gfg-art --help` prints.
pub const HELP: &str = concat!(
    "\
gfg-art: make art on demand for a Great Friends game (a native developer tool, never part of a
game or its browser build)

USAGE
  cargo run --manifest-path <GFG-Engine>/Cargo.toml -p gfg-art -- <command> [flags]
  (run in the game's checkout: its root holds art/bridge.json, and its .env or --env-file the keys)

COMMANDS
",
    art_commands_help!(),
    "
FLAGS
  --config <path>     the bridge settings (default: art/bridge.json at the checkout's root):
                      the image model, the endpoint, the default size and quality, the pinned
                      Blender version, the reduce tolerance and Meshy's settings
  --endpoint <url>    image and models: the API's base URL, overriding the settings' `endpoint`;
                      https://, or http:// only to 127.0.0.1, ::1 or localhost
  --env-file <path>   image, models and meshy generate: the .env to read the key from when
                      its variable is unset (default: .env at the checkout's root)

ENVIRONMENT
  OPEN_AI_API_KEY     the OpenAI key; never printed
  MESHY_API_KEY       the Meshy key (meshy generate); never printed
  BLENDER             the Blender executable (default: the platform's usual install, then
                      `blender` on PATH)
"
);

/// One paragraph per engine command, as `HELP` lists them: a game's art tool that runs these
/// commands prints this in its own help.
pub const COMMANDS: &str = art_commands_help!();
