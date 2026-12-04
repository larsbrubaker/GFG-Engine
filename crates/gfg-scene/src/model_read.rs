//! The walk `Model::from_glb` makes down a file's nodes, and the reading of each primitive into
//! `ModelPart`s and of its material into a `Material` (what is read and refused is `model`'s
//! header). Every attribute passes gfg-anim's `check_accessor` before the glTF crate reads it,
//! as that crate panics on an accessor that lies about its shape or place. Each image is decoded
//! once however many materials name it (`Reading::decoded`), and each pairing of an occlusion
//! and a metallic-roughness picture is packed into one ORM picture once (`Reading::packed`).

use std::collections::BTreeMap;

use gfg_anim::{check_accessor, gltf_to_game, Expect, Integers};
use glam::{Mat3, Mat4, Vec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::mesh::Semantic;

use crate::mesh_prep::{compute_tangents, mend_tangents, split_for_u16};
use crate::model::{fail, Material, Model, ModelError, ModelPart, ModelVertex};
use crate::texture::{decode_jpeg, decode_png, Texture};

/// What a load carries down the walk: the file's buffers, the model so far, and the pictures
/// already made.
pub(crate) struct Reading<'b> {
    pub(crate) buffers: &'b [&'b [u8]],
    pub(crate) model: Model,
    /// A file image's index to its place in `model.textures`.
    pub(crate) decoded: BTreeMap<usize, usize>,
    /// An (occlusion, metallic-roughness) pair of `model.textures` places to their packed ORM's.
    pub(crate) packed: BTreeMap<(Option<usize>, Option<usize>), usize>,
}

/// Reads `node` and everything under it, `parent` the transform above it. `parse_glb` has
/// checked the nodes are a tree, so the walk ends.
pub(crate) fn read_node(
    reading: &mut Reading,
    node: &gltf::Node,
    parent: Mat4,
) -> Result<(), ModelError> {
    let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            read_primitive(reading, &mesh, &primitive, world)?;
        }
    }
    for child in node.children() {
        read_node(reading, &child, world)?;
    }
    Ok(())
}

/// How a message names a primitive.
fn label(mesh: &gltf::Mesh, primitive: &gltf::Primitive) -> String {
    format!(
        "primitive {} of mesh {} (\"{}\")",
        primitive.index(),
        mesh.index(),
        mesh.name().unwrap_or("unnamed")
    )
}

fn read_primitive(
    reading: &mut Reading,
    mesh: &gltf::Mesh,
    primitive: &gltf::Primitive,
    transform: Mat4,
) -> Result<(), ModelError> {
    let name = label(mesh, primitive);
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        return Err(fail(format!(
            "{name} is drawn as {:?}: only triangle lists are read",
            primitive.mode()
        )));
    }
    let buffers = reading.buffers;
    let count = check_attributes(primitive, &name, buffers)?;
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).copied());
    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| fail(format!("{name} has no positions")))?
        .collect();
    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .ok_or_else(|| fail(format!("{name} has no normals: export it with normals")))?
        .collect();
    let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
    let file_tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(|t| t.collect());
    let same = |n: usize| n == count;
    if !same(positions.len())
        || !same(normals.len())
        || uvs.as_ref().is_some_and(|u| !same(u.len()))
        || file_tangents.as_ref().is_some_and(|t| !same(t.len()))
    {
        return Err(fail(format!(
            "{name}'s normals, coordinates or tangents do not match its positions"
        )));
    }
    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..count as u32).collect(),
    };
    if !indices.len().is_multiple_of(3) {
        return Err(fail(format!(
            "{name} has {} indices: a triangle list is whole triangles, three corners each",
            indices.len()
        )));
    }
    if let Some(bad) = indices.iter().find(|&&i| i as usize >= count) {
        return Err(fail(format!(
            "{name} has index {bad}, past its {count} vertices"
        )));
    }

    let material = read_material(reading, &primitive.material(), &name)?;
    let textured = material.base_color_texture.is_some()
        || material.normal_texture.is_some()
        || material.orm_texture.is_some()
        || material.emissive_texture.is_some();
    if textured && uvs.is_none() {
        return Err(fail(format!(
            "{name}'s material has textures but the primitive has no TEXCOORD_0 to lay them by"
        )));
    }
    let uvs = uvs.unwrap_or_else(|| vec![[0.0, 0.0]; count]);

    // Normals go through the inverse transpose, so an unevenly scaled node still lights right;
    // a mirroring node turns the tangent frame's handedness over.
    let basis = Mat3::from_mat4(transform);
    let normal_matrix = if basis.determinant().abs() > 1e-12 {
        basis.inverse().transpose()
    } else {
        basis
    };
    let mirror = if basis.determinant() < 0.0 { -1.0 } else { 1.0 };
    let mut vertices: Vec<ModelVertex> = (0..count)
        .map(|at| ModelVertex {
            position: gltf_to_game(transform.transform_point3(Vec3::from_array(positions[at])))
                .to_array(),
            normal: gltf_to_game(normal_matrix * Vec3::from_array(normals[at]))
                .normalize_or(Vec3::Z)
                .to_array(),
            uv: uvs[at],
            tangent: match file_tangents.as_ref().map(|t| t[at]) {
                Some([x, y, z, w]) => {
                    let t = gltf_to_game(basis * Vec3::new(x, y, z)).normalize_or_zero();
                    [t.x, t.y, t.z, if w < 0.0 { -mirror } else { mirror }]
                }
                None => [0.0; 4],
            },
        })
        .collect();
    if file_tangents.is_some() {
        mend_tangents(&mut vertices, &indices);
    } else {
        compute_tangents(&mut vertices, &indices);
    }
    // A mirroring node turns the winding over too; put it back so outside stays outside.
    let indices: Vec<u32> = if mirror < 0.0 {
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[a, b, c]| [a, c, b])
            .collect()
    } else {
        indices
    };
    for (vertices, indices) in split_for_u16(&vertices, &indices) {
        reading.model.parts.push(ModelPart {
            vertices,
            indices,
            material,
        });
    }
    Ok(())
}

