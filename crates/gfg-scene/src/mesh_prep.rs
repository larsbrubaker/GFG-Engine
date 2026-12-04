//! Readying triangles for the GPU, on the CPU: the tangent frame a normal map is read in
//! (`compute_tangents`, for a part whose file gives none), the splitting of a primitive too big
//! for 16-bit indices into pieces that each fit (`split_for_u16`), and the directions the
//! outline pass pushes each corner along (`outline_normals`). `model` calls the first two when a
//! model loads; `shape` and `model_gpu` call the last when a mesh is uploaded. None touches the
//! GPU, so all test without one.
//!
//! Outline normals: the outline is the mesh drawn again, its back faces only, each corner pushed
//! out along a direction. Pushed along its shading normal, a hard edge tears open (a box
//! corner's three vertices go three ways, leaving a gap in the hull). So every vertex at one
//! position gets the same direction: the sum of the distinct shading normals found there, made
//! unit length. Distinct, so a seam's copies of one normal (a round shape's closing column, a
//! UV seam) count once. Where they cancel (a sheet with no thickness) a vertex keeps its own.
//!
//! Tangents follow glTF's convention: the tangent points along increasing u, and
//! `cross(normal, tangent) * w` along the image's up, which is decreasing v (glTF's v runs down
//! the image); a normal map's green is that up. Each triangle's tangent and bitangent come from
//! its edges and their UV differences, summed at its corners in index order (the same result on
//! every machine), then made perpendicular to the corner's normal and unit length. A corner whose
//! triangles all have degenerate UVs gets any unit vector perpendicular to its normal, so a flat
//! normal map still reads as the plain normal there. This is not MikkTSpace: on a flat quad they
//! agree, but a smooth curved mesh baked in MikkTSpace should be exported with its tangents.
//!
//! The 16-bit limit: WebGL2 always restarts a primitive at index 65535 (0xFFFF), so a piece holds
//! at most `MAX_PIECE_VERTICES` (65535) vertices, indices 0 to 65534. A primitive within that is
//! one piece, its vertices as they are; a larger one is cut, in triangle order, into pieces that
//! each carry the vertices their triangles use (a vertex shared across a cut is copied into both).

use std::collections::BTreeMap;

use glam::Vec3;

use crate::model::ModelVertex;

/// One outline direction per vertex (see the header): every vertex within 0.1 mm of another
/// gets the same, the unit sum of the distinct shading normals there, in first-seen order (the
/// same result on every machine).
pub fn outline_normals(positions: &[[f32; 3]], normals: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let key = |v: [f32; 3], scale: f32| v.map(|c| (c * scale).round() as i64);
    // Per welded position: the distinct normals seen there (by a 1/1000 key) and their sum.
    let mut at: BTreeMap<[i64; 3], (Vec<[i64; 3]>, Vec3)> = BTreeMap::new();
    for (p, n) in positions.iter().zip(normals) {
        let (seen, sum) = at.entry(key(*p, 1e4)).or_default();
        let nk = key(*n, 1e3);
        if !seen.contains(&nk) {
            seen.push(nk);
            *sum += Vec3::from_array(*n);
        }
    }
    positions
        .iter()
        .zip(normals)
        .map(|(p, n)| {
            let own = Vec3::from_array(*n).normalize_or(Vec3::Z);
            let summed = at.get(&key(*p, 1e4)).map_or(Vec3::ZERO, |(_, sum)| *sum);
            if summed.length_squared() > 1e-6 {
                summed.normalize().to_array()
            } else {
                own.to_array()
            }
        })
        .collect()
}

/// The most vertices one piece of a model may index with 16 bits, 0xFFFF being WebGL2's
/// primitive restart.
pub const MAX_PIECE_VERTICES: usize = 0xFFFF;

