// Whether a model Meshy repainted (`meshy_retexture.rs`) kept the surface of the original it was
// asked to paint. The recipe's `fit` points (`meshy_fit.rs`) and the item's clearance through a
// body's gaits were measured on the generation's mesh, so a repaint that moved the surface would
// quietly put the item somewhere else in the hand: it is refused before it is recorded.
//
// Both files' triangles are read as every bake reads them (`glb::read_triangles`, the game's
// Z-up axes), and every position must be a finite number, or the file is refused naming the
// corner: the bounds and the distances below would pass over one that is not. Each is then
// normalised as the bake normalises an item (`art/blender/bake_meshy.py`'s `normalised`), at the
// item's real size: scaled so its longest extent along its own principal axes is the recipe's
// `longest_side_m` (`principal_extent`, the bake's mean, covariance, Jacobi rotations and
// projections in the same fixed order over the file's vertices, so an item lying diagonally is
// measured at its real length too) and moved so the centre of its axis-aligned bounds is the
// origin. A model that differs from the original only by a uniform scale and a translation
// normalises exactly onto it; one turned besides does not, and is refused, which is right, since
// the bake would then place it in another frame. The two-way surface deviation is solidmesh's
// `surface_deviation`, as `reduce.rs` measures a reduction: every corner and an even lattice
// over each surface, each sample's distance to the other surface. Farther than
// `SHAPE_KEPT_BOUND_M` anywhere is refused, naming the distance. A file (either one) whose mesh
// is compressed or quantized (Draco, meshopt, `KHR_mesh_quantization`), which this tool's reader
// does not decode, is refused saying so, never measured wrongly.

use serde_json::Value;
use solidmesh_mesh::mesh_distance::{surface_deviation, DEFAULT_SAMPLES_PER_SURFACE};
use solidmesh_mesh::Mesh;

use crate::glb::read_triangles;

/// The farthest a repainted model's surface may lie from its original's, in metres at the item's
/// real size, both ways: 0.1 mm, far under the fit's millimetre gaps, and far over the rounding
/// of a mesh written again in 32-bit floats.
pub const SHAPE_KEPT_BOUND_M: f64 = 0.0001;

/// The glTF extensions that store a mesh's positions in a form this tool's reader does not
/// decode.
const UNREAD_MESH_EXTENSIONS: [&str; 4] = [
    "KHR_draco_mesh_compression",
    "EXT_meshopt_compression",
    "KHR_meshopt_compression",
    "KHR_mesh_quantization",
];

/// The percentile solidmesh reports beside the largest distance; only the largest is held here.
const PERCENTILE: f64 = 0.99;

/// Why the repainted model `painted` (named `name`) is not the surface of `original`, if it is
/// not, both normalised to `longest_side_m`: farther apart than `SHAPE_KEPT_BOUND_M`, or a file
/// whose mesh cannot be read.
pub fn shape_kept_problem(
    original: &[u8],
    painted: &[u8],
    longest_side_m: f64,
    name: &str,
) -> Option<String> {
    for (bytes, which) in [(original, "the original"), (painted, name)] {
        if let Some(extension) = unread_extension(bytes) {
            return Some(format!(
                "{which} stores its mesh with {extension}, which this tool's reader does not \
                 decode: the two surfaces cannot be measured against each other"
            ));
        }
    }
    let original = match normalised(original, longest_side_m, "the original") {
        Ok(mesh) => mesh,
        Err(why) => return Some(why),
    };
    let painted = match normalised(painted, longest_side_m, name) {
        Ok(mesh) => mesh,
        Err(why) => return Some(why),
    };
    let measured = surface_deviation(&original, &painted, DEFAULT_SAMPLES_PER_SURFACE, PERCENTILE);
    // Every position was checked finite in `normalised`, so every distance is a number.
    let within = measured.max <= SHAPE_KEPT_BOUND_M;
    (!within).then(|| {
        format!(
            "{name}'s surface lies {:.3} mm from the original's at the item's real size (both \
             scaled so the longest extent along its principal axes is {longest_side_m} m, and \
             centred), over the {:.1} mm a \
             repaint may move it: Meshy changed the mesh, and the recipe's fit points were \
             measured on the generation's mesh, so they would need measuring again",
            measured.max * 1000.0,
            SHAPE_KEPT_BOUND_M * 1000.0
        )
    })
}

/// The first extension of `UNREAD_MESH_EXTENSIONS` the `.glb` `bytes` uses, read from its JSON
/// chunk, if any.
fn unread_extension(bytes: &[u8]) -> Option<&'static str> {
    let length = bytes
        .get(12..16)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)?;
    if bytes.get(16..20) != Some(b"JSON") {
        return None;
    }
    let json: Value = serde_json::from_slice(bytes.get(20..20 + length)?).ok()?;
    let used: Vec<&str> = ["extensionsUsed", "extensionsRequired"]
        .iter()
        .filter_map(|field| json[*field].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    UNREAD_MESH_EXTENSIONS
        .into_iter()
        .find(|extension| used.contains(extension))
}

