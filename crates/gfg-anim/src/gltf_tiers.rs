//! A body file's two tiers of mesh, checked once for every reader of a glb: the renderer's loader
//! (xrpg-render's `model/tiers.rs`, which reads the near mesh beside the far one) and the art
//! bake's report (xrpg-art's `rig.rs`), so a modeller meets one message for one mistake.
//!
//! The far mesh is drawn in play and weighted to the skeleton's far bones only
//! (`Skeleton::far_len`); the near mesh, for close views, may be weighted to any bone. A mesh is
//! the near tier when its extras say `{"tier": "near"}` (`mesh_is_near`; `"far"`, or no `tier`,
//! is the far one). The near mesh is named `<far mesh's name>.near` (`NEAR_SUFFIX`), on a node of
//! its own using the file's one skin, and its primitives are that far mesh's one for one, in
//! order, with the same material, vertex count, positions, normals, texture coordinates, tangents,
//! regions (`REGION_ATTRIBUTE`) and triangles (the bake shares their accessors; two accessors are
//! the same data when they are one accessor, or are of one component type, element type,
//! normalisation and count and hold the same bytes), each with its own bones and weights.
//!
//! A reader's walk calls `near_node` on each node with a mesh as it meets it, before reading its
//! primitives: it refuses a near mesh on a node with no skin or under a marked part.
//! `check_tiers` is given the nodes with a mesh as the caller's walk of the scene met them, each
//! with whether it is a marked part or under one (the part naming rules are the game's, not this
//! crate's), and refuses, naming the mesh: a `tier` that is neither; a far mesh weighted to a near
//! bone (naming the bone), in any file whose skeleton has a near tier; and, for a near mesh, a
//! second one, the node checks again, one in a file whose skeleton has no near tier, one beside
//! a rigid mesh or a marked part, one whose name names no far mesh, and one whose primitives do
//! not match its far mesh's. An accessor it compares is read with checked offsets, so one that
//! runs past its buffer (a file no reader has checked) is refused as not the far one's, never a
//! panic.

use crate::{read_skin_weights, AnimError, Rig, REGION_ATTRIBUTE};

/// The suffix of a near mesh's name after its far mesh's.
pub const NEAR_SUFFIX: &str = ".near";

/// A node with a mesh, as a reader's walk of the scene met it.
pub struct MeshNode<'a> {
    pub node: gltf::Node<'a>,
    /// Whether it is a marked part (`part:<name>`) or under one.
    pub marked: bool,
}

/// Which node holds the near mesh and which the far mesh it stands beside, by node index.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NearPairing {
    pub near_node: usize,
    pub far_node: usize,
}

/// A mesh's name as an error gives it.
fn named(mesh: &gltf::Mesh) -> String {
    match mesh.name() {
        Some(name) => format!("the mesh \"{name}\""),
        None => format!("mesh {}", mesh.index()),
    }
}

/// Whether `mesh` says it is the near tier (the header), refusing a `tier` that is neither.
pub fn mesh_is_near(mesh: &gltf::Mesh) -> Result<bool, AnimError> {
    let Some(raw) = mesh.extras() else {
        return Ok(false);
    };
    let extras: gltf::json::Value = gltf::json::deserialize::from_str(raw.get())
        .map_err(|e| AnimError(format!("{}: its extras do not read: {e}", named(mesh))))?;
    match extras.get("tier") {
        None => Ok(false),
        Some(tier) if tier == "far" => Ok(false),
        Some(tier) if tier == "near" => Ok(true),
        Some(tier) => Err(AnimError(format!(
            "{}: its extras' tier is {tier}: a mesh's tier is \"far\" (drawn in play, the \
             default) or \"near\" (the close view's, beside its far mesh)",
            named(mesh)
        ))),
    }
}

/// Whether `node`'s mesh is the near tier (`mesh_is_near`), refusing a near mesh on a node with
/// no skin or, `marked`, in a marked part: the checks of one node, which a reader's walk makes
/// as it meets the node, before it reads any of its primitives, so these words are the ones a
/// modeller meets rather than a reader's refusal of what follows from them.
pub fn near_node(node: &gltf::Node, marked: bool) -> Result<bool, AnimError> {
    let Some(mesh) = node.mesh() else {
        return Ok(false);
    };
    if !mesh_is_near(&mesh)? {
        return Ok(false);
    }
    let what = named(&mesh);
    if marked {
        return Err(AnimError(format!(
            "{what} is a near mesh in a marked part: a near mesh is a skinned body's, and a \
             marked part swings about a hinge"
        )));
    }
    if node.skin().is_none() {
        return Err(AnimError(format!(
            "{what} is a near mesh on node {} (\"{}\"), which has no skin: the near mesh uses \
             the file's one skin, as its far mesh does",
            node.index(),
            node.name().unwrap_or("unnamed")
        )));
    }
    Ok(true)
}

