//! Parsing a `.glb` (or `.gltf`) for the rig reader and the renderer's loader alike: the one
//! step that turns bytes into a document every later read may trust. The glTF crate's own
//! validation indexes one list without looking (a primitive's POSITION accessor, to read its
//! bounds), so a file whose index is past the end, or that has no accessors, would panic it.
//! `parse_glb` therefore parses without validating, checks every index the validation follows
//! blindly, refuses in words, and only then validates, turning the crate's findings into an
//! `AnimError`. It refuses an image with no source, or in a buffer view with no type (the
//! crate panics asking an image for its source). It also refuses nodes that do not form a tree
//! (a node with two parents, a node that is its own child, a loop), which the crate allows, so
//! any walk down the nodes ends.
//! After it, every index in the document is in range, every enumerated value known and the
//! nodes a forest, except an animation channel's target, which the crate never validates:
//! `gltf_clips.rs` checks that before it reads one. `glb_buffers` then hands the binary chunk to
//! the readers.
//!
//! The one custom vertex attribute a file may carry is `_REGION` (`REGION_ATTRIBUTE`): a body's
//! region id per vertex, read by the renderer's loader. Any other name starting `_` is refused
//! here, as the crate refused every one before it read custom attributes at all.

use crate::error::AnimError;

/// The custom vertex attribute a body carries its region ids in, as the glTF crate names it
/// (the file's `_REGION`, its leading `_` dropped).
pub const REGION_ATTRIBUTE: &str = "REGION";

/// A file's bytes as a glTF document, checked: every index the glTF crate follows during its
/// validation is in range, and then the crate's validation passes. Refuses a file that is not
/// glTF, an index past the end of its list (naming the mesh, primitive and attribute), nodes
/// that are not a tree (naming the node) and what the validation finds (naming each place).
pub fn parse_glb(bytes: &[u8]) -> Result<gltf::Gltf, AnimError> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice_without_validation(bytes)
        .map_err(|e| AnimError(format!("not a glb: {e}")))?;
    let json = document.into_json();
    check_validated_indices(&json)?;
    check_custom_attributes(&json)?;
    check_node_tree(&json)?;
    check_image_sources(&json)?;
    let document = gltf::Document::from_json(json)
        .map_err(|e| AnimError(format!("the file breaks the glTF rules: {e}")))?;
    Ok(gltf::Gltf { document, blob })
}

/// Refuses an index the glTF crate's validation would follow without checking: each mesh
/// primitive's attributes, indices and morph targets name accessors, and the validation reads
/// the POSITION one's bounds by index. All of them are checked here, so none is followed blind
/// and the words name the place.
fn check_validated_indices(json: &gltf::json::Root) -> Result<(), AnimError> {
    let accessors = json.accessors.len();
    for (m, mesh) in json.meshes.iter().enumerate() {
        for (p, primitive) in mesh.primitives.iter().enumerate() {
            let at = |what: &str, index: usize| {
                AnimError(format!(
                    "mesh {m}, primitive {p}: {what} names accessor {index}, but the file has \
                     {accessors}"
                ))
            };
            for (semantic, index) in &primitive.attributes {
                if index.value() >= accessors {
                    let name = match semantic {
                        gltf::json::validation::Checked::Valid(semantic) => semantic.to_string(),
                        gltf::json::validation::Checked::Invalid => "an unknown attribute".into(),
                    };
                    return Err(at(&name, index.value()));
                }
            }
            if let Some(index) = primitive.indices.filter(|i| i.value() >= accessors) {
                return Err(at("its indices", index.value()));
            }
            for target in primitive.targets.iter().flatten() {
                let named = [&target.positions, &target.normals, &target.tangents];
                if let Some(index) = named.into_iter().flatten().find(|i| i.value() >= accessors) {
                    return Err(at("a morph target", index.value()));
                }
            }
        }
    }
    Ok(())
}