/// The triangles of the `.glb` `bytes` (named `name`) as solidmesh's mesh, scaled so their
/// longest extent along their own principal axes is `longest_side_m` and moved so the centre of
/// their bounds is the origin; refused for a position that is not a finite number.
fn normalised(bytes: &[u8], longest_side_m: f64, name: &str) -> Result<Mesh, String> {
    let soup = read_triangles(bytes, name).map_err(|e| e.to_string())?;
    if soup.indices.is_empty() {
        return Err(format!("{name} has no triangles to measure"));
    }
    if let Some((at, p)) = soup
        .positions
        .iter()
        .enumerate()
        .find(|(_, p)| !p.iter().all(|v| v.is_finite()))
    {
        return Err(format!(
            "{name}'s corner {at} is at {p:?}, which is not a finite number: its surface cannot \
             be measured"
        ));
    }
    let points: Vec<[f64; 3]> = soup.positions.iter().map(|p| p.map(f64::from)).collect();
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for p in &points {
        for axis in 0..3 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    }
    let extent = principal_extent(&points);
    if !(extent.is_finite() && extent > 0.0) {
        return Err(format!(
            "{name} has no extent above 0 along its principal axes ({extent}): its surface \
             cannot be measured"
        ));
    }
    let scale = longest_side_m / extent;
    let centre = [0, 1, 2].map(|a| (low[a] + high[a]) * 0.5);
    let vertices: Vec<f64> = points
        .iter()
        .flat_map(|p| [0, 1, 2].map(|a| (p[a] - centre[a]) * scale))
        .collect();
    let faces = soup
        .indices
        .iter()
        .map(|&i| i32::try_from(i))
        .collect::<std::result::Result<Vec<i32>, _>>()
        .map_err(|_| format!("{name} has more vertices than the measure indexes"))?;
    Ok(Mesh::from_arrays(&vertices, &faces))
}

/// The eigenvectors of the symmetric 3x3 `m` (rows), as the columns of the returned rows, by
/// cyclic Jacobi rotations in a fixed order, as the bake finds them (`symmetric_axes`), so the
/// answer is the same on every machine.
fn symmetric_axes(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2];
        let diagonal = a[0][0] * a[0][0] + a[1][1] * a[1][1] + a[2][2] * a[2][2];
        if off <= 1e-30 * diagonal {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let sign = if theta >= 0.0 { 1.0 } else { -1.0 };
            let t = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in a.iter_mut() {
                let (kp, kq) = (row[p], row[q]);
                row[p] = c * kp - s * kq;
                row[q] = s * kp + c * kq;
            }
            let (row_p, row_q) = (a[p], a[q]);
            a[p] = [0, 1, 2].map(|k| c * row_p[k] - s * row_q[k]);
            a[q] = [0, 1, 2].map(|k| s * row_p[k] + c * row_q[k]);
            for row in v.iter_mut() {
                let (kp, kq) = (row[p], row[q]);
                row[p] = c * kp - s * kq;
                row[q] = s * kp + c * kq;
            }
        }
    }
    v
}

/// The longest extent of `points` along their own principal axes, as the bake measures an item
/// (`principal_extent`): the mean, the covariance and the projections summed in vertex order.
/// An item square to the axes measures as its box's longest side.
fn principal_extent(points: &[[f64; 3]]) -> f64 {
    let count = points.len() as f64;
    let mut mean = [0.0; 3];
    for p in points {
        for k in 0..3 {
            mean[k] += p[k];
        }
    }
    let mean = mean.map(|m| m / count);
    let mut cov = [[0.0; 3]; 3];
    for p in points {
        let d = [0, 1, 2].map(|k| p[k] - mean[k]);
        for r in 0..3 {
            for c in r..3 {
                cov[r][c] += d[r] * d[c];
            }
        }
    }
    cov[1][0] = cov[0][1];
    cov[2][0] = cov[0][2];
    cov[2][1] = cov[1][2];
    let axes = symmetric_axes(cov);
    let mut longest = 0.0f64;
    for ax in [0, 1, 2].map(|k| axes.map(|row| row[k])) {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for p in points {
            let along =
                (p[0] - mean[0]) * ax[0] + (p[1] - mean[1]) * ax[1] + (p[2] - mean[2]) * ax[2];
            low = low.min(along);
            high = high.max(along);
        }
        longest = longest.max(high - low);
    }
    longest
}
