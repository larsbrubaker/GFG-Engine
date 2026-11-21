//! Reading a skeleton and its clips from a `.glb`, one reader for the game's loader and the art
//! bake's check, so a rig the bake passes is one the game reads. `read_rig` takes a file's bytes;
//! `read_rig_from` takes a file already parsed (the renderer's loader holds the parsed document
//! and its buffers as byte slices, and passes those rather than parsing twice). A file with no
//! skin has no rig; `read_clips` still reads its animations, finding each track's bone by its
//! node's name, which is how a clip-only file is read.
//!
//! The root frame and the inverse binds. glTF is Y up and the game is Z up (X east, Y north):
//! the renderer stores a vertex the file puts at `p` (in the mesh's own space, the mesh node's
//! transform not baked in) at `R * p`, where `R` turns (x, y, z) into (x, -z, y). glTF's own
//! skinning puts a vertex at `J_i * IBM_i * p`, where `J_i` is the joint's transform in the
//! scene and `IBM_i` the file's inverse bind matrix (the mesh node's transform is dropped; an
//! exporter folds it into the inverse binds). `J_i = A * L_i`, where `A` is the product of the
//! transforms of the nodes above the root joint (the armature) and `L_i` the joint's placement
//! built from the joints' own transforms, which is what `model_matrices` computes. The game
//! wants the vertex at `R * J_i * IBM_i * p = (R * A) * L_i * (IBM_i * R⁻¹) * (R * p)`, and
//! `skin_matrices` gives `root * L_i * inverse_bind_i` applied to the stored `R * p`. So the
//! skeleton's root is `R * A` and each inverse bind is `IBM_i * R⁻¹`. `A` is applied once,
//! through the root; the file's inverse binds already undo it, so it is never folded in again.
//! The joints' rest placements and every clip's keys stay as the file writes them: both are
//! relative to a parent inside the frame the root turns.
//!
//! The skeleton lists the joints parents first (a walk down from the root joint, children in
//! file order), the far tier before the near where the skin's extras name a near tier
//! (`gltf_skin.rs`), which need not be the skin's order; `Rig::joint_remap` takes a vertex's
//! `JOINTS_0` index (the skin's order) to the skeleton's.
//!
//! The reading is split by what is read: `gltf_parse.rs` parses the file and checks it whole,
//! `gltf_skin.rs` lays out the one skin and its joints, `gltf_clips.rs` reads the animations;
//! each header says what it refuses, in words that name the skin, the animation and the node.
//! This file holds the entry points, the axis turn and `check_accessor`, which every read of the
//! file's binary data goes through first: the glTF crate trusts an accessor's type and count and
//! panics on a wrong one.
//!
//! What is guaranteed: `read_rig`, and `read_rig_from` and `read_clips` given a document that
//! `parse_glb` made, answer a rig or a refusal in words for any file, never a panic: every index
//! and enumerated value the glTF crate or this reader would follow without looking is checked
//! first, and every accessor before it is read. A document parsed some other way must at least
//! have passed the glTF crate's validation. `no_changed_file_panics_the_reader` in the area's
//! tests holds this over thousands of copies of a rigged file with letters, digits and binary
//! bytes changed at random. A rig's clips are bound to its skeleton as it is read, so every
//! key `Clip::bind` checks is checked.

use std::collections::BTreeMap;

use glam::{Mat4, Vec3, Vec4};
use gltf::accessor::{DataType, Dimensions};

use crate::clip::Clip;
use crate::error::AnimError;
use crate::gltf_clips::{clips_of, stated_events, stated_travel};
use crate::gltf_handle::{stated_handles, Handle};
use crate::gltf_parse::{glb_buffers, parse_glb};
use crate::gltf_skin::{the_skin, SkinLayout};
use crate::skeleton::Skeleton;

/// glTF's axes to the game's: (x, y, z) to (x, -z, y), a quarter turn about X, written by its
/// columns so that it is exact. Everything that turns a glTF file into the game's axes uses
/// this (the renderer's `to_game` must be `gltf_to_game`), so a skinned vertex and its skin
/// matrices agree.
pub const GLTF_TO_GAME: Mat4 = Mat4::from_cols(Vec4::X, Vec4::Z, Vec4::NEG_Y, Vec4::W);

/// The game's axes back to glTF's: the inverse (the transpose) of `GLTF_TO_GAME`.
const GAME_TO_GLTF: Mat4 = Mat4::from_cols(Vec4::X, Vec4::NEG_Z, Vec4::Y, Vec4::W);