/// Fills each vertex's `tangent` (xyz unit, w the handedness, ±1) from the triangles `indices`
/// lists. Indices past the end are skipped (`model` refuses them before this is called).
pub fn compute_tangents(vertices: &mut [ModelVertex], indices: &[u32]) {
    let mut tangents = vec![Vec3::ZERO; vertices.len()];
    let mut bitangents = vec![Vec3::ZERO; vertices.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|i| i as usize);
        let (Some(va), Some(vb), Some(vc)) = (vertices.get(a), vertices.get(b), vertices.get(c))
        else {
            continue;
        };
        let p = Vec3::from_array(va.position);
        let e1 = Vec3::from_array(vb.position) - p;
        let e2 = Vec3::from_array(vc.position) - p;
        let du1 = vb.uv[0] - va.uv[0];
        let du2 = vc.uv[0] - va.uv[0];
        // Image up is decreasing v.
        let dv1 = va.uv[1] - vb.uv[1];
        let dv2 = va.uv[1] - vc.uv[1];
        let r = du1 * dv2 - du2 * dv1;
        if r.abs() < 1e-12 {
            continue;
        }
        let tangent = (e1 * dv2 - e2 * dv1) / r;
        let bitangent = (e2 * du1 - e1 * du2) / r;
        for i in [a, b, c] {
            tangents[i] += tangent;
            bitangents[i] += bitangent;
        }
    }
    for ((vertex, t), b) in vertices.iter_mut().zip(&tangents).zip(&bitangents) {
        vertex.tangent = frame_tangent(Vec3::from_array(vertex.normal), *t, *b);
    }
}

/// A unit tangent perpendicular to `n` from the summed `t`, with the handedness `b` gives.
fn frame_tangent(n: Vec3, t: Vec3, b: Vec3) -> [f32; 4] {
    let along = (t - n * n.dot(t)).normalize_or_zero();
    let along = if along == Vec3::ZERO {
        n.any_orthonormal_vector()
    } else {
        along
    };
    let w = if n.cross(along).dot(b) < 0.0 {
        -1.0
    } else {
        1.0
    };
    [along.x, along.y, along.z, w]
}

/// Whether a tangent read from a file can make a frame with `normal`: not zero and not along it.
pub fn usable_tangent(tangent: [f32; 4], normal: [f32; 3]) -> bool {
    let t = Vec3::new(tangent[0], tangent[1], tangent[2]);
    let n = Vec3::from_array(normal);
    t.length_squared() > 1e-12 && t.cross(n).length_squared() > 1e-6 * t.length_squared()
}

/// Replaces the file's tangents that cannot make a frame (`usable_tangent`) with computed ones;
/// the rest stay the file's.
pub fn mend_tangents(vertices: &mut [ModelVertex], indices: &[u32]) {
    if vertices.iter().all(|v| usable_tangent(v.tangent, v.normal)) {
        return;
    }
    let mut computed = vertices.to_vec();
    compute_tangents(&mut computed, indices);
    for (vertex, mended) in vertices.iter_mut().zip(&computed) {
        if !usable_tangent(vertex.tangent, vertex.normal) {
            vertex.tangent = mended.tangent;
        }
    }
}

/// `vertices` and the triangles `indices` lists, as pieces that each index with 16 bits (see
/// the header). Every index must be inside `vertices` and the count whole triangles (`model`
/// refuses anything else first); a triangle with a corner past the end is skipped.
pub fn split_for_u16<V: Copy>(vertices: &[V], indices: &[u32]) -> Vec<(Vec<V>, Vec<u16>)> {
    if vertices.len() <= MAX_PIECE_VERTICES {
        let narrow = indices
            .iter()
            .filter(|&&i| (i as usize) < vertices.len())
            .map(|&i| i as u16)
            .collect();
        return vec![(vertices.to_vec(), narrow)];
    }
    // `local[v]` is v's index in the piece being built when `stamp[v]` is that piece's number.
    let mut local = vec![0u16; vertices.len()];
    let mut stamp = vec![usize::MAX; vertices.len()];
    let mut pieces: Vec<(Vec<V>, Vec<u16>)> = Vec::new();
    let mut piece: (Vec<V>, Vec<u16>) = (Vec::new(), Vec::new());
    for triangle in indices.as_chunks::<3>().0 {
        if triangle.iter().any(|&i| i as usize >= vertices.len()) {
            continue;
        }
        let number = pieces.len();
        let new = triangle
            .iter()
            .enumerate()
            .filter(|&(k, &i)| stamp[i as usize] != number && !triangle[..k].contains(&i))
            .count();
        if piece.0.len() + new > MAX_PIECE_VERTICES {
            pieces.push(std::mem::take(&mut piece));
        }
        let number = pieces.len();
        for &i in triangle {
            let i = i as usize;
            if stamp[i] != number {
                stamp[i] = number;
                local[i] = piece.0.len() as u16;
                piece.0.push(vertices[i]);
            }
            piece.1.push(local[i]);
        }
    }
    if !piece.1.is_empty() {
        pieces.push(piece);
    }
    pieces
}
