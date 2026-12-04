// Re-encoding a baked item's PNG textures as JPEG map by map (`glb_jpeg.rs`): each image comes out
// a JPEG the game's own decoder reads at its size, the normal map with every channel at full
// resolution when its settings say 4:4:4 and the colour at half when they say 4:2:0, the mesh's
// bytes untouched (a view after the images moved with them), the same bytes twice, settings out
// of range refused naming the map, and a file with another buffer or a view past its chunk
// refused.

use serde_json::json;

use gfg_art::glb_jpeg::{reencode_textures, JpegSettings, TextureEncoding};

fn png(side: u32, seed: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = (0..side * side * 3)
        .map(|k| (k as u8).wrapping_mul(seed).wrapping_add(k as u8 / 7))
        .collect();
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&pixels).expect("pixels");
    drop(writer);
    out
}

/// The mesh data after the images, in view 4: an odd length, so the views after a shrunken
/// image must be moved and padded.
fn tail() -> Vec<u8> {
    (0..37u8).map(|b| b.wrapping_mul(7)).collect()
}

/// A glb with a little mesh data in view 0, the three maps as PNGs in views 1 to 3 and more mesh
/// data in view 4, its JSON passed through `edit` first.
fn glb_with(edit: impl FnOnce(&mut serde_json::Value)) -> (Vec<u8>, Vec<u8>) {
    let mesh: Vec<u8> = (0..60u8).collect();
    let mut bin = mesh.clone();
    let mut views = vec![json!({"buffer": 0, "byteOffset": 0, "byteLength": mesh.len()})];
    let mut images = Vec::new();
    for (k, map) in ["item_colour", "item_normal", "item_orm"]
        .iter()
        .enumerate()
    {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let image = png(32, k as u8 + 3);
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": image.len()}));
        images.push(json!({"name": map, "bufferView": k + 1, "mimeType": "image/png"}));
        bin.extend(image);
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": tail().len()}));
    bin.extend(tail());
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut doc = json!({"asset": {"version": "2.0"}, "buffers": [{"byteLength": bin.len()}],
                         "bufferViews": views, "images": images});
    edit(&mut doc);
    let mut text = doc.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    (out, mesh)
}

fn baked_glb() -> (Vec<u8>, Vec<u8>) {
    glb_with(|_| {})
}

fn settings(quality: u8, sampling: &str) -> JpegSettings {
    JpegSettings {
        quality,
        sampling: sampling.to_string(),
    }
}

fn encoding() -> TextureEncoding {
    TextureEncoding {
        colour: settings(88, "4:2:0"),
        normal: settings(90, "4:4:4"),
        orm: settings(85, "4:4:4"),
    }
}

/// The luma component's horizontal and vertical sampling factors in a baseline JPEG's frame
/// header: 1x1 when every channel is kept whole, 2x2 when colour is at half resolution.
fn luma_sampling(jpeg: &[u8]) -> u8 {
    let at = jpeg
        .windows(2)
        .position(|w| w == [0xFF, 0xC0])
        .expect("a baseline frame header");
    // marker, length (2), precision, height (2), width (2), count, then id and sampling.
    jpeg[at + 11]
}

#[test]
fn each_map_becomes_a_jpeg_with_its_own_sampling_and_the_mesh_is_untouched() {
    let (glb, mesh) = baked_glb();
    let out = reencode_textures(&glb, "item.glb", &encoding()).expect("re-encoded");
    assert_eq!(
        out,
        reencode_textures(&glb, "item.glb", &encoding()).expect("again")
    );
    let gltf = gltf::Gltf::from_slice(&out).expect("a glb the reader takes");
    let blob = gltf.blob.as_deref().expect("its binary chunk");
    let view = gltf.views().next().expect("the mesh's view");
    assert_eq!(
        &blob[view.offset()..view.offset() + view.length()],
        &mesh[..]
    );
    // The view after the images moved as they shrank, starts on a 4-byte boundary and still
    // holds its bytes.
    let old = gltf::Gltf::from_slice(&glb).expect("the PNG glb");
    let old_offset = old.views().nth(4).expect("its last view").offset();
    let last = gltf.views().nth(4).expect("the last view");
    assert_eq!(last.offset() % 4, 0, "a view starts on a 4-byte boundary");
    assert_ne!(last.offset(), old_offset, "the last view did not move");
    assert_eq!(
        &blob[last.offset()..last.offset() + last.length()],
        &tail()[..]
    );
    for image in gltf.images() {
        let name = image.name().expect("named").to_string();
        let gltf::image::Source::View { view, mime_type } = image.source() else {
            panic!("{name} is outside the file");
        };
        assert_eq!(mime_type, "image/jpeg", "{name}");
        let jpeg = &blob[view.offset()..view.offset() + view.length()];
        let decoded = gfg_scene::decode_jpeg(jpeg).expect("the game's decoder reads it");
        assert_eq!((decoded.width, decoded.height), (32, 32), "{name}");
        let want = if name.ends_with("_colour") {
            0x22
        } else {
            0x11
        };
        assert_eq!(luma_sampling(jpeg), want, "{name}");
    }
}

#[test]
fn settings_out_of_range_are_refused_naming_the_map() {
    let mut bad = encoding();
    bad.normal = settings(90, "4:2:2");
    assert!(bad
        .problem()
        .expect("refused")
        .contains("normal sampling `4:2:2`"));
    let mut bad = encoding();
    bad.orm = settings(0, "4:4:4");
    assert!(bad.problem().expect("refused").contains("orm quality 0"));
    assert_eq!(encoding().problem(), None);
}

#[test]
fn a_glb_with_another_buffer_or_a_view_past_its_chunk_is_refused() {
    let (two, _) = glb_with(|doc| {
        doc["buffers"]
            .as_array_mut()
            .expect("buffers")
            .push(json!({"byteLength": 4, "uri": "more.bin"}));
    });
    let error = reencode_textures(&two, "item.glb", &encoding()).expect_err("two buffers");
    assert!(error.to_string().contains("2 buffers"), "{error}");
    let (elsewhere, _) = glb_with(|doc| doc["bufferViews"][4]["buffer"] = json!(1));
    let error = reencode_textures(&elsewhere, "item.glb", &encoding()).expect_err("buffer 1");
    assert!(error.to_string().contains("buffer view 4"), "{error}");
    let (past, _) = glb_with(|doc| doc["bufferViews"][4]["byteOffset"] = json!(u64::MAX - 2));
    let error = reencode_textures(&past, "item.glb", &encoding()).expect_err("past the end");
    assert!(
        error.to_string().contains("past the binary chunk"),
        "{error}"
    );
}
