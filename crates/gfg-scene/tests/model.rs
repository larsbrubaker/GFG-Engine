//! Models without a GPU: glb files built here, byte by byte (`Builder`), are read into the
//! scene's axes with their tangents, materials and decoded pictures; damaged or unsupported files
//! are refused in words, never a panic; a primitive too big for 16-bit indices is split into
//! pieces that draw the same triangles; mip chains halve and average colour in light; and a
//! scene places models beside shapes. `fixtures/solid_8x8.jpg` is an 8 by 8 JPEG of one colour
//! (sRGB 200, 100, 50), made with macOS `sips` from a PNG, the one picture here no Rust encoder
//! in the build could write.

use gfg_scene::mesh_prep::{compute_tangents, split_for_u16, MAX_PIECE_VERTICES};
use gfg_scene::{
    decode_jpeg, decode_png, Drawn, Instance, Model, ModelId, ModelVertex, SceneRenderer, Shape,
    Texture,
};
use glam::{Mat4, Vec3};
use serde_json::{json, Value};

const JPEG: &[u8] = include_bytes!("fixtures/solid_8x8.jpg");

/// A PNG of `width` by `height` pixels, each `rgba`.
fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("a PNG header");
        let pixels: Vec<u8> = (0..width * height).flat_map(|_| rgba).collect();
        writer.write_image_data(&pixels).expect("PNG pixels");
    }
    out
}