/// Checks every attribute of `primitive` this reader reads, and gives its vertex count.
fn check_attributes(
    primitive: &gltf::Primitive,
    name: &str,
    buffers: &[&[u8]],
) -> Result<usize, ModelError> {
    let floats = |dimensions, count| Expect {
        dimensions,
        types: &[DataType::F32],
        integers: Integers::Plain,
        count,
    };
    let position = primitive
        .get(&Semantic::Positions)
        .ok_or_else(|| fail(format!("{name} has no positions")))?;
    checked(
        &position,
        name,
        "POSITION",
        &floats(Dimensions::Vec3, None),
        buffers,
    )?;
    let count = position.count();
    let normal = primitive
        .get(&Semantic::Normals)
        .ok_or_else(|| fail(format!("{name} has no normals: export it with normals")))?;
    checked(
        &normal,
        name,
        "NORMAL",
        &floats(Dimensions::Vec3, Some(count)),
        buffers,
    )?;
    if let Some(tangent) = primitive.get(&Semantic::Tangents) {
        let expect = floats(Dimensions::Vec4, Some(count));
        checked(&tangent, name, "TANGENT", &expect, buffers)?;
    }
    if let Some(uv) = primitive.get(&Semantic::TexCoords(0)) {
        let expect = Expect {
            dimensions: Dimensions::Vec2,
            types: &[DataType::F32, DataType::U8, DataType::U16],
            integers: Integers::Normalised,
            count: Some(count),
        };
        checked(&uv, name, "TEXCOORD_0", &expect, buffers)?;
    }
    if let Some(indices) = primitive.indices() {
        let expect = Expect {
            dimensions: Dimensions::Scalar,
            types: &[DataType::U8, DataType::U16, DataType::U32],
            integers: Integers::Plain,
            count: None,
        };
        checked(&indices, name, "indices", &expect, buffers)?;
    }
    Ok(count)
}

/// `check_accessor`, then a refusal for an accessor with no buffer view (glTF reads it as
/// zeros, which draws nothing).
fn checked(
    accessor: &gltf::Accessor,
    name: &str,
    attribute: &str,
    expect: &Expect,
    buffers: &[&[u8]],
) -> Result<(), ModelError> {
    let what = format!("{name}'s {attribute}");
    check_accessor(accessor, &what, expect, buffers)?;
    if accessor.view().is_none() {
        return Err(fail(format!(
            "{what} have no buffer view: export the mesh with its data"
        )));
    }
    Ok(())
}

fn read_material(
    reading: &mut Reading,
    material: &gltf::Material,
    name: &str,
) -> Result<Material, ModelError> {
    let pbr = material.pbr_metallic_roughness();
    let base_color_texture = first_set(reading, pbr.base_color_texture(), "base-colour", name)?;
    let roughness_metal = first_set(
        reading,
        pbr.metallic_roughness_texture(),
        "metallic-roughness",
        name,
    )?;
    let emissive_texture = first_set(reading, material.emissive_texture(), "emissive", name)?;
    let (normal_texture, normal_scale) = match material.normal_texture() {
        Some(n) if n.tex_coord() != 0 => return Err(other_set(name, "normal", n.tex_coord())),
        Some(n) => (Some(texture_of(reading, &n.texture().source())?), n.scale()),
        None => (None, 1.0),
    };
    let (occlusion, occlusion_strength) = match material.occlusion_texture() {
        Some(o) if o.tex_coord() != 0 => return Err(other_set(name, "occlusion", o.tex_coord())),
        Some(o) => (
            Some(texture_of(reading, &o.texture().source())?),
            o.strength(),
        ),
        None => (None, 1.0),
    };
    let orm_texture = pack_orm(reading, occlusion, roughness_metal)?;
    let strength = material.emissive_strength().unwrap_or(1.0);
    if !strength.is_finite() || strength < 0.0 {
        return Err(fail(format!(
            "{name}'s material has emissive strength {strength}: it must be a finite number at or \
             above 0"
        )));
    }
    let emissive = material.emissive_factor().map(|c| c * strength);
    Ok(Material {
        base_color: pbr.base_color_factor(),
        base_color_texture,
        normal_texture,
        normal_scale,
        orm_texture,
        roughness: pbr.roughness_factor(),
        metallic: pbr.metallic_factor(),
        occlusion_strength,
        emissive,
        emissive_texture,
    })
}

