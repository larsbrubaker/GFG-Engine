//! A big mesh, a whole place's ground, cut into patches a few metres across, so that only those in
//! view are drawn: a phone is as slow at a triangle it never shows as at one it does.

use std::ops::Range;

use glam::{Mat4, Vec3, Vec4};

use crate::mesh::Mesh;

/// Triangles from which it is worth asking whether a mesh is in view, and from which cutting it is.
const SOME: usize = 2_000;
const BIG: usize = 20_000;
/// A patch's side, metres.
const SIDE: f32 = 5.0;

/// Triangles close together: which of the mesh's indices, and the box they are in.
pub(crate) struct Patch {
    indices: Range<u32>,
    low: Vec3,
    high: Vec3,
}

/// The mesh's indices, patch by patch, and the patches: one of it all if it is not big, none if it
/// is small.
pub(crate) fn cut(mesh: &Mesh) -> (Vec<u32>, Vec<Patch>) {
    let at = |i: u32| Vec3::from(mesh.vertices[i as usize].pos);
    let patch = |indices: Range<u32>, of: &[[u32; 3]]| {
        let corners = || of.iter().flatten().map(|i| at(*i));
        Patch {
            indices,
            low: corners().fold(Vec3::INFINITY, Vec3::min),
            high: corners().fold(Vec3::NEG_INFINITY, Vec3::max),
        }
    };
    let triangles = mesh.indices.as_chunks::<3>().0;
    if triangles.len() < BIG {
        let whole = patch(0..mesh.indices.len() as u32, triangles);
        let some = triangles.len() >= SOME;
        return (
            mesh.indices.clone(),
            some.then_some(whole).into_iter().collect(),
        );
    }
    let cell = |t: &[u32; 3]| (at(t[0]) / SIDE).floor().as_ivec3().to_array();
    let mut all = triangles.to_vec();
    // Triangles of one patch stay in the order they came, which is how neighbours share corners.
    all.sort_by_cached_key(|t| cell(t));
    let mut patches: Vec<Patch> = Vec::new();
    let mut from = 0;
    for run in all.chunk_by(|a, b| cell(a) == cell(b)) {
        let to = from + run.len() as u32 * 3;
        patches.push(patch(from..to, run));
        from = to;
    }
    (all.into_flattened(), patches)
}

/// The runs of indices to draw to see everything `view` can of the patches: neighbours in one.
pub(crate) fn seen(patches: &[Patch], view: Mat4) -> Vec<Range<u32>> {
    let mut runs: Vec<Range<u32>> = Vec::new();
    for p in patches.iter().filter(|p| is_seen(p, view)) {
        match runs.last_mut() {
            Some(last) if last.end == p.indices.start => last.end = p.indices.end,
            _ => runs.push(p.indices.clone()),
        }
    }
    runs
}

/// Whether any of the patch's box may be in view: not when all of it is past one side.
fn is_seen(p: &Patch, view: Mat4) -> bool {
    let corners: [Vec4; 8] = std::array::from_fn(|i| {
        let pick = |bit: usize, low: f32, high: f32| if i & bit == 0 { low } else { high };
        view * Vec4::new(
            pick(1, p.low.x, p.high.x),
            pick(2, p.low.y, p.high.y),
            pick(4, p.low.z, p.high.z),
            1.0,
        )
    });
    let past = |side: fn(&Vec4) -> bool| corners.iter().all(side);
    !(past(|c| c.x < -c.w)
        || past(|c| c.x > c.w)
        || past(|c| c.y < -c.w)
        || past(|c| c.y > c.w)
        || past(|c| c.z < 0.0)
        || past(|c| c.z > c.w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Material;

    /// A sheet of `n` by `n` squares, each 0.2 across.
    fn sheet(n: u32) -> Mesh {
        let mut m = Mesh::new();
        for i in 0..(n + 1) * (n + 1) {
            let at = Vec3::new((i % (n + 1)) as f32, (i / (n + 1)) as f32, 0.0) * 0.2;
            m.vertex(at, Vec3::Z, at, (Material::Stone, Vec3::ONE));
        }
        for y in 0..n {
            for x in 0..n {
                let a = y * (n + 1) + x;
                m.indices
                    .extend([a, a + 1, a + n + 2, a, a + n + 2, a + n + 1]);
            }
        }
        m
    }

    #[test]
    fn nothing_in_view_is_left_out_and_most_of_the_rest_is() {
        let m = sheet(200);
        let (indices, patches) = cut(&m);
        let sorted = |all: &[u32]| {
            let mut all = all.as_chunks::<3>().0.to_vec();
            all.sort();
            all
        };
        assert_eq!(sorted(&indices), sorted(&m.indices), "every triangle, once");
        let eye = Vec3::new(20.0, 17.0, 9.0);
        let views = [
            Mat4::perspective_rh(0.7, 1.8, 0.1, 100.0)
                * Mat4::look_at_rh(eye, Vec3::new(20.0, 20.0, 0.0), Vec3::Y),
            Mat4::orthographic_rh(10.0, 18.0, 10.0, 18.0, -40.0, 40.0),
        ];
        for view in views {
            let runs = seen(&patches, view);
            let drawn: usize = runs.iter().map(|r| r.len()).sum();
            assert!(drawn > 0 && drawn < indices.len() / 3, "{drawn}");
            for (i, t) in indices.as_chunks::<3>().0.iter().enumerate() {
                let inside = t.iter().any(|v| {
                    let p = view * Vec3::from(m.vertices[*v as usize].pos).extend(1.0);
                    p.x.abs() <= p.w && p.y.abs() <= p.w && p.z >= 0.0 && p.z <= p.w
                });
                let at = i as u32 * 3;
                assert!(!inside || runs.iter().any(|r| r.contains(&at)), "{t:?}");
            }
        }
    }

    #[test]
    fn a_small_mesh_is_left_whole() {
        for (n, count) in [(20, 0), (50, 1)] {
            let m = sheet(n);
            let (indices, patches) = cut(&m);
            assert!(patches.len() == count && indices == m.indices);
            assert!(patches.iter().all(|p| p.indices.len() == indices.len()));
        }
    }
}