/// Builds a glb: binary data appended into one buffer, its views and accessors and images
/// listed, then the JSON a test writes around them.
#[derive(Default)]
struct Builder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    images: Vec<Value>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8]) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views
            .push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn floats(&mut self, items: &[f32], kind: &str, count: usize) -> usize {
        let view = self.view(bytemuck_f32(items));
        let mut accessor =
            json!({"bufferView": view, "componentType": 5126, "count": count, "type": kind});
        if kind == "VEC3" {
            let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in items.chunks(3) {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
            accessor["min"] = json!(min);
            accessor["max"] = json!(max);
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn indices_u16(&mut self, items: &[u16]) -> usize {
        let bytes: Vec<u8> = items.iter().flat_map(|i| i.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessors.push(json!({"bufferView": view, "componentType": 5123, "count": items.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }

    fn indices_u32(&mut self, items: &[u32]) -> usize {
        let bytes: Vec<u8> = items.iter().flat_map(|i| i.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": items.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }

    fn image(&mut self, bytes: &[u8], mime: &str) -> usize {
        let view = self.view(bytes);
        self.images
            .push(json!({"bufferView": view, "mimeType": mime}));
        self.images.len() - 1
    }

    /// The glb of `json` (its buffers, views, accessors and images filled in here).
    fn glb(mut self, mut json: Value) -> Vec<u8> {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        json["asset"] = json!({"version": "2.0"});
        json["buffers"] = json!([{"byteLength": self.bin.len()}]);
        json["bufferViews"] = Value::Array(self.views);
        json["accessors"] = Value::Array(self.accessors);
        if !self.images.is_empty() {
            json["images"] = Value::Array(self.images);
        }
        let mut text = serde_json::to_vec(&json).expect("JSON");
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + 8 + self.bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&text);
        out.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&self.bin);
        out
    }
}

fn bytemuck_f32(items: &[f32]) -> &[u8] {
    bytemuck::cast_slice(items)
}

/// A unit quad in glTF's XY plane facing +Z (glTF), its texture upright: positions, normals,
/// coordinates and indices as accessors, in that order.
fn quad(b: &mut Builder) -> (usize, usize, usize, usize) {
    let positions = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
    let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
    let uvs = [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    let p = b.floats(&positions, "VEC3", 4);
    let n = b.floats(&normals, "VEC3", 4);
    let t = b.floats(&uvs, "VEC2", 4);
    let i = b.indices_u16(&[0, 1, 2, 0, 2, 3]);
    (p, n, t, i)
}

/// A one-node, one-mesh document of one primitive with `attributes`, `indices` and `material`.
fn document(attributes: Value, indices: Option<usize>, materials: Value) -> Value {
    let mut primitive = json!({"attributes": attributes, "material": 0});
    if let Some(i) = indices {
        primitive["indices"] = json!(i);
    }
    json!({
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"name": "quad", "primitives": [primitive]}],
        "materials": materials,
    })
}

/// The quad with every texture a generated model has: JPEG base colour, PNG normal map, one PNG
/// ORM wired as both occlusion and metallic-roughness, PNG emissive.
fn textured_quad() -> Vec<u8> {
    let mut b = Builder::default();
    let (p, n, t, i) = quad(&mut b);
    let base = b.image(JPEG, "image/jpeg");
    let normal = b.image(&png(4, 4, [128, 128, 255, 255]), "image/png");
    let orm = b.image(&png(2, 2, [255, 128, 0, 255]), "image/png");
    let glow = b.image(&png(2, 2, [0, 255, 255, 255]), "image/png");
    let mut json = document(
        json!({"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}),
        Some(i),
        json!([{
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.5, 1.0, 1.0],
                "baseColorTexture": {"index": 0},
                "metallicRoughnessTexture": {"index": 2},
                "roughnessFactor": 0.8,
                "metallicFactor": 0.25
            },
            "normalTexture": {"index": 1, "scale": 0.5},
            "occlusionTexture": {"index": 2, "strength": 0.75},
            "emissiveTexture": {"index": 3},
            "emissiveFactor": [0.0, 1.0, 1.0],
            "extensions": {"KHR_materials_emissive_strength": {"emissiveStrength": 4.0}}
        }]),
    );
    json["extensionsUsed"] = json!(["KHR_materials_emissive_strength"]);
    json["textures"] =
        json!([{"source": base}, {"source": normal}, {"source": orm}, {"source": glow}]);
    b.glb(json)
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5)
}

#[test]
fn a_textured_quad_reads_into_the_scene_axes_with_its_material() {
    let model = Model::from_glb(&textured_quad()).expect("the quad reads");
    assert_eq!(model.parts.len(), 1);
    let part = &model.parts[0];
    assert_eq!(part.indices, vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(model.triangle_count(), 2);
    // glTF (x, y, z) is the scene's (x, -z, y): glTF's +Y up is the scene's +Z.
    assert!(close(part.vertices[2].position, [1.0, 0.0, 1.0]));
    // Facing glTF +Z (toward the viewer, south of a model facing north) is the scene's -Y.
    assert!(close(part.vertices[0].normal, [0.0, -1.0, 0.0]));
    // The tangent runs along increasing u (+X), right-handed.
    for v in &part.vertices {
        assert!(close(
            [v.tangent[0], v.tangent[1], v.tangent[2]],
            [1.0, 0.0, 0.0]
        ));
        assert_eq!(v.tangent[3], 1.0);
    }
    let (least, most) = model.bounds();
    assert!(close(least.to_array(), [0.0, 0.0, 0.0]) && close(most.to_array(), [1.0, 0.0, 1.0]));

    let m = &part.material;
    assert_eq!(m.base_color, [1.0, 0.5, 1.0, 1.0]);
    assert_eq!((m.roughness, m.metallic), (0.8, 0.25));
    assert_eq!((m.normal_scale, m.occlusion_strength), (0.5, 0.75));
    assert_eq!(m.emissive, [0.0, 4.0, 4.0], "the strength is folded in");
    // One image wired as both occlusion and metallic-roughness is used as it is.
    assert_eq!(model.textures.len(), 4);
    let base = &model.textures[m.base_color_texture.expect("a base colour texture")];
    assert_eq!((base.width, base.height), (8, 8));
    let px = &base.rgba[..4];
    let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
    assert!(
        near(px[0], 200) && near(px[1], 100) && near(px[2], 50) && px[3] == 255,
        "the JPEG's colour: {px:?}"
    );
    let orm = &model.textures[m.orm_texture.expect("an ORM texture")];
    assert_eq!(&orm.rgba[..4], &[255, 128, 0, 255]);
    assert!(m.normal_texture.is_some() && m.emissive_texture.is_some());
}

#[test]
fn thirty_two_bit_indices_node_transforms_and_mirrors_read() {
    let mut b = Builder::default();
    let (p, n, _, _) = quad(&mut b);
    let i = b.indices_u32(&[0, 1, 2, 0, 2, 3]);
    let mut json = document(json!({"POSITION": p, "NORMAL": n}), Some(i), json!([{}]));
    // A parent moved 10 along glTF X and a child mirrored in X.
    json["scenes"] = json!([{"nodes": [1]}]);
    json["nodes"] = json!([{"mesh": 0, "scale": [-1.0, 1.0, 1.0]}, {"children": [0], "translation": [10.0, 0.0, 0.0]}]);
    let model = Model::from_glb(&b.glb(json)).expect("reads");
    let part = &model.parts[0];
    assert!(close(part.vertices[1].position, [9.0, 0.0, 0.0]));
    // Mirrored, the winding is put back so outside stays outside.
    assert_eq!(part.indices, vec![0, 2, 1, 0, 3, 2]);
    // No texture and no coordinates: glTF's default material.
    assert_eq!(part.material.base_color, [1.0; 4]);
    assert_eq!(part.material.base_color_texture, None);
}

#[test]
fn separate_occlusion_and_metallic_roughness_pictures_pack_into_one() {
    let mut b = Builder::default();
    let (p, n, t, i) = quad(&mut b);
    let occlusion = b.image(&png(2, 2, [90, 0, 0, 255]), "image/png");
    let rm = b.image(&png(2, 2, [0, 40, 70, 255]), "image/png");
    let mut json = document(
        json!({"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}),
        Some(i),
        json!([{
            "pbrMetallicRoughness": {"metallicRoughnessTexture": {"index": 1}},
            "occlusionTexture": {"index": 0}
        }]),
    );
    json["textures"] = json!([{"source": occlusion}, {"source": rm}]);
    let model = Model::from_glb(&b.glb(json)).expect("reads");
    let orm = &model.textures[model.parts[0].material.orm_texture.expect("an ORM")];
    assert_eq!(&orm.rgba[..4], &[90, 40, 70, 255]);
}

fn refusal(bytes: &[u8]) -> String {
    match Model::from_glb(bytes) {
        Ok(_) => panic!("the file was read"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn what_is_not_a_glb_is_refused() {
    assert!(refusal(b"not a model at all").contains("not a glb"));
    assert!(refusal(&[]).contains("not a glb"));
}

#[test]
fn a_primitive_without_normals_or_positions_is_refused() {
    let mut b = Builder::default();
    let (p, _, _, i) = quad(&mut b);
    let why = refusal(&b.glb(document(json!({"POSITION": p}), Some(i), json!([{}]))));
    assert!(why.contains("no normals"), "{why}");

    let mut b = Builder::default();
    let (_, n, _, i) = quad(&mut b);
    let why = refusal(&b.glb(document(json!({"NORMAL": n}), Some(i), json!([{}]))));
    assert!(
        why.contains("POSITION") || why.contains("positions"),
        "{why}"
    );
}

#[test]
fn textures_without_coordinates_are_refused() {
    let mut b = Builder::default();
    let (p, n, _, i) = quad(&mut b);
    let image = b.image(&png(1, 1, [255; 4]), "image/png");
    let mut json = document(
        json!({"POSITION": p, "NORMAL": n}),
        Some(i),
        json!([{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]),
    );
    json["textures"] = json!([{"source": image}]);
    let why = refusal(&b.glb(json));
    assert!(why.contains("TEXCOORD_0"), "{why}");
}

/// The quad with its base colour from `bytes` said to be `mime`.
fn with_picture(bytes: &[u8], mime: &str) -> Vec<u8> {
    let mut b = Builder::default();
    let (p, n, t, i) = quad(&mut b);
    let image = b.image(bytes, mime);
    let mut json = document(
        json!({"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}),
        Some(i),
        json!([{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]),
    );
    json["textures"] = json!([{"source": image}]);
    b.glb(json)
}

#[test]
fn a_bad_texture_is_refused() {
    let why = refusal(&with_picture(b"garbage, not a picture", "image/png"));
    assert!(why.contains("image 0") && why.contains("PNG"), "{why}");
    let why = refusal(&with_picture(b"garbage, not a picture", "image/jpeg"));
    assert!(why.contains("image 0") && why.contains("JPEG"), "{why}");
    let why = refusal(&with_picture(&png(1, 1, [0; 4]), "image/gif"));
    assert!(why.contains("image/gif"), "{why}");
    let why = refusal(&with_picture(&png(4096, 1, [0; 4]), "image/png"));
    assert!(why.contains("2048"), "{why}");
}

#[test]
fn broken_triangles_and_unread_features_are_refused() {
    // An index past the vertices.
    let mut b = Builder::default();
    let (p, n, _, _) = quad(&mut b);
    let i = b.indices_u16(&[0, 1, 9]);
    let why = refusal(&b.glb(document(
        json!({"POSITION": p, "NORMAL": n}),
        Some(i),
        json!([{}]),
    )));
    assert!(why.contains("index 9"), "{why}");

    // Not whole triangles.
    let mut b = Builder::default();
    let (p, n, _, _) = quad(&mut b);
    let i = b.indices_u16(&[0, 1, 2, 0]);
    let why = refusal(&b.glb(document(
        json!({"POSITION": p, "NORMAL": n}),
        Some(i),
        json!([{}]),
    )));
    assert!(why.contains("whole triangles"), "{why}");

    // A texture on the second coordinate set.
    let mut b = Builder::default();
    let (p, n, t, i) = quad(&mut b);
    let image = b.image(&png(1, 1, [255; 4]), "image/png");
    let mut json = document(
        json!({"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}),
        Some(i),
        json!([{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0, "texCoord": 1}}}]),
    );
    json["textures"] = json!([{"source": image}]);
    let why = refusal(&b.glb(json));
    assert!(why.contains("coordinate set 1"), "{why}");

    // Moved textures.
    let mut b = Builder::default();
    let (p, n, _, i) = quad(&mut b);
    let mut json = document(json!({"POSITION": p, "NORMAL": n}), Some(i), json!([{}]));
    json["extensionsUsed"] = json!(["KHR_texture_transform"]);
    let why = refusal(&b.glb(json));
    assert!(why.contains("KHR_texture_transform"), "{why}");

    // Points, not triangles.
    let mut b = Builder::default();
    let (p, n, _, _) = quad(&mut b);
    let mut json = document(json!({"POSITION": p, "NORMAL": n}), None, json!([{}]));
    json["meshes"][0]["primitives"][0]["mode"] = json!(0);
    let why = refusal(&b.glb(json));
    assert!(why.contains("triangle lists"), "{why}");
}

#[test]
fn pictures_decode_from_png_and_jpeg() {
    let t = decode_png(&png(3, 2, [1, 2, 3, 4])).expect("a PNG");
    assert_eq!((t.width, t.height, &t.rgba[..4]), (3, 2, &[1, 2, 3, 4][..]));
    let t = decode_jpeg(JPEG).expect("a JPEG");
    assert_eq!((t.width, t.height, t.rgba.len()), (8, 8, 8 * 8 * 4));
    assert!(decode_jpeg(&png(1, 1, [0; 4])).is_err());
}

#[test]
fn a_mip_chain_halves_to_one_pixel_and_averages_colour_in_light() {
    let mut rgba = Vec::new();
    for x in 0..5 * 3 {
        let v = if x % 2 == 0 { 0 } else { 255 };
        rgba.extend_from_slice(&[v, v, v, v]);
    }
    let t = Texture {
        width: 5,
        height: 3,
        rgba,
    };
    let sizes: Vec<(u32, u32)> = t
        .mip_chain(false)
        .iter()
        .map(|m| (m.width, m.height))
        .collect();
    assert_eq!(sizes, vec![(5, 3), (2, 1), (1, 1)]);
    // Black beside white: half the light is sRGB 188, half the bytes 128.
    let even = Texture {
        width: 2,
        height: 2,
        rgba: [[0, 0, 0, 0], [255; 4], [0, 0, 0, 0], [255; 4]].concat(),
    };
    let colour = &even.mip_chain(true)[1];
    assert_eq!(&colour.rgba[..], &[188, 188, 188, 128]);
    let data = &even.mip_chain(false)[1];
    assert_eq!(&data.rgba[..], &[128, 128, 128, 128]);
}

fn grid_vertex(at: usize) -> ModelVertex {
    ModelVertex {
        position: [at as f32, 0.0, 0.0],
        ..ModelVertex::default()
    }
}

#[test]
fn a_primitive_past_sixteen_bits_splits_into_pieces_that_draw_the_same_triangles() {
    let count = 70_000usize;
    let vertices: Vec<ModelVertex> = (0..count).map(grid_vertex).collect();
    // Triangles that reach across the whole list, so pieces share vertices.
    let indices: Vec<u32> = (0..count as u32 - 2)
        .flat_map(|i| [i, i + 1, (i * 7919 + 2) % count as u32])
        .collect();
    let pieces = split_for_u16(&vertices, &indices);
    assert!(pieces.len() >= 2);
    let mut drawn = Vec::new();
    for (vs, is) in &pieces {
        assert!(vs.len() <= MAX_PIECE_VERTICES);
        // 0xFFFF is WebGL2's primitive restart; no piece may use it.
        assert!(is.iter().all(|&i| i < 0xFFFF && (i as usize) < vs.len()));
        drawn.extend(is.iter().map(|&i| vs[i as usize].position[0] as usize));
    }
    let expected: Vec<usize> = indices.iter().map(|&i| i as usize).collect();
    assert_eq!(drawn, expected, "the same corners, in the same order");

    // A primitive that fits is one piece, as it is.
    let small: Vec<ModelVertex> = (0..4).map(grid_vertex).collect();
    let pieces = split_for_u16(&small, &[0, 1, 2, 0, 2, 3]);
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].0, small);
    assert_eq!(pieces[0].1, vec![0, 1, 2, 0, 2, 3]);
}

#[test]
fn tangents_follow_u_and_turn_over_with_a_mirrored_texture() {
    let corner = |p: [f32; 3], uv: [f32; 2]| ModelVertex {
        position: p,
        normal: [0.0, 0.0, 1.0],
        uv,
        tangent: [0.0; 4],
    };
    let mut quad = vec![
        corner([0.0, 0.0, 0.0], [0.0, 1.0]),
        corner([1.0, 0.0, 0.0], [1.0, 1.0]),
        corner([1.0, 1.0, 0.0], [1.0, 0.0]),
    ];
    compute_tangents(&mut quad, &[0, 1, 2]);
    assert_eq!(quad[0].tangent, [1.0, 0.0, 0.0, 1.0]);
    // The texture flipped left to right: u runs along -X and the frame is left-handed.
    for v in &mut quad {
        v.uv[0] = 1.0 - v.uv[0];
    }
    compute_tangents(&mut quad, &[0, 1, 2]);
    assert_eq!(quad[0].tangent, [-1.0, 0.0, 0.0, -1.0]);
    // Degenerate coordinates still give a unit tangent along the surface.
    for v in &mut quad {
        v.uv = [0.5, 0.5];
    }
    compute_tangents(&mut quad, &[0, 1, 2]);
    let t = Vec3::new(quad[0].tangent[0], quad[0].tangent[1], quad[0].tangent[2]);
    assert!((t.length() - 1.0).abs() < 1e-5 && t.z.abs() < 1e-5);
}

#[test]
fn a_scene_places_models_beside_shapes() {
    let mut renderer = SceneRenderer::new();
    let model = Model::from_glb(&textured_quad()).expect("reads");
    let first = renderer.add_model(model.clone());
    let second = renderer.add_model(model);
    assert_eq!((first, second), (ModelId(0), ModelId(1)));
    assert_eq!(renderer.model(second).map(Model::triangle_count), Some(2));
    assert!(renderer.model(ModelId(2)).is_none());

    let shape = Instance::new(Shape::Box, Mat4::IDENTITY, Vec3::X);
    let placed = Instance::of_model(first, Mat4::from_translation(Vec3::Z)).glowing(0.25);
    assert_eq!(shape.drawn, Drawn::Shape(Shape::Box));
    assert_eq!(placed.drawn, Drawn::Model(first));
    assert_eq!((placed.color, placed.glow), (Vec3::ONE, 0.25));
}
