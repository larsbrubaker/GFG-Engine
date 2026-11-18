//! The one skin of a rigged file, laid out for the skeleton (`gltf_read.rs` builds the
//! skeleton from it). `SkinLayout::of` puts the joints parents first by walking down from the
//! root joint, children in file order, and keeps the map both ways between the skin's order and
//! the skeleton's; it finds the nodes above the root joint (the armature, whose transform the
//! skeleton's root frame carries) and the skeleton's name: the skin's, else the armature's.
//!
//! The skin's extras may name its near tier (`skeleton.rs`'s header): `{"near": ["JawBone",
//! ...]}`, the names of the joints a figure seen close poses and one seen from afar does not.
//! The far joints then come first, in the walk's order, and the near after them, in the walk's
//! order too, so each tier lists its parents first. A skin with no extras, or no `near` in them,
//! is all far and laid out exactly as the walk puts it.
//!
//! What it refuses, naming the skin and the node: two skins in one file, a skin with no joints
//! or more than `MAX_JOINTS`, a joint with no name or a repeated name, more than one root joint
//! (saying that a second root often holds a vertex bound to no bone), a joint under a node that
//! is not a joint, joints not all beneath the root joint, nodes that loop, a skin with no name
//! above an armature with none, a joint's rest placement that is not finite, has a negative or
//! uneven scale, or is a matrix with a shear, and inverse binds that are not one 4×4 float
//! matrix per joint (`check_accessor`). Of the near tier: extras that are not a JSON object, a
//! `near` that is not a list of names, a name the skin has no joint for or names twice, the root
//! joint named near, and a far joint whose parent is near.

use std::collections::{BTreeMap, BTreeSet};

use glam::{Mat4, Quat, Vec3};
use gltf::accessor::{DataType, Dimensions};

use crate::error::AnimError;
use crate::gltf_read::{check_accessor, node_label, Expect, Integers};
use crate::skeleton::{scale_problem, Joint, Transform, MAX_JOINTS};

/// How far a joint written as a matrix may differ, entry by entry, from the matrix its
/// translation, rotation and scale rebuild before it counts as sheared.
const MATRIX_TOLERANCE: f32 = 1e-4;

/// The file's one skin, if it has one; two or more are refused.
pub(crate) fn the_skin(document: &gltf::Document) -> Result<Option<gltf::Skin<'_>>, AnimError> {
    let skins: Vec<gltf::Skin> = document.skins().collect();
    if skins.len() > 1 {
        let names: Vec<String> = skins.iter().map(skin_label).collect();
        return Err(AnimError(format!(
            "the file has {} skins ({}): a rig is one skin, so export each figure to its own file",
            skins.len(),
            names.join(", ")
        )));
    }
    Ok(skins.into_iter().next())
}

/// How a message names a skin.
fn skin_label(skin: &gltf::Skin) -> String {
    match skin.name() {
        Some(name) => format!("skin \"{name}\""),
        None => format!("skin {} (no name)", skin.index()),
    }
}

/// A joint's name, which `lay_out_skin` has already required.
fn node_name<'a>(node: &gltf::Node<'a>) -> Result<&'a str, AnimError> {
    node.name().ok_or_else(|| {
        AnimError(format!(
            "{} is a joint with no name: a clip finds its bones by name",
            node_label(node)
        ))
    })
}

/// A skin's joints put in the skeleton's order, with what the clips are checked against.
pub(crate) struct SkinLayout<'a> {
    /// How messages name the skin.
    pub(crate) label: String,
    /// The skeleton's name.
    pub(crate) name: String,
    /// The joints parents first, each with its parent's index in this list: the far tier,
    /// then the near.
    pub(crate) order: Vec<(gltf::Node<'a>, Option<u16>)>,
    /// How many of `order`'s joints are the far tier, the first ones.
    pub(crate) far_len: usize,
    /// For each skeleton joint, its index in the skin's list.
    pub(crate) file_index: Vec<usize>,
    /// For each joint in the skin's list, its index in the skeleton.
    pub(crate) remap: Vec<u16>,
    /// The nodes that are joints.
    pub(crate) joint_nodes: BTreeSet<usize>,
    /// The nodes above the root joint, nearest first.
    pub(crate) armature: Vec<gltf::Node<'a>>,
}

/// Each node's parent, by node index.
fn parents_of(document: &gltf::Document) -> Vec<Option<usize>> {
    let mut parents = vec![None; document.nodes().len()];
    for node in document.nodes() {
        for child in node.children() {
            if let Some(slot) = parents.get_mut(child.index()) {
                *slot = Some(node.index());
            }
        }
    }
    parents
}

