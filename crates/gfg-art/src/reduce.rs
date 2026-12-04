// `gfg-art reduce`: a generated item's full-detail model
// brought down to a game mesh of a given triangle count by solidmesh's quadric reducer, checked,
// and written as a geometry-only `.glb` for the bake that puts textures on it.
//
// In order: every triangle of the `.glb` is read with its node transforms applied (`glb.rs`, the
// reader the collision bake uses, in the game's Z-up axes); corners at exactly equal positions are
// welded (`topology.rs`), because a generated model splits its vertices along UV seams and a
// reducer working on the split mesh tears it open along them. A position that is not a finite
// number is refused first, naming it, since it would make every measure below meaningless. The
// welded mesh must then be closed, manifold and wound one way (no edge run the same way by both
// its triangles), or it is refused naming what is wrong, since the reducer keeps a mesh's
// shape but cannot mend one. solidmesh reduces it (`Mesh::reduced_to_triangle_count` placing
// each kept vertex where the quadric puts it, its distance guard holding the result close to the
// original both ways), and the result is checked as the input
// was, closed, manifold, wound one way and in as many shells, with every position a finite
// number, and measured against the original by solidmesh's `surface_deviation`: each surface
// sampled evenly over its area (every vertex and edge included), each sample's distance to the
// other surface, both ways pooled, as the largest and the area-weighted 99th percentile, in
// percent of the original's largest bounding-box side. A largest deviation over the tolerance,
// or one that is not a number, is refused, naming it.
// Only then is the `.glb` made (`glb_write.rs`), in the input's own axes and units.
//
// Everything here is f64 or the file's own f32 positions in a fixed order, and solidmesh's
// reducer gives the same mesh for the same input on every machine, so the same model and count
// give the same bytes. Nothing is written until every check has passed; `cli.rs` writes the file
// and times the run.

use solidmesh_mesh::mesh_distance::{surface_deviation, DEFAULT_SAMPLES_PER_SURFACE};
use solidmesh_mesh::Mesh;

use crate::glb::read_triangles;
use crate::glb_write::write_geometry_glb;
use crate::topology::{shape, weld, Shape, Welded};
use crate::{ArtError, Result};

/// The fewest triangles a reduced mesh may be asked for: a tetrahedron, the smallest closed one.
pub const MIN_TRIANGLES: usize = 4;

/// The generator a reduced `.glb` names.
pub const GENERATOR: &str = "gfg-art reduce";

/// What a reduction is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReduceRequest {
    /// The triangle count to reduce to.
    pub triangles: usize,
    /// The largest deviation allowed, as a percent of the original's largest bounding-box side.
    pub tolerance: f64,
}

/// The percentile of the pooled sample distances the tool reports beside the largest.
const PERCENTILE: f64 = 0.99;

/// What a reduction found and made.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReduceReport {
    /// The input's triangles as read, before welding.
    pub input_triangles: usize,
    /// The input's vertices after welding.
    pub welded_vertices: usize,
    /// The input's triangles welding left with no area, dropped.
    pub degenerate: usize,
    pub input_shape: Shape,
    pub output_triangles: usize,
    pub output_vertices: usize,
    pub output_shape: Shape,
    /// The original's largest bounding-box side, in the file's units.
    pub size: f64,
    /// The largest distance from a sample of either surface to the other, in percent of
    /// `size`: the number the tolerance holds.
    pub max: f64,
    /// The area-weighted 99th percentile of the same distances, both ways pooled, in percent
    /// of `size`: how far most of the surface strays where `max` is one spot.
    pub p99: f64,
}

impl ReduceReport {
    /// The largest deviation, the number the tolerance holds.
    pub fn deviation(&self) -> f64 {
        self.max
    }

    /// The lines the tool prints, in order (the run's seconds are the caller's).
    pub fn lines(&self) -> Vec<String> {
        vec![
            format!(
                "input: {} triangles, {} welded vertices ({} degenerate triangles dropped), {} \
                 open edges, {} non-manifold edges, {} miswound edges, {} shells",
                self.input_triangles,
                self.welded_vertices,
                self.degenerate,
                self.input_shape.open_edges,
                self.input_shape.non_manifold_edges,
                self.input_shape.miswound_edges,
                self.input_shape.shells
            ),
            format!(
                "output: {} triangles, {} vertices, {} open edges, {} non-manifold edges, {} \
                 miswound edges, {} shells",
                self.output_triangles,
                self.output_vertices,
                self.output_shape.open_edges,
                self.output_shape.non_manifold_edges,
                self.output_shape.miswound_edges,
                self.output_shape.shells
            ),
            format!(
                "deviation (percent of the largest side, {:.4}; both ways, p99 by area): max \
                 {:.3}, p99 {:.3}",
                self.size, self.max, self.p99
            ),
        ]
    }
}

