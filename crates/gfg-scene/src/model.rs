//! Textured models read from glTF binary files (`.glb`): `Model::from_glb` turns a file's bytes
//! into plain CPU data the renderer uploads once (`SceneRenderer::add_model`) and a scene then
//! places by its `ModelId`, any number of times. Nothing here touches the GPU, so loading tests
//! without one. The reading of each primitive and its material is `model_read`; the pictures are
//! `texture`; the tangents and the 16-bit split are `mesh_prep`.
//!
//! What a file must be, and what is read. The file is parsed and checked by gfg-anim's
//! `parse_glb` (the engine's one glTF parse, which refuses in words what would panic the glTF
//! crate), and every attribute is checked by `check_accessor` before it is read, so a damaged
//! file is refused, never a crash. Its default scene (else its first) is walked from the roots,
//! each node's transform baked into its mesh's vertices. Each triangle-list primitive is a part:
//! positions and normals (required), the first texture coordinates (required when its material
//! has a texture), tangents (computed when absent, mended where one cannot make a frame), and
//! indices of any width (none means the vertices in order). A part over 65535 vertices is split
//! into pieces that each index with 16 bits (`mesh_prep::split_for_u16`), so `ModelPart`'s
//! indices are `u16`. Its material (`Material`): the base colour factor and texture, the normal
//! texture and its scale, the occlusion and metallic-roughness textures packed into one ORM
//! picture (red occlusion, green roughness, blue metal; the two kept as they are when one image
//! is wired as both, the usual bake), their factors and occlusion strength, and the emissive
//! factor, `KHR_materials_emissive_strength` and emissive texture (glowing parts).
//!
//! Refused, saying why: a file that is not a glb or breaks glTF's rules, buffers or images outside
//! the file, a skin (a model here is rigid; animate its parts as separate models), a primitive
//! that is not a triangle list or lacks positions or normals, indices past the vertices or not
//! whole triangles, a texture on a coordinate set other than the first, `KHR_texture_transform`
//! or any required extension, an image that is not PNG or JPEG, or that does not decode, or is
//! over `MAX_TEXTURE_SIDE` a side. Not read: vertex colours, alpha (every part is opaque),
//! morph targets, cameras, lights and animations, and each texture's own sampler (every texture
//! is sampled smoothly, repeating, from its mip chain).
//!
//! Axes and units: glTF is Y-up in metres and a scene is Z-up (X east, Y north), so every
//! position, normal and tangent is turned on load by `gfg_anim::gltf_to_game`, glTF's (x, y, z)
//! becoming (x, -z, y), the turn the whole engine uses. A model's front, glTF's -Z, faces north.

use std::collections::BTreeMap;
use std::fmt;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::model_read::{read_node, Reading};
pub use crate::texture::{Texture, MAX_TEXTURE_SIDE};

/// Why a model was refused, in words that say what to fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError(pub String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelError {}

impl From<gfg_anim::AnimError> for ModelError {
    fn from(e: gfg_anim::AnimError) -> ModelError {
        ModelError(e.0)
    }
}

pub(crate) fn fail(why: impl Into<String>) -> ModelError {
    ModelError(why.into())
}

/// One corner of a model's triangles, as the vertex buffer holds it: 12 floats, 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct ModelVertex {
    /// Metres, in the scene's axes, the file's node transforms applied.
    pub position: [f32; 3],
    /// Unit length.
    pub normal: [f32; 3],
    /// The first texture coordinates, glTF's (v runs down the image).
    pub uv: [f32; 2],
    /// xyz along increasing u, perpendicular to the normal; w the handedness, ±1 (see
    /// `mesh_prep`).
    pub tangent: [f32; 4],
}

