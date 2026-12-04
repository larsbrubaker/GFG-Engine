// The triangles of a `.glb` file as a bake reads them (`reduce.rs`, `meshy_shape_kept.rs`, and a
// game's own bakes, such as a collision bake): every triangle-list primitive of the default
// scene's nodes, depth first in file order, each node's transform baked in and glTF's Y-up axes
// turned to a game's Z-up ones ((x, y, z) becomes (x, -z, y)), the conventions a game's renderer
// reads a mesh by, so what is measured lies where the model is drawn.
//
// A game may mark nodes (`NodeMarks`): a hinged part (`part:<name>`, a door's leaf), read like
// any other node at the pose it was baked in, the run of triangles it and the nodes under it give
// recorded under its name (`Soup::parts`); and a walk surface (`walk:<name>`), whose run is
// recorded under its name (`Soup::walks`). What a mark is, and which names are good, is the
// game's rule: `read_triangles` reads with none (`NoMarks`), `read_marked_triangles` with the
// game's. Refused here, for marks the game gives: a walk node inside a part (a sheet does not
// move), inside another walk node, or named twice, and a part inside a walk node (its leaf would
// be baked into a sheet that never moves); a part inside a part is the game's own check to make.
// A node whose transform mirrors (a negative determinant, as a piece copied with a negative scale
// has) turns its triangles' facing inside out, so each of its triangles is re-wound as it is
// read: a mirrored closed solid must still read as a solid, never as a hole. Only positions and
// indices are read: a renderer's reader also decodes textures and needs the GPU crate, which
// this tool never links.
//
// Every `.glb` this tool reads is parsed by `parse`, which is gfg-anim's `parse_glb` and
// `glb_buffers`, the parse a game's loader uses: the bake and the game agree on a file's nodes
// (a node with two parents, a loop, an index past its list are refused there in the loader's
// words), and no damaged file panics the glTF crate. Each accessor is checked with
// `gfg_anim::check_accessor` before it is read, as the loader checks it (`POSITION` three
// floats, the indices plain `u8`, `u16` or `u32`, inside their buffer).

use gfg_anim::{check_accessor, glb_buffers, parse_glb, Expect, Integers};
use glam::{Mat4, Vec3};
use gltf::accessor::{DataType, Dimensions};

use crate::{ArtError, Result};

/// Triangles in game axes: corners, and three corner indices per triangle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Soup {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Each marked part's name and the triangles (not corner indices) it gives, in file order.
    pub parts: Vec<(String, std::ops::Range<usize>)>,
    /// Each walk node's name (after `walk:`) and the triangles it gives, in file order.
    pub walks: Vec<(String, std::ops::Range<usize>)>,
}

/// How a game marks a node: the hinged part's or the walk surface's name a node's own name gives,
/// None for a node that is not one, or why the mark is malformed.
pub trait NodeMarks {
    /// The part `node` marks (`part:<name>`, by the game's rule).
    fn part<'n>(&self, node: &'n str) -> std::result::Result<Option<&'n str>, String>;
    /// The walk surface `node` marks (`walk:<name>`, by the game's rule).
    fn walk<'n>(&self, node: &'n str) -> std::result::Result<Option<&'n str>, String>;
}

/// No marks: every node is read as plain triangles.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMarks;

impl NodeMarks for NoMarks {
    fn part<'n>(&self, _node: &'n str) -> std::result::Result<Option<&'n str>, String> {
        Ok(None)
    }
    fn walk<'n>(&self, _node: &'n str) -> std::result::Result<Option<&'n str>, String> {
        Ok(None)
    }
}

/// A point or direction in glTF's Y-up axes, in the game's Z-up ones.
pub fn to_game(v: Vec3) -> [f32; 3] {
    [v.x, -v.z, v.y]
}

/// The `.glb` in `bytes` parsed as the game's loader parses it (`gfg_anim::parse_glb`), each
/// refusal naming the file `name`; `buffers` gives the bytes of its buffers.
pub fn parse(bytes: &[u8], name: &str) -> Result<gltf::Gltf> {
    parse_glb(bytes).map_err(|e| ArtError::new(format!("{name}: {e}")))
}

/// The bytes of each of `gltf`'s buffers (`gfg_anim::glb_buffers`), refusing one outside the
/// file, naming the file `name`.
pub fn buffers<'g>(gltf: &'g gltf::Gltf, name: &str) -> Result<Vec<&'g [u8]>> {
    glb_buffers(gltf).map_err(|e| ArtError::new(format!("{name}: {e}")))
}

/// Refuses, naming the file `name`, an accessor `check_accessor` refuses for `expect`, or one
/// with no buffer view (which glTF reads as zeros, and no mesh is).
fn checked(
    accessor: &gltf::Accessor,
    what: &str,
    expect: &Expect,
    buffers: &[&[u8]],
    name: &str,
) -> Result<()> {
    let what = format!("a primitive's {what}");
    check_accessor(accessor, &what, expect, buffers)
        .map_err(|e| ArtError::new(format!("{name}: {e}")))?;
    if accessor.view().is_none() {
        return Err(ArtError::new(format!(
            "{name}: {what} have no buffer view: export the mesh with its data"
        )));
    }
    Ok(())
}

/// Reads a `.glb`'s triangles with no marks; `name` says which file in errors.
pub fn read_triangles(bytes: &[u8], name: &str) -> Result<Soup> {
    read_marked_triangles(bytes, name, &NoMarks)
}