/// The nodes above `node`, nearest first. A file whose nodes loop is refused rather than walked
/// for ever.
fn ancestors_of<'a>(
    document: &'a gltf::Document,
    parents: &[Option<usize>],
    node: &gltf::Node,
) -> Result<Vec<gltf::Node<'a>>, AnimError> {
    let mut above = Vec::new();
    let mut at = parents.get(node.index()).copied().flatten();
    while let Some(index) = at {
        if above.len() > parents.len() {
            return Err(AnimError(format!(
                "{} is its own ancestor: a file's nodes form a tree",
                node_label(node)
            )));
        }
        let Some(parent) = document.nodes().nth(index) else {
            break;
        };
        above.push(parent);
        at = parents.get(index).copied().flatten();
    }
    Ok(above)
}

impl<'a> SkinLayout<'a> {
    /// The skin's joints parents first, checked (see the file header for what is refused).
    pub(crate) fn of(
        document: &'a gltf::Document,
        skin: &gltf::Skin<'a>,
    ) -> Result<SkinLayout<'a>, AnimError> {
        let label = skin_label(skin);
        let listed: Vec<gltf::Node<'a>> = skin.joints().collect();
        if listed.is_empty() {
            return Err(AnimError(format!("{label} has no joints")));
        }
        if listed.len() > MAX_JOINTS {
            return Err(AnimError(format!(
                "{label} has {} joints, more than the {MAX_JOINTS} a skeleton may have",
                listed.len()
            )));
        }
        // Node index to the joint's index in the skin's list.
        let mut file_of: BTreeMap<usize, usize> = BTreeMap::new();
        let mut names: BTreeMap<&str, usize> = BTreeMap::new();
        for (file, node) in listed.iter().enumerate() {
            let name = node_name(node)?;
            if let Some(first) = names.insert(name, file) {
                return Err(AnimError(format!(
                    "{label} has two joints named \"{name}\" (joints {first} and {file}): a clip \
                 finds its bones by name, so each name must be unique"
                )));
            }
            file_of.insert(node.index(), file);
        }
        let parents = parents_of(document);
        let mut roots = Vec::new();
        for node in &listed {
            let above = ancestors_of(document, &parents, node)?;
            let joint_above = above.iter().position(|a| file_of.contains_key(&a.index()));
            match (joint_above, above.first()) {
                (None, _) => roots.push(node.clone()),
                (Some(0), _) => {}
                (Some(_), Some(between)) => {
                    return Err(AnimError(format!(
                    "{label}: joint \"{}\" hangs under {}, which is not a joint: every joint's \
                     parent must be a joint, or nothing for the root joint",
                    node_name(node)?,
                    node_label(between)
                )))
                }
                (Some(_), None) => {}
            }
        }
        let root = match roots.as_slice() {
            [root] => root.clone(),
            [] => {
                return Err(AnimError(format!(
                    "{label} has no root joint: a skin has one root joint, with every other joint \
                     beneath it"
                )))
            }
            _ => {
                let names: Vec<String> = roots.iter().map(node_label).collect();
                // A file whose mesh has a vertex weighted to no bone is often written with a
                // joint of its own, with no parent, holding that vertex: say so, since the
                // second root is then not the mistake the modeller made.
                return Err(AnimError(format!(
                    "{label} has {} root joints ({}): a skin has one root joint, with every other \
                     joint beneath it (a second root joint beside the skeleton's root often means \
                     a vertex bound to no bone, given a joint of its own: weight every vertex to \
                     a bone of the skeleton)",
                    roots.len(),
                    names.join(", ")
                )));
            }
        };

