// `gfg-art reduce` run through the command line's own function on a model written here: a
// finely tessellated ellipsoid whose six cube-face patches are separate primitives with their
// own copies of the corners they share, as a generated model's `.glb` splits its vertices along
// UV seams, under a node whose scale stretches it and whose translation moves it off the
// origin (so the node's transform must be applied, and a mirrored, turned or inside-out result
// shows). It must weld, reduce to the count asked for, stay closed, facing out and within
// tolerance, keep the input's axes, and give the same bytes twice; an open input, an input with
// a face turned against its neighbours, one with a position that is not a finite number and a
// count too low for the tolerance are refused, naming what was measured.

use std::path::{Path, PathBuf};

use gfg_art::glb::read_triangles;
use gfg_art::topology::{shape, weld, Shape};

use crate::support::{run, scratch};

/// Grid squares along each side of a cube face.
const STEPS: usize = 16;
/// The node's scale, in glTF's axes: the ellipsoid's radii are these.
const SCALE: [f32; 3] = [1.0, 2.0, 3.0];
/// The node's translation, in glTF's axes: the ellipsoid's centre.
const TRANSLATION: [f32; 3] = [10.0, 20.0, 30.0];

/// One cube face of the unit sphere as its own corners and triangles (glTF axes), facing out.
/// `axis` is the face's normal axis and `sign` its side; every corner is computed from whole
/// grid numbers the same way on every face, so the corners two faces share are bit-equal.
fn face(axis: usize, sign: f64) -> (Vec<[f32; 3]>, Vec<u32>) {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut positions = Vec::new();
    for j in 0..=STEPS {
        for i in 0..=STEPS {
            let mut p = [0.0f64; 3];
            p[axis] = sign;
            p[u] = (i as f64 / STEPS as f64) * 2.0 - 1.0;
            p[v] = (j as f64 / STEPS as f64) * 2.0 - 1.0;
            let length = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            positions.push(p.map(|c| (c / length) as f32));
        }
    }
    let row = (STEPS + 1) as u32;
    let mut indices = Vec::new();
    for j in 0..STEPS as u32 {
        for i in 0..STEPS as u32 {
            let (a, b, c, d) = (
                j * row + i,
                j * row + i + 1,
                (j + 1) * row + i + 1,
                (j + 1) * row + i,
            );
            let quad = if sign > 0.0 {
                [a, b, c, a, c, d]
            } else {
                [a, c, b, a, d, c]
            };
            indices.extend(quad);
        }
    }
    (positions, indices)
}

/// A `.glb` with one node scaled by `SCALE` and moved by `TRANSLATION` whose mesh has one
/// primitive per patch. An accessor's bounds are taken over its finite coordinates, so a
/// position that is not a finite number still makes a file the reader opens.
fn glb(patches: &[(Vec<[f32; 3]>, Vec<u32>)]) -> Vec<u8> {
    let mut bin = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut primitives = Vec::new();
    for (positions, indices) in patches {
        let start = bin.len();
        bin.extend(
            positions
                .iter()
                .flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())),
        );
        views.push(
            serde_json::json!({"buffer": 0, "byteOffset": start, "byteLength": bin.len() - start}),
        );
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for p in positions {
            for k in 0..3 {
                if p[k].is_finite() {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
        }
        accessors.push(
            serde_json::json!({"bufferView": views.len() - 1, "componentType": 5126,
            "count": positions.len(), "type": "VEC3", "min": min, "max": max}),
        );
        let start = bin.len();
        bin.extend(indices.iter().flat_map(|i| i.to_le_bytes()));
        views.push(
            serde_json::json!({"buffer": 0, "byteOffset": start, "byteLength": bin.len() - start}),
        );
        accessors.push(
            serde_json::json!({"bufferView": views.len() - 1, "componentType": 5125,
            "count": indices.len(), "type": "SCALAR"}),
        );
        primitives.push(
            serde_json::json!({"attributes": {"POSITION": accessors.len() - 2},
            "indices": accessors.len() - 1}),
        );
    }
    let document = serde_json::json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "scale": SCALE, "translation": TRANSLATION}], "meshes": [{"primitives": primitives}],
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": bin.len()}]
    });
    let mut json = serde_json::to_vec(&document).expect("json");
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let total = (12 + 8 + json.len() + 8 + bin.len()) as u32;
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(total.to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(0x4E4F_534Au32.to_le_bytes());
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    out
}

/// The six patches of the ellipsoid.
fn ellipsoid() -> Vec<(Vec<[f32; 3]>, Vec<u32>)> {
    (0..3)
        .flat_map(|axis| [face(axis, 1.0), face(axis, -1.0)])
        .collect()
}

/// Writes the model into a fresh folder: the folder and the model's path.
fn write_model(name: &str, patches: &[(Vec<[f32; 3]>, Vec<u32>)]) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let path = dir.join("full.glb");
    std::fs::write(&path, glb(patches)).expect("write the model");
    (dir, path)
}

fn reduce(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut all = vec!["reduce"];
    all.extend(args);
    run(dir, None, &all)
}