/// Reads a `.glb`'s triangles, recording the runs of the nodes `marks` marks; `name` says which
/// file in errors.
pub fn read_marked_triangles(bytes: &[u8], name: &str, marks: &dyn NodeMarks) -> Result<Soup> {
    let fail = |why: String| ArtError::new(format!("{name}: {why}"));
    let gltf = parse(bytes, name)?;
    let buffers = buffers(&gltf, name)?;
    let scene = gltf
        .document
        .default_scene()
        .or_else(|| gltf.document.scenes().next())
        .ok_or_else(|| fail("it has no scene".to_string()))?;
    let mut soup = Soup::default();
    // Each node with the part and the walk surface it lies in, if any: its own node, or one
    // above it.
    let mut stack: Vec<(gltf::Node, Mat4, Option<usize>, Option<usize>)> = scene
        .nodes()
        .map(|node| (node, Mat4::IDENTITY, None, None))
        .collect();
    stack.reverse();
    while let Some((node, parent, outer, outer_walk)) = stack.pop() {
        let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        let marked = match node.name() {
            Some(name) => marks.part(name).map_err(fail)?,
            None => None,
        };
        let part = match (outer, marked) {
            (Some(outer), _) => Some(outer),
            (None, Some(name)) => {
                if let Some(w) = outer_walk {
                    return Err(fail(format!(
                        "the part node \"part:{name}\" is inside the walk node \"walk:{}\": a \
                         part moves and a walk surface does not, so lay the part outside it",
                        soup.walks[w].0
                    )));
                }
                let at = soup.indices.len() / 3;
                soup.parts.push((name.to_string(), at..at));
                Some(soup.parts.len() - 1)
            }
            (None, None) => None,
        };
        let walk_mark = match node.name() {
            Some(name) => marks.walk(name).map_err(fail)?,
            None => None,
        };
        let walk = match (walk_mark, outer, outer_walk) {
            (Some(name), Some(p), _) => {
                return Err(fail(format!(
                    "the walk node \"walk:{name}\" is inside the part \"part:{}\": a walk \
                     surface does not move, so lay it outside every part",
                    soup.parts[p].0
                )))
            }
            (Some(name), None, Some(w)) => {
                return Err(fail(format!(
                    "the walk node \"walk:{name}\" is inside the walk node \"walk:{}\": walk \
                     nodes do not nest",
                    soup.walks[w].0
                )))
            }
            (Some(name), None, None) => {
                if soup.walks.iter().any(|(n, _)| n == name) {
                    return Err(fail(format!(
                        "two nodes are named \"walk:{name}\": each walk surface's name is used \
                         once"
                    )));
                }
                let at = soup.indices.len() / 3;
                soup.walks.push((name.to_string(), at..at));
                Some(soup.walks.len() - 1)
            }
            (None, _, w) => w,
        };
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    return Err(fail(format!(
                        "a primitive is drawn as {:?}: only triangle lists are read",
                        primitive.mode()
                    )));
                }
                let position = primitive
                    .get(&gltf::Semantic::Positions)
                    .ok_or_else(|| fail("a primitive has no positions".to_string()))?;
                let floats = Expect {
                    dimensions: Dimensions::Vec3,
                    types: &[DataType::F32],
                    integers: Integers::Plain,
                    count: None,
                };
                checked(&position, "POSITION", &floats, &buffers, name)?;
                if let Some(indices) = primitive.indices() {
                    let whole = Expect {
                        dimensions: Dimensions::Scalar,
                        types: &[DataType::U8, DataType::U16, DataType::U32],
                        integers: Integers::Plain,
                        count: None,
                    };
                    checked(&indices, "indices", &whole, &buffers, name)?;
                }
                let reader = primitive.reader(|buffer| buffers.get(buffer.index()).copied());
                let positions: Vec<[f32; 3]> = reader
                    .read_positions()
                    .ok_or_else(|| fail("a primitive has no positions".to_string()))?
                    .collect();
                let indices: Vec<u32> = match reader.read_indices() {
                    Some(indices) => indices.into_u32().collect(),
                    None => (0..positions.len() as u32).collect(),
                };
                if let Some(bad) = indices.iter().find(|&&i| i as usize >= positions.len()) {
                    return Err(fail(format!(
                        "index {bad} is past the primitive's {} vertices",
                        positions.len()
                    )));
                }
                if !indices.len().is_multiple_of(3) {
                    return Err(fail(format!(
                        "a primitive has {} indices, not a whole number of triangles",
                        indices.len()
                    )));
                }
                let base = soup.positions.len() as u32;
                soup.positions.extend(
                    positions
                        .iter()
                        .map(|&p| to_game(transform.transform_point3(Vec3::from_array(p)))),
                );
                let mirrored = transform.determinant() < 0.0;
                for tri in indices.as_chunks::<3>().0 {
                    let [a, b, c] = tri.map(|i| base + i);
                    soup.indices
                        .extend(if mirrored { [a, c, b] } else { [a, b, c] });
                }
                if let Some(part) = part {
                    soup.parts[part].1.end = soup.indices.len() / 3;
                }
                if let Some(walk) = walk {
                    soup.walks[walk].1.end = soup.indices.len() / 3;
                }
            }
        }
        let children: Vec<_> = node
            .children()
            .map(|child| (child, transform, part, walk))
            .collect();
        stack.extend(children.into_iter().rev());
    }
    if soup.indices.is_empty() {
        return Err(fail("it has no triangles".to_string()));
    }
    Ok(soup)
}