        // Walk down from the root, children in file order, so each parent is listed first.
        let mut order: Vec<(gltf::Node<'a>, Option<u16>)> = Vec::with_capacity(listed.len());
        let mut stack: Vec<(gltf::Node<'a>, Option<u16>)> = vec![(root.clone(), None)];
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        while let Some((node, parent)) = stack.pop() {
            if !seen.insert(node.index()) {
                continue;
            }
            let index = u16::try_from(order.len())
                .map_err(|_| AnimError(format!("{label} has too many joints")))?;
            let children: Vec<gltf::Node<'a>> = node
                .children()
                .filter(|child| file_of.contains_key(&child.index()))
                .collect();
            stack.extend(children.into_iter().rev().map(|child| (child, Some(index))));
            order.push((node, parent));
        }
        if order.len() != listed.len() {
            return Err(AnimError(format!(
                "{label}: {} of its {} joints are not beneath its root joint \"{}\"",
                listed.len() - order.len(),
                listed.len(),
                node_name(&root)?
            )));
        }
        let near = near_of(skin, &label, &names)?;
        let (order, far_len) = far_first(order, &near, &label)?;
        let mut remap = vec![0u16; listed.len()];
        let mut file_index = Vec::with_capacity(order.len());
        for (index, (node, _)) in order.iter().enumerate() {
            let file = file_of.get(&node.index()).copied().unwrap_or_default();
            if let Some(slot) = remap.get_mut(file) {
                *slot = u16::try_from(index)
                    .map_err(|_| AnimError(format!("{label} has too many joints")))?;
            }
            file_index.push(file);
        }

        let armature = ancestors_of(document, &parents, &root)?;
        let name = match (skin.name(), armature.first().and_then(|node| node.name())) {
            (Some(name), _) | (None, Some(name)) => name.to_string(),
            (None, None) => {
                return Err(AnimError(format!(
                    "{label} needs a name: neither it nor a node above its root joint \"{}\" has \
                 one, and the skeleton is found by that name",
                    node_name(&root)?
                )))
            }
        };
        Ok(SkinLayout {
            label,
            name,
            order,
            far_len,
            file_index,
            remap,
            joint_nodes: file_of.into_keys().collect(),
            armature,
        })
    }

    /// The joints in the skeleton's order, each at its rest placement.
    pub(crate) fn joints(&self) -> Result<Vec<Joint>, AnimError> {
        self.order
            .iter()
            .map(|(node, parent)| {
                Ok(Joint {
                    name: node_name(node)?.to_string(),
                    parent: *parent,
                    rest: rest_of(node, &self.label)?,
                })
            })
            .collect()
    }

    /// The transform of the nodes above the root joint, from the topmost down to the root
    /// joint's parent: `A` in the axis derivation (`gltf_read.rs`).
    pub(crate) fn armature_matrix(&self) -> Mat4 {
        self.armature
            .iter()
            .rev()
            .fold(Mat4::IDENTITY, |above, node| above * local_matrix(node))
    }

    /// The file's inverse bind matrices in the skeleton's order, as the file writes them (in
    /// glTF's axes): identities when the skin has none, as glTF says.
    pub(crate) fn inverse_binds(
        &self,
        skin: &gltf::Skin,
        buffers: &[&[u8]],
    ) -> Result<Vec<Mat4>, AnimError> {
        let label = &self.label;
        let joints = self.order.len();
        let Some(accessor) = skin.inverse_bind_matrices() else {
            return Ok(vec![Mat4::IDENTITY; joints]);
        };
        let what = format!("{label}'s inverse bind matrices");
        let expect = Expect {
            dimensions: Dimensions::Mat4,
            types: &[DataType::F32],
            integers: Integers::Normalised,
            count: Some(joints),
        };
        check_accessor(&accessor, &what, &expect, buffers)?;
        let binds: Vec<Mat4> = gltf::accessor::Iter::<[[f32; 4]; 4]>::new(accessor, |buffer| {
            buffers.get(buffer.index()).copied()
        })
        .ok_or_else(|| AnimError(format!("{what} cannot be read")))?
        .map(|m| Mat4::from_cols_array_2d(&m))
        .collect();
        self.file_index
            .iter()
            .map(|&file| {
                binds.get(file).copied().ok_or_else(|| {
                    AnimError(format!(
                        "{label} lacks the inverse bind matrix of its joint {file}"
                    ))
                })
            })
            .collect()
    }
}

/// Joints in a skeleton's order, each with its parent's index in that order.
type Ordered<'a> = Vec<(gltf::Node<'a>, Option<u16>)>;

/// The nodes the skin's extras name as its near tier (`{"near": [names]}`), by node index; none
/// when the skin has no extras or no `near`. `names` is each joint's name to its index in the
/// skin's list.
fn near_of(
    skin: &gltf::Skin,
    label: &str,
    names: &BTreeMap<&str, usize>,
) -> Result<BTreeSet<usize>, AnimError> {
    let mut near = BTreeSet::new();
    let Some(raw) = skin.extras() else {
        return Ok(near);
    };
    let extras: gltf::json::Value = gltf::json::deserialize::from_str(raw.get())
        .map_err(|e| AnimError(format!("{label}: its extras do not read: {e}")))?;
    let Some(fields) = extras.as_object() else {
        return Err(AnimError(format!(
            "{label}: its extras are {extras}, not an object"
        )));
    };
    let Some(listed) = fields.get("near") else {
        return Ok(near);
    };
    let Some(listed) = listed.as_array() else {
        return Err(AnimError(format!(
            "{label}: its extras' near is {listed}, not a list of the near tier's joint names"
        )));
    };
    let joints: Vec<gltf::Node> = skin.joints().collect();
    for entry in listed {
        let Some(name) = entry.as_str() else {
            return Err(AnimError(format!(
                "{label}: its extras' near holds {entry}, not a joint's name"
            )));
        };
        let node = names
            .get(name)
            .and_then(|&file| joints.get(file))
            .ok_or_else(|| {
                AnimError(format!(
                    "{label}: its extras' near names \"{name}\", but the skin has no joint of \
                     that name"
                ))
            })?;
        if !near.insert(node.index()) {
            return Err(AnimError(format!(
                "{label}: its extras' near names \"{name}\" twice"
            )));
        }
    }
    Ok(near)
}