/// How a part's surface looks: glTF's metallic-roughness material, read as the header says.
/// Every texture is an index into `Model::textures`; none means the factor alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Linear RGBA; multiplies the base colour texture. Alpha is not drawn.
    pub base_color: [f32; 4],
    pub base_color_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    /// How strongly the normal map tilts the surface (glTF's `scale`).
    pub normal_scale: f32,
    /// Red occlusion, green roughness, blue metal.
    pub orm_texture: Option<usize>,
    /// 0 a mirror to 1 fully rough; multiplies the ORM's green.
    pub roughness: f32,
    /// 0 not metal to 1 metal; multiplies the ORM's blue.
    pub metallic: f32,
    /// How much the ORM's red darkens the sky's light, 0 not at all to 1 wholly.
    pub occlusion_strength: f32,
    /// Linear light the part gives off, its emissive strength folded in; multiplies the
    /// emissive texture. Shows unlit, so a glow reads in shadow.
    pub emissive: [f32; 3],
    pub emissive_texture: Option<usize>,
}

impl Default for Material {
    /// glTF's material when a primitive names none: white, fully rough, fully metal.
    fn default() -> Material {
        Material {
            base_color: [1.0; 4],
            base_color_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            orm_texture: None,
            roughness: 1.0,
            metallic: 1.0,
            occlusion_strength: 1.0,
            emissive: [0.0; 3],
            emissive_texture: None,
        }
    }
}

/// Triangles drawn with one material, indexed with 16 bits.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPart {
    pub vertices: Vec<ModelVertex>,
    /// Three a triangle, counter-clockwise seen from outside as glTF has it.
    pub indices: Vec<u16>,
    pub material: Material,
}

/// A model read from a glb: its parts and the pictures their materials name.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub parts: Vec<ModelPart>,
    pub textures: Vec<Texture>,
}

impl Model {
    /// The model in a glb file's bytes, or why it was refused (see the header).
    pub fn from_glb(bytes: &[u8]) -> Result<Model, ModelError> {
        let gltf = gfg_anim::parse_glb(bytes)?;
        let buffers = gfg_anim::glb_buffers(&gltf)?;
        let document = &gltf.document;
        refuse_extensions(document)?;
        if document.skins().next().is_some() {
            return Err(fail(
                "the file has a skin: a model here is rigid, so export each moving part as its \
                 own model and place them in the scene",
            ));
        }
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or_else(|| fail("the file has no scene, so nothing in it is placed"))?;
        let mut reading = Reading {
            buffers: &buffers,
            model: Model {
                parts: Vec::new(),
                textures: Vec::new(),
            },
            decoded: BTreeMap::new(),
            packed: BTreeMap::new(),
        };
        for node in scene.nodes() {
            read_node(&mut reading, &node, glam::Mat4::IDENTITY)?;
        }
        let model = reading.model;
        if model.parts.iter().all(|p| p.indices.is_empty()) {
            return Err(fail("the file has no triangles to draw"));
        }
        Ok(model)
    }

    /// The corners of the box around every vertex, in the scene's axes: (least, most).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut least = Vec3::splat(f32::INFINITY);
        let mut most = Vec3::splat(f32::NEG_INFINITY);
        for v in self.parts.iter().flat_map(|p| &p.vertices) {
            let p = Vec3::from_array(v.position);
            least = least.min(p);
            most = most.max(p);
        }
        (least, most)
    }

    /// How many triangles it draws.
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }
}

/// Refuses `KHR_texture_transform` (its textures would be drawn misplaced) and any extension a
/// file says a reader must have, none of which this reader has.
fn refuse_extensions(document: &gltf::Document) -> Result<(), ModelError> {
    if let Some(name) = document.extensions_required().next() {
        return Err(fail(format!(
            "the file requires the extension {name}, which is not read: export without it"
        )));
    }
    if document
        .extensions_used()
        .any(|name| name == "KHR_texture_transform")
    {
        return Err(fail(
            "the file moves its textures with KHR_texture_transform, which is not read: bake \
             the textures onto the coordinates",
        ));
    }
    Ok(())
}