/// The box around a `.glb`'s triangles in the game's axes, as the game reads it.
fn bounds(bytes: &[u8]) -> ([f32; 3], [f32; 3]) {
    let soup = read_triangles(bytes, "bounds").expect("read");
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in &soup.positions {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    (min, max)
}

/// The volume `triangles` enclose, positive when they face out.
fn signed_volume(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> f64 {
    let at = |i: u32| positions[i as usize].map(f64::from);
    triangles
        .iter()
        .map(|&[a, b, c]| {
            let (a, b, c) = (at(a), at(b), at(c));
            let cross = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
        })
        .sum()
}

/// Runs `reduce` on `patches` with the given count and a 3 percent tolerance: its refusal.
fn refusal(name: &str, patches: &[(Vec<[f32; 3]>, Vec<u32>)], triangles: &str) -> String {
    let (dir, _) = write_model(name, patches);
    let args = [
        "--in",
        "full.glb",
        "--out",
        "small.glb",
        "--triangles",
        triangles,
        "--tolerance",
        "3",
    ];
    let error = reduce(&dir, &args).expect_err("the model is refused");
    assert!(!dir.join("small.glb").exists(), "a refusal writes nothing");
    error
}

#[test]
fn a_seamed_model_reduces_closed_to_the_count_within_tolerance_and_twice_the_same() {
    let (dir, input) = write_model("reduce-ellipsoid", &ellipsoid());
    // The tolerance comes from the settings' `reduce` section, as the checkout's does.
    let settings = dir.join("bridge.json");
    std::fs::write(
        &settings,
        "{\"format\": 1, \"model\": \"m\", \"endpoint\": \"https://example.invalid/v1\", \
         \"size\": \"1024x1024\", \"quality\": \"medium\", \"blender\": \"5.3\", \
         \"reduce\": {\"tolerance\": 3.0}}",
    )
    .expect("write settings");
    let args = [
        "--in",
        "full.glb",
        "--out",
        "small.glb",
        "--triangles",
        "500",
        "--config",
        "bridge.json",
    ];
    let printed = reduce(&dir, &args).expect("the reduction passes");
    assert!(
        printed.contains("input: 3072 triangles, 1538 welded vertices (0 degenerate"),
        "the seams weld into one closed sphere:\n{printed}"
    );
    assert!(
        printed.contains("output: 500 triangles")
            && printed.contains("0 open edges, 0 non-manifold edges, 0 miswound edges, 1 shells"),
        "{printed}"
    );
    assert!(
        printed.contains("small.glb") && printed.contains("seconds: "),
        "{printed}"
    );
    // The deviation line gives the largest and the 99th-percentile distance, both ways: within
    // the tolerance, with most of the surface no farther than its farthest spot.
    let measured = |label: &str| -> f64 {
        printed
            .rsplit(&format!("{label} "))
            .next()
            .and_then(|rest| rest.split([',', '\n']).next())
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_else(|| panic!("a {label} value in:\n{printed}"))
    };
    assert!(
        printed.contains("deviation (percent of the largest side, 6.0000; both ways"),
        "{printed}"
    );
    let (max, p99) = (measured("max"), measured("p99"));
    assert!(
        max > 0.0 && max <= 3.0 && p99 > 0.0 && p99 <= max,
        "max {max}, p99 {p99}"
    );
    let first = std::fs::read(dir.join("small.glb")).expect("the reduced model");

    // The game's reader takes the file: 500 triangles, closed, in one shell.
    let soup = read_triangles(&first, "small.glb").expect("the game reads it");
    assert_eq!(soup.indices.len() / 3, 500);
    let welded = weld(&soup.positions, &soup.indices);
    let reduced = shape(&welded.triangles, welded.positions.len());
    assert!(reduced.is_closed_manifold(), "{reduced:?}");
    assert_eq!(reduced.shells, 1);

    // Same axes as the input: both read by the game's reader lie in the same box, within the
    // tolerance (3 percent of the largest side, 6 m). The ellipsoid is off the origin with three
    // different radii, so a result mirrored or turned onto other axes lies in another box.
    let (in_min, in_max) = bounds(&std::fs::read(&input).expect("input"));
    let (out_min, out_max) = bounds(&first);
    // glTF's (x, y, z) is the game's (x, -z, y): the centre (10, 20, 30) is (10, -30, 20).
    let expected = ([9.0, -33.0, 18.0], [11.0, -27.0, 22.0]);
    for k in 0..3 {
        assert!((in_min[k] - expected.0[k]).abs() < 1e-4, "{in_min:?}");
        assert!((in_max[k] - expected.1[k]).abs() < 1e-4, "{in_max:?}");
    }
    for k in 0..3 {
        assert!(
            (in_min[k] - out_min[k]).abs() <= 0.18,
            "axis {k}: {in_min:?} {out_min:?}"
        );
        assert!(
            (in_max[k] - out_max[k]).abs() <= 0.18,
            "axis {k}: {in_max:?} {out_max:?}"
        );
    }

    // The pole on the longest radius (glTF (10, 20, 33), the game's (10, -33, 20)) is where the
    // output reaches farthest along it: within half a metre, where a mirror or a turn would
    // put it metres away.
    let pole = soup
        .positions
        .iter()
        .min_by(|a, b| a[1].total_cmp(&b[1]))
        .expect("a vertex");
    let off =
        ((pole[0] - 10.0).powi(2) + (pole[1] + 33.0).powi(2) + (pole[2] - 20.0).powi(2)).sqrt();
    assert!(off < 0.5, "the pole is at {pole:?}");

    // Facing out: the volume it encloses is positive, and close to the ellipsoid's 4/3 pi 6.
    let volume = signed_volume(&welded.positions, &welded.triangles);
    let ellipsoid_volume = 4.0 / 3.0 * std::f64::consts::PI * 6.0;
    assert!(
        volume > 0.0 && (volume - ellipsoid_volume).abs() < 0.05 * ellipsoid_volume,
        "volume {volume}, ellipsoid {ellipsoid_volume}"
    );

    std::fs::remove_file(dir.join("small.glb")).expect("remove");
    reduce(&dir, &args).expect("the second reduction passes");
    let second = std::fs::read(dir.join("small.glb")).expect("the second reduced model");
    assert!(
        first == second,
        "the same model and count give the same bytes"
    );
}

#[test]
fn an_open_model_is_refused_naming_its_open_edges() {
    let mut patches = ellipsoid();
    // One triangle out of the top patch: a hole with three open edges.
    let kept = patches[0].1.len() - 3;
    patches[0].1.truncate(kept);
    let (dir, _) = write_model("reduce-open", &patches);
    let error = reduce(
        &dir,
        &[
            "--in",
            "full.glb",
            "--out",
            "small.glb",
            "--triangles",
            "500",
            "--tolerance",
            "3",
        ],
    )
    .expect_err("an open model is refused");
    assert!(
        error.contains("3 open edges, 0 non-manifold edges and 0 miswound edges"),
        "the refusal names the open edges: {error}"
    );
    assert!(!dir.join("small.glb").exists(), "a refusal writes nothing");
}

#[test]
fn a_count_too_low_for_the_tolerance_is_refused_naming_the_deviation() {
    let (dir, _) = write_model("reduce-too-low", &ellipsoid());
    let error = reduce(
        &dir,
        &[
            "--in",
            "full.glb",
            "--out",
            "small.glb",
            "--triangles",
            "12",
            "--tolerance",
            "3",
        ],
    )
    .expect_err("twelve triangles are too few for 3 percent");
    assert!(
        error.contains(
            "percent of the item's largest side from the original, over the tolerance of 3 percent"
        ),
        "the refusal names the measured deviation: {error}"
    );
    let measured: f64 = error
        .split("strays ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("a measured value in: {error}"));
    assert!(measured > 3.0, "{measured}");
    assert!(!dir.join("small.glb").exists(), "a refusal writes nothing");
}

#[test]
fn a_face_turned_against_its_neighbours_is_refused_naming_its_edges() {
    let mut patches = ellipsoid();
    // The first triangle of the top patch wound the other way: its three edges each run the
    // same way as the neighbour's across them.
    patches[0].1.swap(1, 2);
    let error = refusal("reduce-miswound", &patches, "500");
    assert!(
        error.contains("0 open edges, 0 non-manifold edges and 3 miswound edges"),
        "the refusal names the miswound edges: {error}"
    );
}

#[test]
fn shape_counts_a_flipped_face_of_a_closed_mesh_as_miswound() {
    // A tetrahedron facing out, then with one face flipped, as a reducer that turned a face
    // over would leave it: still closed and manifold, but its edges no longer pair up.
    let good = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
    let closed = shape(&good, 4);
    assert_eq!(
        closed,
        Shape {
            open_edges: 0,
            non_manifold_edges: 0,
            miswound_edges: 0,
            shells: 1
        }
    );
    assert!(closed.is_closed_manifold());
    let mut flipped = good;
    flipped[0] = [0, 1, 2];
    let turned = shape(&flipped, 4);
    assert_eq!(turned.miswound_edges, 3, "{turned:?}");
    assert!(!turned.is_closed_manifold(), "a flipped face is refused");
}

#[test]
fn an_infinite_position_is_refused_naming_it() {
    let mut patches = ellipsoid();
    // A corner inside a patch, so the mesh stays closed and only the number is wrong.
    patches[2].0[5 * (STEPS + 1) + 5][0] = f32::INFINITY;
    let error = refusal("reduce-infinite", &patches, "500");
    assert!(
        error.contains("is not a finite number") && error.contains("inf"),
        "the refusal names the position: {error}"
    );
}

#[test]
fn a_nan_position_is_refused_naming_it() {
    let mut patches = ellipsoid();
    patches[3].0[7 * (STEPS + 1) + 6][1] = f32::NAN;
    let error = refusal("reduce-nan", &patches, "500");
    assert!(
        error.contains("is not a finite number") && error.contains("NaN"),
        "the refusal names the position: {error}"
    );
}