/// The walk's `order` (parents first, each with its parent's index in it) with the far joints
/// first and the `near` nodes after them, each tier keeping the walk's order, and how many are
/// far. Refuses a near root joint and a far joint whose parent is near, naming both.
fn far_first<'a>(
    order: Ordered<'a>,
    near: &BTreeSet<usize>,
    label: &str,
) -> Result<(Ordered<'a>, usize), AnimError> {
    let is_near = |node: &gltf::Node| near.contains(&node.index());
    for (node, parent) in &order {
        if parent.is_none() && is_near(node) {
            return Err(AnimError(format!(
                "{label}: its extras' near names the root joint \"{}\": a far figure is posed \
                 by its far joints alone, so the root joint is far",
                node_name(node)?
            )));
        }
        let parent = parent.and_then(|p| order.get(usize::from(p)));
        if let Some((parent, _)) = parent.filter(|(p, _)| !is_near(node) && is_near(p)) {
            return Err(AnimError(format!(
                "{label}: far joint \"{}\" hangs under near joint \"{}\": a far figure does \
                 not pose its near joints, so name \"{}\" in the extras' near too, or move it \
                 under a far joint",
                node_name(node)?,
                node_name(parent)?,
                node_name(node)?
            )));
        }
    }
    let far_len = order.iter().filter(|(node, _)| !is_near(node)).count();
    // Each joint's place in the new order: the far ones counted from 0, the near from far_len.
    let mut placed = Vec::with_capacity(order.len());
    let (mut far, mut near_at) = (0usize, far_len);
    for (node, _) in &order {
        let at = if is_near(node) {
            &mut near_at
        } else {
            &mut far
        };
        placed.push(
            u16::try_from(*at).map_err(|_| AnimError(format!("{label} has too many joints")))?,
        );
        *at += 1;
    }
    let mut tiered: Vec<Option<(gltf::Node<'a>, Option<u16>)>> = vec![None; order.len()];
    for ((node, parent), &at) in order.into_iter().zip(&placed) {
        let parent = parent.and_then(|p| placed.get(usize::from(p)).copied());
        if let Some(slot) = tiered.get_mut(usize::from(at)) {
            *slot = Some((node, parent));
        }
    }
    Ok((tiered.into_iter().flatten().collect(), far_len))
}

/// A node's transform relative to its parent, as a matrix.
fn local_matrix(node: &gltf::Node) -> Mat4 {
    Mat4::from_cols_array_2d(&node.transform().matrix())
}

/// A joint's rest placement, refused when it is not finite, when its scale is negative or differs
/// between axes (`scale_problem`), and when the node is written as a matrix that its translation,
/// rotation and scale do not rebuild (a shear, which a bone's placement cannot hold).
fn rest_of(node: &gltf::Node, skin: &str) -> Result<Transform, AnimError> {
    let (translation, rotation, scale) = node.transform().decomposed();
    let (translation, scale) = (Vec3::from_array(translation), Vec3::from_array(scale));
    let rotation = Quat::from_array(rotation);
    let joint = node_label(node);
    let length = rotation.length();
    if !translation.is_finite() || !scale.is_finite() || !(length > 0.0 && length.is_finite()) {
        return Err(AnimError(format!(
            "{skin}: joint {joint} rests at a placement that is not finite numbers"
        )));
    }
    let rotation = rotation / length;
    // A matrix holds a shear that its decomposition drops: rebuild it to see.
    if let gltf::scene::Transform::Matrix { matrix } = node.transform() {
        let written = Mat4::from_cols_array_2d(&matrix);
        let rebuilt = Mat4::from_scale_rotation_translation(scale, rotation, translation);
        if !written.abs_diff_eq(rebuilt, MATRIX_TOLERANCE) {
            return Err(AnimError(format!(
                "{skin}: joint {joint} is written as a matrix with a shear, which a bone cannot \
                 hold: export its placement as translation, rotation and one scale"
            )));
        }
    }
    // After the shear check, so a sheared matrix (whose columns' lengths also differ) is named
    // for its shear.
    if let Some(why) = scale_problem(scale) {
        return Err(AnimError(format!(
            "{skin}: joint {joint} has the rest {why}"
        )));
    }
    Ok(Transform {
        translation,
        rotation,
        scale,
    })
}