/// Checks the tiers of the meshes `nodes` holds (the header) against `rig`, the file's rig,
/// giving the near mesh's node and its far mesh's when there is a near mesh.
pub fn check_tiers(
    nodes: &[MeshNode],
    buffers: &[&[u8]],
    rig: Option<&Rig>,
) -> Result<Option<NearPairing>, AnimError> {
    let refuse = |why: String| Err(AnimError(why));
    let mut near: Option<&MeshNode> = None;
    let mut far: Vec<&MeshNode> = Vec::new();
    for at in nodes {
        let Some(mesh) = at.node.mesh() else { continue };
        if !mesh_is_near(&mesh)? {
            far.push(at);
            continue;
        }
        if let Some(first) = near.and_then(|n| n.node.mesh()) {
            return refuse(format!(
                "{} is a second near mesh after {}: a file holds one near mesh, beside its far \
                 mesh",
                named(&mesh),
                named(&first)
            ));
        }
        near_node(&at.node, at.marked)?;
        near = Some(at);
    }
    let tiered = rig.filter(|rig| rig.skeleton.near_len() > 0);
    if let Some(rig) = tiered {
        for at in far.iter().filter(|at| at.node.skin().is_some()) {
            if let Some(mesh) = at.node.mesh() {
                check_far_weights(&mesh, buffers, rig)?;
            }
        }
    }
    let Some(near) = near else {
        return Ok(None);
    };
    let near_mesh = near
        .node
        .mesh()
        .ok_or_else(|| AnimError("no near mesh".into()))?;
    let what = named(&near_mesh);
    if tiered.is_none() {
        return refuse(format!(
            "{what} is a near mesh, but the file's skeleton has no near tier (its skin's extras \
             name no near bones): the near mesh moves with the near bones"
        ));
    }
    if nodes.iter().any(|at| at.marked) {
        return refuse(format!(
            "{what} is a near mesh in a file with marked parts (part:<name>): a near mesh is a \
             skinned body's, whose every primitive follows its bones"
        ));
    }
    if let Some(rigid) = far.iter().find(|at| at.node.skin().is_none()) {
        let rigid = rigid.node.mesh().map(|m| named(&m)).unwrap_or_default();
        return refuse(format!(
            "{what} is a near mesh in a file whose {rigid} is rigid: a near mesh is a skinned \
             body's, whose every primitive follows its bones"
        ));
    }
    let near_name = near_mesh.name().unwrap_or_default();
    let Some(far_name) = near_name.strip_suffix(NEAR_SUFFIX) else {
        return refuse(format!(
            "{what} is a near mesh not named for its far mesh: it is named <far mesh's \
             name>{NEAR_SUFFIX}"
        ));
    };
    let found = far.iter().find_map(|at| {
        let mesh = at.node.mesh()?;
        (mesh.name() == Some(far_name)).then_some((at.node.index(), mesh))
    });
    let Some((far_node, far_mesh)) = found else {
        return refuse(format!(
            "{what} is a near mesh, but the file has no far mesh named \"{far_name}\" for it to \
             stand beside"
        ));
    };
    if let Err(why) = matches(&far_mesh, &near_mesh, buffers) {
        return refuse(format!(
            "{what} does not match its far mesh \"{far_name}\": {why}; a near mesh's primitives \
             are its far mesh's one for one, in order, with the same material, vertices and \
             triangles, and only their bones and weights their own"
        ));
    }
    Ok(Some(NearPairing {
        near_node: near.node.index(),
        far_node,
    }))
}