fn other_set(name: &str, what: &str, set: u32) -> ModelError {
    fail(format!(
        "{name}'s {what} texture reads coordinate set {set}: only the first is read; bake it \
         onto the first set"
    ))
}

/// The `model.textures` place of `info`'s picture, refused on a coordinate set but the first.
fn first_set(
    reading: &mut Reading,
    info: Option<gltf::texture::Info>,
    what: &str,
    name: &str,
) -> Result<Option<usize>, ModelError> {
    match info {
        Some(info) if info.tex_coord() != 0 => Err(other_set(name, what, info.tex_coord())),
        Some(info) => Ok(Some(texture_of(reading, &info.texture().source())?)),
        None => Ok(None),
    }
}

/// The `model.textures` place of a file image, decoding it the first time it is named.
fn texture_of(reading: &mut Reading, image: &gltf::Image) -> Result<usize, ModelError> {
    if let Some(&at) = reading.decoded.get(&image.index()) {
        return Ok(at);
    }
    let texture = decode_image(image, reading.buffers)?;
    reading.model.textures.push(texture);
    let at = reading.model.textures.len() - 1;
    reading.decoded.insert(image.index(), at);
    Ok(at)
}

/// A glb's embedded image, decoded by its type.
fn decode_image(image: &gltf::Image, buffers: &[&[u8]]) -> Result<Texture, ModelError> {
    let (bytes, mime) = match image.source() {
        gltf::image::Source::View { view, mime_type } => {
            let buffer = buffers
                .get(view.buffer().index())
                .ok_or_else(|| fail(format!("image {}'s buffer is missing", image.index())))?;
            let bytes = view
                .offset()
                .checked_add(view.length())
                .and_then(|end| buffer.get(view.offset()..end))
                .ok_or_else(|| {
                    fail(format!(
                        "image {} runs past the end of its buffer",
                        image.index()
                    ))
                })?;
            (bytes, mime_type)
        }
        gltf::image::Source::Uri { .. } => {
            return Err(fail(format!(
                "image {} is an outside file: a model keeps its textures inside its glb",
                image.index()
            )))
        }
    };
    let decoded = match mime {
        "image/png" => decode_png(bytes),
        "image/jpeg" => decode_jpeg(bytes),
        other => {
            return Err(fail(format!(
                "image {} is {other}: textures are read as PNG (image/png) or JPEG (image/jpeg)",
                image.index()
            )))
        }
    };
    decoded.map_err(|why| fail(format!("image {}: {why}", image.index())))
}

/// The ORM picture for an occlusion and a metallic-roughness picture (places in
/// `model.textures`): one image wired as both is used as it is; otherwise one is packed, red
/// from the occlusion picture (white without one), green and blue from the metallic-roughness
/// picture (white without one: the factors alone).
fn pack_orm(
    reading: &mut Reading,
    occlusion: Option<usize>,
    roughness_metal: Option<usize>,
) -> Result<Option<usize>, ModelError> {
    match (occlusion, roughness_metal) {
        (None, None) => return Ok(None),
        (Some(a), Some(b)) if a == b => return Ok(Some(a)),
        _ => {}
    }
    if let Some(&at) = reading.packed.get(&(occlusion, roughness_metal)) {
        return Ok(Some(at));
    }
    let textures = &reading.model.textures;
    let red = occlusion.map(|i| &textures[i]);
    let green_blue = roughness_metal.map(|i| &textures[i]);
    let (width, height) = match (red, green_blue) {
        (Some(r), Some(gb)) if (r.width, r.height) != (gb.width, gb.height) => {
            return Err(fail(format!(
                "the occlusion texture is {} by {} pixels and the metallic-roughness texture {} \
                 by {}: give them the same size, or pack them into one image (red occlusion, \
                 green roughness, blue metal) wired as both",
                r.width, r.height, gb.width, gb.height
            )))
        }
        (Some(t), _) | (None, Some(t)) => (t.width, t.height),
        (None, None) => return Ok(None),
    };
    let pixels = (width * height) as usize;
    let mut rgba = Vec::with_capacity(pixels * 4);
    for p in 0..pixels {
        let r = red.map_or(255, |t| t.rgba[p * 4]);
        let (g, b) = green_blue.map_or((255, 255), |t| (t.rgba[p * 4 + 1], t.rgba[p * 4 + 2]));
        rgba.extend_from_slice(&[r, g, b, 255]);
    }
    reading.model.textures.push(Texture {
        width,
        height,
        rgba,
    });
    let at = reading.model.textures.len() - 1;
    reading.packed.insert((occlusion, roughness_metal), at);
    Ok(Some(at))
}