/// Reduces the `.glb` in `bytes` (`name` names it in errors) as `request` asks: the reduced
/// `.glb`'s bytes and what was found, or why it was refused.
pub fn reduce_glb(
    bytes: &[u8],
    name: &str,
    request: ReduceRequest,
) -> Result<(Vec<u8>, ReduceReport)> {
    let fail = |why: String| ArtError::new(format!("{name}: {why}"));
    let soup = read_triangles(bytes, name)?;
    // A position that is not a finite number would make the size infinite (every deviation then
    // reads 0 percent) or the distances NaN: refused before anything is measured.
    if let Some((at, p)) = soup
        .positions
        .iter()
        .enumerate()
        .find(|(_, p)| !p.iter().all(|v| v.is_finite()))
    {
        return Err(fail(format!(
            "corner {at} is at {p:?} (the game's axes, Z up), which is not a finite number: \
             re-export the model"
        )));
    }
    let welded = weld(&soup.positions, &soup.indices);
    let mut report = ReduceReport {
        input_triangles: soup.indices.len() / 3,
        welded_vertices: welded.positions.len(),
        degenerate: welded.degenerate,
        input_shape: shape(&welded.triangles, welded.positions.len()),
        ..ReduceReport::default()
    };
    if !report.input_shape.is_closed_manifold() {
        return Err(fail(format!(
            "after welding it has {} open edges, {} non-manifold edges and {} miswound edges: \
             only a closed, manifold mesh facing one way is reduced (mend the original, or ask \
             for it again)",
            report.input_shape.open_edges,
            report.input_shape.non_manifold_edges,
            report.input_shape.miswound_edges
        )));
    }
    if request.triangles < MIN_TRIANGLES {
        return Err(fail(format!(
            "--triangles {} is below {MIN_TRIANGLES}, the fewest a closed mesh has",
            request.triangles
        )));
    }
    if request.triangles >= welded.triangles.len() {
        return Err(fail(format!(
            "it has {} triangles after welding, not more than the --triangles {} asked for",
            welded.triangles.len(),
            request.triangles
        )));
    }
    let target = i32::try_from(request.triangles)
        .map_err(|_| fail(format!("--triangles {} is too many", request.triangles)))?;
    let original = to_mesh(&welded.positions, &welded.triangles)?;
    // Free placement, not "Maintain Surface": the bake needs the reduced surface close to the
    // original both ways, which the reducer's distance guard bounds either way, and pinning every
    // vertex onto the original measured farther from it at the 99th percentile on every
    // generated item, farther at the largest on most, and took about twice as long a run.
    let reduced = original.reduced_to_triangle_count(target, false);
    let Welded {
        positions,
        triangles,
        ..
    } = compact(&reduced)?;
    report.output_triangles = triangles.len();
    report.output_vertices = positions.len();
    report.output_shape = shape(&triangles, positions.len());
    if !report.output_shape.is_closed_manifold() {
        return Err(fail(format!(
            "the reduced mesh has {} open edges, {} non-manifold edges and {} miswound edges",
            report.output_shape.open_edges,
            report.output_shape.non_manifold_edges,
            report.output_shape.miswound_edges
        )));
    }
    if report.output_shape.shells != report.input_shape.shells {
        return Err(fail(format!(
            "the reduced mesh is {} shells where the original is {}: a piece was lost or split",
            report.output_shape.shells, report.input_shape.shells
        )));
    }
    // A reduced position that is not a finite number has no distance to measure (the sampler
    // would pass over it): refused, naming it, as an input one is.
    if let Some((at, p)) = positions
        .iter()
        .enumerate()
        .find(|(_, p)| !p.iter().all(|v| v.is_finite()))
    {
        return Err(fail(format!(
            "the reducer put vertex {at} at {p:?}, which is not a finite number"
        )));
    }
    let reduced_mesh = to_mesh(&positions, &triangles)?;
    let measured = surface_deviation(
        &original,
        &reduced_mesh,
        DEFAULT_SAMPLES_PER_SURFACE,
        PERCENTILE,
    );
    report.size = measured.scale;
    if !(report.size.is_finite() && report.size > 0.0) {
        return Err(fail(format!(
            "its bounding box's largest side is {}, not a finite size above 0",
            report.size
        )));
    }
    report.max = measured.max_fraction() * 100.0;
    report.p99 = measured.percentile_fraction() * 100.0;
    // Asked as "within", so a NaN deviation fails: every comparison with NaN is false.
    let within = report.deviation() <= request.tolerance;
    if !within {
        return Err(fail(format!(
            "the reduced mesh strays {:.3} percent of the item's largest side from the original, \
             over the tolerance of {} percent: ask for more triangles than {}",
            report.deviation(),
            request.tolerance,
            request.triangles
        )));
    }
    let glb = write_geometry_glb(&positions, &triangles, GENERATOR)?;
    Ok((glb, report))
}

/// solidmesh's mesh of `positions` and `triangles`.
fn to_mesh(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> Result<Mesh> {
    let vertices: Vec<f64> = positions.iter().flat_map(|p| p.map(f64::from)).collect();
    let faces = triangles
        .iter()
        .flatten()
        .map(|&i| i32::try_from(i))
        .collect::<std::result::Result<Vec<i32>, _>>()
        .map_err(|_| ArtError::new("the mesh has more vertices than the reducer indexes"))?;
    Ok(Mesh::from_arrays(&vertices, &faces))
}

/// `mesh`'s triangles over only the vertices they use, numbered in the order the triangles
/// first reach them.
fn compact(mesh: &Mesh) -> Result<Welded> {
    let mut new_index = vec![u32::MAX; mesh.vertices.len()];
    let mut positions = Vec::new();
    let mut triangles = Vec::with_capacity(mesh.faces.len());
    for face in mesh.faces.iter() {
        let mut tri = [0u32; 3];
        for (slot, v) in tri.iter_mut().zip([face.v0, face.v1, face.v2]) {
            let v = usize::try_from(v)
                .ok()
                .filter(|&v| v < mesh.vertices.len())
                .ok_or_else(|| ArtError::new(format!("the reducer gave a face with vertex {v}")))?;
            if new_index[v] == u32::MAX {
                let p = &mesh.vertices[v];
                positions.push([p.x, p.y, p.z]);
                new_index[v] = (positions.len() - 1) as u32;
            }
            *slot = new_index[v];
        }
        triangles.push(tri);
    }
    Ok(Welded {
        positions,
        triangles,
        degenerate: 0,
    })
}
