// Writes a geometry-only `.glb`: one node, one mesh, one triangle-list primitive with `POSITION`
// (three floats) and `u32` indices, nothing else (no normals, UVs, materials or textures). This
// is what `reduce` gives: the shape the later bake puts its textures on in Blender.
//
// The triangles arrive in the game's Z-up axes, as `glb.rs` reads them, and go back to glTF's
// Y-up ones ((x, y, z) becomes (x, z, -y), undoing `glb::to_game` exactly), so the file has the
// axes and units of the one it was made from. The bytes depend only on the triangles: the JSON is
// written in a fixed key order (serde_json's `preserve_order`), the chunks are padded as glTF
// asks (the JSON with spaces, the binary with zeros), so the same mesh is the same file.

use serde_json::json;

use crate::{ArtError, Result};

/// The four-byte magic and version 2 a `.glb` starts with, and its two chunk types.
const MAGIC: &[u8; 4] = b"glTF";
const VERSION: u32 = 2;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;
/// glTF's buffer-view targets: vertex data and index data.
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
/// glTF's accessor component types.
const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;

/// A point in the game's Z-up axes, in glTF's Y-up ones.
fn to_gltf(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

/// Pads `bytes` to a multiple of four with `fill`.
fn pad(bytes: &mut Vec<u8>, fill: u8) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(fill);
    }
}

/// The `.glb` drawing `triangles` (indices into `positions`, both in the game's axes); the
/// generator string names the tool and job that wrote it.
pub fn write_geometry_glb(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    generator: &str,
) -> Result<Vec<u8>> {
    if positions.is_empty() || triangles.is_empty() {
        return Err(ArtError::new("there are no triangles to write"));
    }
    if let Some(bad) = triangles
        .iter()
        .flatten()
        .find(|&&i| i as usize >= positions.len())
    {
        return Err(ArtError::new(format!(
            "index {bad} is past the mesh's {} vertices",
            positions.len()
        )));
    }
    let gltf_positions: Vec<[f32; 3]> = positions.iter().map(|&p| to_gltf(p)).collect();
    let mut min = gltf_positions[0];
    let mut max = gltf_positions[0];
    for p in &gltf_positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let mut bin: Vec<u8> = gltf_positions
        .iter()
        .flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes()))
        .collect();
    let positions_length = bin.len();
    bin.extend(triangles.iter().flatten().flat_map(|i| i.to_le_bytes()));
    let indices_length = bin.len() - positions_length;
    let document = json!({
        "asset": { "version": "2.0", "generator": generator },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "meshes": [{
            "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1, "mode": 4 }]
        }],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": FLOAT,
                "count": gltf_positions.len(),
                "type": "VEC3",
                "min": min,
                "max": max
            },
            {
                "bufferView": 1,
                "componentType": UNSIGNED_INT,
                "count": triangles.len() * 3,
                "type": "SCALAR"
            }
        ],
        "bufferViews": [
            {
                "buffer": 0,
                "byteOffset": 0,
                "byteLength": positions_length,
                "target": ARRAY_BUFFER
            },
            {
                "buffer": 0,
                "byteOffset": positions_length,
                "byteLength": indices_length,
                "target": ELEMENT_ARRAY_BUFFER
            }
        ],
        "buffers": [{ "byteLength": bin.len() }]
    });
    let mut json_bytes = serde_json::to_vec(&document)
        .map_err(|e| ArtError::new(format!("could not write the glTF JSON: {e}")))?;
    pad(&mut json_bytes, b' ');
    pad(&mut bin, 0);
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let total = u32::try_from(total).map_err(|_| {
        ArtError::new(format!(
            "the mesh is {total} bytes, past the 4 GB a .glb can hold"
        ))
    })?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&JSON_CHUNK.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&BIN_CHUNK.to_le_bytes());
    out.extend_from_slice(&bin);
    Ok(out)
}