/// A glTF point or direction in the game's axes: `GLTF_TO_GAME` applied, (x, y, z) to
/// (x, -z, y).
pub fn gltf_to_game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// A skeleton and the clips its file carries, with the map from the file's joint order to the
/// skeleton's.
#[derive(Clone, PartialEq, Debug)]
pub struct Rig {
    pub skeleton: Skeleton,
    pub clips: Vec<Clip>,
    /// Metres of ground a cycle of a clip passes under the figure, by clip name, where the file
    /// states it (`stated_travel`): the art bake knows a captured gait's travel exactly. A clip
    /// with none stated is measured from its posed feet by whoever plays it.
    pub travel: BTreeMap<String, f32>,
    /// The named moments of a clip (`hit`, `release`), by clip name and then event name, in
    /// seconds from the clip's start, where the file states them (`stated_events`): what an
    /// action is timed by, so its `hit` falls when the blow lands.
    pub events: BTreeMap<String, BTreeMap<String, f32>>,
    /// What a grip clip's hands close round, by clip name, where the file states it
    /// (`stated_handles`): the clip keys each hand's held bone onto that handle's axis.
    pub handles: BTreeMap<String, Handle>,
    joint_remap: Vec<u16>,
}

impl Rig {
    /// For each joint in the skin's order (the index a vertex's `JOINTS_0` holds), its index in
    /// the skeleton.
    pub fn joint_remap(&self) -> &[u16] {
        &self.joint_remap
    }
}

/// The rig in a `.glb` file's bytes, or nothing when the file has no skin.
pub fn read_rig(bytes: &[u8]) -> Result<Option<Rig>, AnimError> {
    let gltf = parse_glb(bytes)?;
    read_rig_from(&gltf.document, &glb_buffers(&gltf)?)
}

/// The rig in a parsed file (one `parse_glb` gave), `buffers[i]` being the bytes of the
/// document's buffer `i` (as `glb_buffers` gives them), or nothing when the file has no skin.
pub fn read_rig_from(
    document: &gltf::Document,
    buffers: &[&[u8]],
) -> Result<Option<Rig>, AnimError> {
    let Some(skin) = the_skin(document)? else {
        return Ok(None);
    };
    let layout = SkinLayout::of(document, &skin)?;
    let joints = layout.joints()?;
    let inverse_bind = layout
        .inverse_binds(&skin, buffers)?
        .into_iter()
        .map(|bind| bind * GAME_TO_GLTF)
        .collect();
    let skeleton = Skeleton::tiered(
        layout.name.clone(),
        joints,
        layout.far_len,
        inverse_bind,
        GLTF_TO_GAME * layout.armature_matrix(),
    )?;
    let clips = clips_of(document, buffers, Some(&layout))?;
    for clip in &clips {
        clip.bind(&skeleton)?;
    }
    let travel = stated_travel(document)?;
    let events = stated_events(document, &clips)?;
    let handles = stated_handles(document)?;
    for (clip, handle) in &handles {
        if let Some(missing) =
            (handle.held.iter()).find(|bone| skeleton.joint_index(bone).is_none())
        {
            return Err(AnimError(format!(
                "animation \"{clip}\" states its handle \"{}\" places the bone \"{missing}\", \
                 which the skeleton {} lacks",
                handle.id,
                skeleton.name()
            )));
        }
    }
    Ok(Some(Rig {
        skeleton,
        clips,
        travel,
        events,
        handles,
        joint_remap: layout.remap,
    }))
}

/// Every animation in a parsed file as a clip, each track naming its bone by the name of the
/// node its channels move. In a file with a skin the skin's rules hold too: only its joints
/// may move.
pub fn read_clips(document: &gltf::Document, buffers: &[&[u8]]) -> Result<Vec<Clip>, AnimError> {
    match the_skin(document)? {
        Some(skin) => clips_of(document, buffers, Some(&SkinLayout::of(document, &skin)?)),
        None => clips_of(document, buffers, None),
    }
}

/// How a message names a node.
pub(crate) fn node_label(node: &gltf::Node) -> String {
    match node.name() {
        Some(name) => format!("node \"{name}\""),
        None => format!("node {} (no name)", node.index()),
    }
}

/// How an accessor's integer components are read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Integers {
    /// As fractions of the type's range, so the accessor must be marked normalised: a rotation
    /// key's or a weight's integers, a texture coordinate's.
    Normalised,
    /// As whole numbers, so the accessor must not be marked normalised: a vertex's bones, a
    /// primitive's indices.
    Plain,
}