/// Refuses a far mesh any vertex of which is weighted to a near bone of `rig`, naming the bone.
fn check_far_weights(mesh: &gltf::Mesh, buffers: &[&[u8]], rig: &Rig) -> Result<(), AnimError> {
    let skeleton = &rig.skeleton;
    let far_len = skeleton.far_len();
    let remap = rig.joint_remap();
    for primitive in mesh.primitives() {
        let Some(count) = primitive.get(&gltf::Semantic::Positions).map(|a| a.count()) else {
            continue;
        };
        for (joints, weights) in read_skin_weights(&primitive, buffers, remap, count)? {
            let pairs = joints.iter().zip(weights);
            let mut near = pairs.filter(|(j, w)| *w > 0.0 && usize::from(**j) >= far_len);
            if let Some((bone, _)) = near.next() {
                let bone = (skeleton.joints().get(usize::from(*bone)))
                    .map_or_else(|| bone.to_string(), |joint| joint.name.clone());
                return Err(AnimError(format!(
                    "{} is weighted to the near bone \"{bone}\": a far mesh moves with the \
                     skeleton's far bones only (the first {far_len}), so it is drawn the same \
                     whichever tier is posed",
                    named(mesh)
                )));
            }
        }
    }
    Ok(())
}

/// Why `near`'s primitives are not `far`'s (the header), or Ok.
fn matches(far: &gltf::Mesh, near: &gltf::Mesh, buffers: &[&[u8]]) -> Result<(), String> {
    let (far, near): (Vec<_>, Vec<_>) = (far.primitives().collect(), near.primitives().collect());
    if far.len() != near.len() {
        return Err(format!(
            "it has {} primitives and the far mesh {}",
            near.len(),
            far.len()
        ));
    }
    let region = gltf::Semantic::Extras(REGION_ATTRIBUTE.to_string());
    for (k, (f, n)) in far.iter().zip(&near).enumerate() {
        if f.material().index() != n.material().index() {
            return Err(format!("its primitive {k} has another material"));
        }
        let count = |p: &gltf::Primitive| p.get(&gltf::Semantic::Positions).map(|a| a.count());
        if count(f) != count(n) {
            let shown = |c: Option<usize>| c.map_or("no".to_string(), |c| c.to_string());
            return Err(format!(
                "its primitive {k} has {} vertices and the far one {}",
                shown(count(n)),
                shown(count(f))
            ));
        }
        let attributes = [
            (gltf::Semantic::Positions, "positions"),
            (gltf::Semantic::Normals, "normals"),
            (gltf::Semantic::TexCoords(0), "texture coordinates"),
            (gltf::Semantic::Tangents, "tangents"),
            (region.clone(), "regions"),
        ];
        for (semantic, what) in attributes {
            if !same(f.get(&semantic), n.get(&semantic), buffers) {
                return Err(format!("its primitive {k}'s {what} are not the far one's"));
            }
        }
        if !same(f.indices(), n.indices(), buffers) {
            return Err(format!(
                "its primitive {k}'s triangles are not the far one's"
            ));
        }
    }
    Ok(())
}

/// Whether two accessors (or their absence) hold the same data: both absent, one accessor, or
/// the same bytes item for item.
fn same(a: Option<gltf::Accessor>, b: Option<gltf::Accessor>, buffers: &[&[u8]]) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) if a.index() == b.index() => true,
        (Some(a), Some(b)) => {
            let layout =
                |x: &gltf::Accessor| (x.data_type(), x.dimensions(), x.normalized(), x.count());
            if layout(&a) != layout(&b) {
                return false;
            }
            let (a, b) = (items(&a, buffers), items(&b, buffers));
            a.is_some() && a == b
        }
        _ => false,
    }
}

/// An accessor's items' bytes, packed; None for one that is sparse, has no view or runs past
/// its buffer.
fn items(accessor: &gltf::Accessor, buffers: &[&[u8]]) -> Option<Vec<u8>> {
    if accessor.sparse().is_some() {
        return None;
    }
    let view = accessor.view()?;
    let buffer = buffers.get(view.buffer().index())?;
    let size = accessor.size();
    let stride = view.stride().unwrap_or(size);
    // Checked: a reader that has not checked the accessor (`check_accessor`) may hand one whose
    // offsets run past any buffer, which is refused as not the same data, never a panic.
    let start = view.offset().checked_add(accessor.offset())?;
    let mut out = Vec::with_capacity(size.checked_mul(accessor.count())?.min(buffer.len()));
    for item in 0..accessor.count() {
        let at = item.checked_mul(stride)?.checked_add(start)?;
        out.extend_from_slice(buffer.get(at..at.checked_add(size)?)?);
    }
    Some(out)
}