/// Refuses a custom vertex attribute (a name starting `_`) other than `_REGION`.
fn check_custom_attributes(json: &gltf::json::Root) -> Result<(), AnimError> {
    for (m, mesh) in json.meshes.iter().enumerate() {
        for (p, primitive) in mesh.primitives.iter().enumerate() {
            for semantic in primitive.attributes.keys() {
                if let gltf::json::validation::Checked::Valid(gltf::Semantic::Extras(name)) =
                    semantic
                {
                    if name != REGION_ATTRIBUTE {
                        return Err(AnimError(format!(
                            "mesh {m}, primitive {p} has the attribute _{name}: the only custom \
                             attribute the game reads is _{REGION_ATTRIBUTE}, a body's region \
                             per vertex"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Refuses an image the glTF crate cannot say the source of without panicking: one with
/// neither an address nor a buffer view, and one in a buffer view with no `mimeType`.
fn check_image_sources(json: &gltf::json::Root) -> Result<(), AnimError> {
    for (index, image) in json.images.iter().enumerate() {
        match (&image.buffer_view, &image.uri, &image.mime_type) {
            (None, None, _) => {
                return Err(AnimError(format!(
                    "image {index} has neither a buffer view nor an address: an image says \
                     where its bytes are"
                )))
            }
            (Some(_), _, None) => {
                return Err(AnimError(format!(
                    "image {index} lies in a buffer view with no mimeType: an image in the \
                     file says what it is"
                )))
            }
            _ => {}
        }
    }
    Ok(())
}

/// How a message names a node of the file's JSON.
fn json_node_label(json: &gltf::json::Root, index: usize) -> String {
    match json.nodes.get(index).and_then(|node| node.name.as_deref()) {
        Some(name) => format!("node {index} (\"{name}\")"),
        None => format!("node {index} (no name)"),
    }
}

/// Refuses nodes that do not form a tree: a node named as a child by two nodes (or twice by
/// one), a node that is its own child, and a loop of nodes each the child of the next. A child
/// index past the node list is left to the validation that follows, which reports it.
fn check_node_tree(json: &gltf::json::Root) -> Result<(), AnimError> {
    let count = json.nodes.len();
    let mut parents: Vec<Option<usize>> = vec![None; count];
    for (index, node) in json.nodes.iter().enumerate() {
        for child in node.children.iter().flatten().map(|child| child.value()) {
            if child == index {
                return Err(AnimError(format!(
                    "{} is its own child: a file's nodes form a tree",
                    json_node_label(json, index)
                )));
            }
            let Some(slot) = parents.get_mut(child) else {
                continue;
            };
            if let Some(first) = slot.replace(index) {
                return Err(AnimError(format!(
                    "{} is a child of both {} and {}: a node has one parent",
                    json_node_label(json, child),
                    json_node_label(json, first),
                    json_node_label(json, index)
                )));
            }
        }
    }
    // Each node has at most one parent, so walking up from each is one path; a path that meets
    // itself is a loop. `walked[i]` is the node whose walk first passed `i`.
    let mut walked: Vec<Option<usize>> = vec![None; count];
    for start in 0..count {
        let mut at = Some(start);
        while let Some(node) = at {
            match walked.get(node).copied().flatten() {
                Some(walker) if walker == start => {
                    return Err(AnimError(format!(
                        "{} is its own ancestor: its parents loop back to it, and a file's nodes \
                         form a tree",
                        json_node_label(json, node)
                    )))
                }
                Some(_) => break,
                None => {}
            }
            if let Some(slot) = walked.get_mut(node) {
                *slot = Some(start);
            }
            at = parents.get(node).copied().flatten();
        }
    }
    Ok(())
}

/// How much of an outside buffer's address a message shows: a `data:` address holds the whole
/// buffer, which no message should.
const ADDRESS_SHOWN: usize = 40;

/// The bytes of each of a parsed glb's buffers, in the document's order, for `read_rig_from`
/// and `read_clips`. Refuses a buffer that is not the glb's own binary chunk.
pub fn glb_buffers(gltf: &gltf::Gltf) -> Result<Vec<&[u8]>, AnimError> {
    let blob = gltf.blob.as_deref();
    gltf.document
        .buffers()
        .map(|buffer| match buffer.source() {
            gltf::buffer::Source::Bin => blob.ok_or_else(|| {
                AnimError("the glb names its binary chunk but has none".to_string())
            }),
            gltf::buffer::Source::Uri(uri) => {
                let shown: String = uri.chars().take(ADDRESS_SHOWN).collect();
                let more = if shown.len() < uri.len() { "…" } else { "" };
                Err(AnimError(format!(
                    "buffer {} lies outside the file, at \"{shown}{more}\": a mesh file keeps \
                     everything inside its glb",
                    buffer.index()
                )))
            }
        })
        .collect()
}
