// Re-encoding a baked item's textures as JPEG with settings per map (`meshy_bake.rs` calls it on
// the `.glb` Blender wrote, whose textures are PNG): each image is named for its map by its
// suffix (`_colour`, `_normal`, `_orm`, as `art/blender/bake_detail.py` names them), decoded,
// and encoded with that map's quality and chroma subsampling from `art/bridge.json`'s
// `meshy.textures` (`config.rs`). Blender's writer always halves colour resolution (4:2:0), which
// blurs a normal map's X and Z apart from its Y and lets the packed occlusion, roughness and metal
// bleed into one another; jpeg-encoder (pure Rust) can keep every channel whole (4:4:4).
//
// The file is rebuilt, never patched: every buffer view is laid out again in index order, each
// starting on a 4-byte boundary, with the images' new bytes in place of the old, the views'
// offsets and lengths and the buffer's length rewritten, and each image's `mimeType` set to
// `image/jpeg`. The JSON keeps the file's own key order (the workspace builds serde_json with
// `preserve_order`), so the same file and settings give the same bytes. Accessors point into
// their views by offsets within the view, which do not change. A file with more than one buffer,
// or a view on any buffer but the binary chunk, is refused rather than rebuilt wrongly.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ArtError, Result};

/// How one map is encoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JpegSettings {
    /// 1 to 100.
    pub quality: u8,
    /// `4:4:4` (every channel at full resolution) or `4:2:0` (colour at half).
    pub sampling: String,
}

/// How each of a baked item's three maps is encoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureEncoding {
    pub colour: JpegSettings,
    pub normal: JpegSettings,
    pub orm: JpegSettings,
}

impl JpegSettings {
    fn problem(&self) -> Option<String> {
        if !(1..=100).contains(&self.quality) {
            return Some(format!("quality {} must be from 1 to 100", self.quality));
        }
        (!["4:4:4", "4:2:0"].contains(&self.sampling.as_str()))
            .then(|| format!("sampling `{}` must be 4:4:4 or 4:2:0", self.sampling))
    }

    fn sampling_factor(&self) -> jpeg_encoder::SamplingFactor {
        if self.sampling == "4:4:4" {
            jpeg_encoder::SamplingFactor::R_4_4_4
        } else {
            jpeg_encoder::SamplingFactor::R_4_2_0
        }
    }
}

impl TextureEncoding {
    /// What makes the settings unusable, if anything, naming the map.
    pub fn problem(&self) -> Option<String> {
        [
            ("colour", &self.colour),
            ("normal", &self.normal),
            ("orm", &self.orm),
        ]
        .into_iter()
        .find_map(|(map, settings)| settings.problem().map(|why| format!("{map} {why}")))
    }

    /// The settings of the image named `name`, by its suffix.
    fn for_image(&self, name: &str) -> Option<&JpegSettings> {
        if name.ends_with("_colour") {
            Some(&self.colour)
        } else if name.ends_with("_normal") {
            Some(&self.normal)
        } else if name.ends_with("_orm") {
            Some(&self.orm)
        } else {
            None
        }
    }
}

/// Encodes the 8-bit RGB `pixels`, `width` by `height`, as a JPEG with `settings`.
pub fn encode_rgb(
    pixels: &[u8],
    width: u16,
    height: u16,
    settings: &JpegSettings,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, settings.quality);
    encoder.set_sampling_factor(settings.sampling_factor());
    encoder
        .encode(pixels, width, height, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| ArtError::new(format!("could not encode a JPEG: {e}")))?;
    Ok(out)
}

