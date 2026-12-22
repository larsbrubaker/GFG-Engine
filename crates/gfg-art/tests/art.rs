// Test area: the art bridge as a developer drives it, command line in, files and printed lines
// out, against a fake API on 127.0.0.1: images and keys, the stage a bake commits through,
// the reducer, the JPEG re-encoding of a baked model's maps, and a generated character's recipe. A game's own art tool runs the
// Meshy and Blender commands against its own art, and tests them there.

#[path = "art/support.rs"]
mod support;

#[path = "art/glb_jpeg_tests.rs"]
mod glb_jpeg_tests;
#[path = "art/image_tests.rs"]
mod image_tests;
#[path = "art/key_tests.rs"]
mod key_tests;
#[path = "art/meshy_character_tests.rs"]
mod meshy_character_tests;
#[path = "art/reduce_tests.rs"]
mod reduce_tests;
#[path = "art/safety_tests.rs"]
mod safety_tests;
#[path = "art/stage_tests.rs"]
mod stage_tests;