/// What an accessor must be for one read: its shape, the component types it may use, how
/// those of them that are integers are read, and, when it is known, its count.
#[derive(Clone, Copy, Debug)]
pub struct Expect<'e> {
    pub dimensions: Dimensions,
    pub types: &'e [DataType],
    pub integers: Integers,
    pub count: Option<usize>,
}

/// Refuses, in words that start with `what`, an accessor the glTF crate cannot read without
/// panicking or that is not what this read expects: sparse, of another shape or component
/// type, an integer type normalised or not against `Expect::integers`, no items or a count other than the expected one, a
/// buffer view that runs past the end of its buffer (`check_view`), components off a multiple
/// of their size, or items that would run past the end of their buffer view. Passing here,
/// reading it cannot panic: what is left to fail (a missing buffer, or no buffer view, which
/// glTF reads as zeros) the crate reports as nothing, which callers refuse. Every read of a
/// glb's binary data, here and in the renderer's loader, goes through this first.
pub fn check_accessor(
    accessor: &gltf::Accessor,
    what: &str,
    expect: &Expect,
    buffers: &[&[u8]],
) -> Result<(), AnimError> {
    let refuse = |why: String| Err(AnimError(format!("{what} {why}")));
    if accessor.sparse().is_some() {
        return refuse("are stored sparse, which is not read: export them dense".to_string());
    }
    let (dimensions, data_type) = (accessor.dimensions(), accessor.data_type());
    if dimensions != expect.dimensions || !expect.types.contains(&data_type) {
        return refuse(format!(
            "are {dimensions:?} of {data_type:?}, where {:?} of {:?} are read",
            expect.dimensions, expect.types
        ));
    }
    if data_type != DataType::F32 {
        match (expect.integers, accessor.normalized()) {
            (Integers::Normalised, false) => {
                return refuse(format!("are {data_type:?} not marked normalised"))
            }
            (Integers::Plain, true) => {
                return refuse(format!(
                    "are {data_type:?} marked normalised, where whole numbers are read"
                ))
            }
            _ => {}
        }
    }
    let count = accessor.count();
    if count == 0 {
        return refuse("have no items".to_string());
    }
    if let Some(expected) = expect.count.filter(|&expected| expected != count) {
        return refuse(format!("number {count}, where {expected} are needed"));
    }
    let Some(view) = accessor.view() else {
        return Ok(());
    };
    check_view(&view, what, buffers)?;
    let size = accessor.size();
    let stride = view.stride().unwrap_or(size);
    // glTF requires an accessor's start and stride to be multiples of its component size, and
    // the graphics card wants its buffers that way when the data is uploaded; a file that
    // breaks it is refused, though the glTF crate reads its bytes at any offset.
    let component = data_type.size();
    let start = view.offset().checked_add(accessor.offset());
    if start.is_none_or(|start| start % component != 0) || stride % component != 0 {
        return refuse(format!(
            "start at byte {} of their buffer, {stride} apart, where {data_type:?} components \
             lie on multiples of {component} bytes",
            view.offset().saturating_add(accessor.offset())
        ));
    }
    let end = stride
        .checked_mul(count - 1)
        .and_then(|span| span.checked_add(accessor.offset()))
        .and_then(|start| start.checked_add(size));
    let fits = stride >= size && end.is_some_and(|end| end <= view.length());
    if !fits {
        return refuse(format!(
            "do not fit their buffer view: {count} items of {size} bytes, {stride} apart, from \
             byte {} of a view {} bytes long",
            accessor.offset(),
            view.length()
        ));
    }
    Ok(())
}

/// Refuses, in words that start with `what` and name the view, a buffer view whose bytes run
/// past the end of its buffer: past the length the file declares for the buffer, or past the
/// bytes `buffers` holds for it.
fn check_view(view: &gltf::buffer::View, what: &str, buffers: &[&[u8]]) -> Result<(), AnimError> {
    let buffer = view.buffer();
    let held = buffers.get(buffer.index()).map_or(0, |bytes| bytes.len());
    let available = held.min(buffer.length());
    let end = view.offset().checked_add(view.length());
    if end.is_some_and(|end| end <= available) {
        return Ok(());
    }
    Err(AnimError(format!(
        "{what} lie in buffer view {}, which runs {} bytes from byte {} of buffer {}, past the \
         buffer's end at {available} bytes",
        view.index(),
        view.length(),
        view.offset(),
        buffer.index()
    )))
}