/// The 8-bit RGB pixels of the PNG `bytes`, and its width and height.
pub fn decode_png_rgb(bytes: &[u8], what: &str) -> Result<(Vec<u8>, u16, u16)> {
    let fail = |e: String| ArtError::new(format!("{what} is not a PNG this tool reads: {e}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|e| fail(e.to_string()))?;
    let channels = info.color_type.samples();
    let rgb: Vec<u8> = buffer[..info.buffer_size()]
        .chunks(channels)
        .flat_map(|p| match channels {
            1 | 2 => [p[0], p[0], p[0]],
            _ => [p[0], p[1], p[2]],
        })
        .collect();
    let side = |v: u32| u16::try_from(v).map_err(|_| fail(format!("{v} pixels is too wide")));
    Ok((rgb, side(info.width)?, side(info.height)?))
}

/// The JSON and binary chunks of a `.glb`.
fn chunks<'a>(bytes: &'a [u8], name: &str) -> Result<(Value, &'a [u8])> {
    let fail = |why: &str| ArtError::new(format!("{name} is not a .glb this tool rewrites: {why}"));
    let word = |at: usize| -> Result<usize> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| fail("it ends early"))
    };
    if bytes.get(0..4) != Some(b"glTF") {
        return Err(fail("no glTF header"));
    }
    let json_len = word(12)?;
    if bytes.get(16..20) != Some(b"JSON") {
        return Err(fail("its first chunk is not JSON"));
    }
    let json = bytes
        .get(20..20 + json_len)
        .ok_or_else(|| fail("its JSON ends early"))?;
    let bin_at = 20 + json_len;
    let bin_len = word(bin_at)?;
    if bytes.get(bin_at + 4..bin_at + 8) != Some(b"BIN\0") {
        return Err(fail("its second chunk is not binary"));
    }
    let bin = bytes
        .get(bin_at + 8..bin_at + 8 + bin_len)
        .ok_or_else(|| fail("its binary chunk ends early"))?;
    let doc = serde_json::from_slice(json).map_err(|e| fail(&e.to_string()))?;
    Ok((doc, bin))
}

fn pad(bytes: &mut Vec<u8>, with: u8) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(with);
    }
}

/// The `.glb` in `bytes` (`name` names it in errors) with every image, PNG as Blender wrote it,
/// re-encoded as JPEG with its map's settings in `encoding`.
pub fn reencode_textures(bytes: &[u8], name: &str, encoding: &TextureEncoding) -> Result<Vec<u8>> {
    let fail = |why: String| ArtError::new(format!("{name}: {why}"));
    let (mut doc, bin) = chunks(bytes, name)?;
    let buffers = doc["buffers"].as_array().map_or(0, Vec::len);
    if buffers != 1 {
        return Err(fail(format!(
            "it has {buffers} buffers: a baked item keeps everything in its one binary chunk"
        )));
    }
    let views = doc["bufferViews"].as_array().cloned().unwrap_or_default();
    if let Some(k) = views
        .iter()
        .position(|v| v["buffer"].as_u64().unwrap_or(0) != 0)
    {
        return Err(fail(format!(
            "buffer view {k} lies in another buffer than the binary chunk"
        )));
    }
    let slice = |index: usize| -> Result<&[u8]> {
        let view = views
            .get(index)
            .ok_or_else(|| fail(format!("no buffer view {index}")))?;
        let at = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = view["byteLength"].as_u64().unwrap_or(0) as usize;
        let past = || fail(format!("buffer view {index} lies past the binary chunk"));
        let end = at.checked_add(len).ok_or_else(past)?;
        bin.get(at..end).ok_or_else(past)
    };
    let mut replaced: Vec<Option<Vec<u8>>> = vec![None; views.len()];
    let images = doc["images"].as_array().cloned().unwrap_or_default();
    for (k, image) in images.iter().enumerate() {
        let label = image["name"].as_str().unwrap_or("").to_string();
        let settings = encoding.for_image(&label).ok_or_else(|| {
            fail(format!(
                "image {k} is named `{label}`, which is not a _colour, _normal or _orm map"
            ))
        })?;
        let view = image["bufferView"]
            .as_u64()
            .ok_or_else(|| fail(format!("image {label} is not inside the file")))?
            as usize;
        let (rgb, width, height) = decode_png_rgb(slice(view)?, &format!("{name}'s {label}"))?;
        replaced[view] = Some(encode_rgb(&rgb, width, height, settings)?);
        doc["images"][k]["mimeType"] = Value::from("image/jpeg");
    }
    let mut new_bin = Vec::new();
    for (index, data) in replaced.iter().enumerate() {
        pad(&mut new_bin, 0);
        let data = match data {
            Some(data) => data.as_slice(),
            None => slice(index)?,
        };
        doc["bufferViews"][index]["byteOffset"] = Value::from(new_bin.len());
        doc["bufferViews"][index]["byteLength"] = Value::from(data.len());
        new_bin.extend_from_slice(data);
    }
    pad(&mut new_bin, 0);
    doc["buffers"][0]["byteLength"] = Value::from(new_bin.len());
    let mut json = serde_json::to_vec(&doc).map_err(|e| fail(format!("could not write: {e}")))?;
    pad(&mut json, b' ');
    let total = 12 + 8 + json.len() + 8 + new_bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(new_bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&new_bin);
    Ok(out)
}
