// Face clips read from glbs written here as Blender's exporter writes a shape-key action: a
// triangle mesh whose morph targets `extras.targetNames` names by face controls, and one
// animation keying the node's weights. Each curve is sampled between keys under STEP, LINEAR
// and CUBICSPLINE, laid over a face's values at a weight, and each malformed file is refused
// in words naming it.

use xrpg_anim::{read_face_clip, CurveKeys};

use super::drive_tests::limb;
use super::face_tests::test_face;

const FILE: &str = "faces/clips/test.glb";

/// A face clip file: the mesh's target names (JSON, or None for no extras), its morph target
/// count, the sampler's interpolation, key times, key outputs and the channel's path.
struct ClipFile {
    names: Option<String>,
    targets: usize,
    interpolation: &'static str,
    times: Vec<f32>,
    outputs: Vec<f32>,
    path: &'static str,
    animations: usize,
}

impl ClipFile {
    /// jawOpen and eyeBlinkLeft keyed LINEAR at 0, 1 and 2 seconds.
    fn linear() -> ClipFile {
        ClipFile {
            names: Some(r#"["jawOpen", "eyeBlinkLeft"]"#.to_string()),
            targets: 2,
            interpolation: "LINEAR",
            times: vec![0.0, 1.0, 2.0],
            outputs: vec![0.0, 1.0, 1.0, 0.0, 0.5, 0.5],
            path: "weights",
            animations: 1,
        }
    }

    fn glb(&self) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut views = Vec::new();
        let mut accessors = Vec::new();
        let mut add = |bin: &mut Vec<u8>, values: &[f32], kind: &str, bounds: &str| {
            let offset = bin.len();
            bin.extend(values.iter().flat_map(|v| v.to_le_bytes()));
            views.push(format!(
                r#"{{"buffer":0,"byteOffset":{offset},"byteLength":{}}}"#,
                values.len() * 4
            ));
            let count = if kind == "VEC3" {
                values.len() / 3
            } else {
                values.len()
            };
            accessors.push(format!(
                r#"{{"bufferView":{},"componentType":5126,"count":{count},"type":"{kind}"{bounds}}}"#,
                views.len() - 1
            ));
            accessors.len() - 1
        };
        let triangle = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let position = add(
            &mut bin,
            &triangle,
            "VEC3",
            r#","min":[0,0,0],"max":[1,1,0]"#,
        );
        let mut targets = Vec::new();
        for _ in 0..self.targets {
            let delta = [0.0, 0.0, 0.1, 0.0, 0.0, 0.1, 0.0, 0.0, 0.1];
            let at = add(
                &mut bin,
                &delta,
                "VEC3",
                r#","min":[0,0,0.1],"max":[0,0,0.1]"#,
            );
            targets.push(format!(r#"{{"POSITION":{at}}}"#));
        }
        let times = add(&mut bin, &self.times, "SCALAR", &{
            let (lo, hi) = (self.times.first(), self.times.last());
            match (lo, hi) {
                (Some(lo), Some(hi)) => format!(r#","min":[{lo}],"max":[{hi}]"#),
                _ => String::new(),
            }
        });
        let outputs = add(&mut bin, &self.outputs, "SCALAR", "");
        let extras = match &self.names {
            Some(names) => format!(r#","extras":{{"targetNames":{names}}}"#),
            None => String::new(),
        };
        let weights = vec!["0"; self.targets].join(",");
        let animation = format!(
            r#"{{"name":"test","channels":[{{"sampler":0,"target":{{"node":0,"path":"{}"}}}}],"samplers":[{{"input":{times},"output":{outputs},"interpolation":"{}"}}]}}"#,
            self.path, self.interpolation
        );
        let animations = vec![animation; self.animations].join(",");
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"name":"Controls","mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":{position}}},"targets":[{}]}}],"weights":[{weights}]{extras}}}],"accessors":[{}],"bufferViews":[{}],"buffers":[{{"byteLength":{}}}],"animations":[{animations}]}}"#,
            targets.join(","),
            accessors.join(","),
            views.join(","),
            bin.len()
        );
        let mut json = json.into_bytes();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut out = Vec::new();
        out.extend(b"glTF");
        out.extend(2u32.to_le_bytes());
        out.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(&json);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(&bin);
        out
    }

    fn refusal(&self) -> String {
        match read_face_clip(FILE, &self.glb()) {
            Ok(_) => panic!("the file should have been refused"),
            Err(error) => error.to_string(),
        }
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn a_linear_weights_channel_reads_as_one_curve_per_named_target() {
    let clip = read_face_clip(FILE, &ClipFile::linear().glb()).expect("reads");
    assert_eq!(clip.duration, 2.0);
    let names: Vec<&str> = clip.curves.iter().map(|c| c.control.as_str()).collect();
    assert_eq!(names, ["jawOpen", "eyeBlinkLeft"]);
    let (jaw, lid) = (&clip.curves[0], &clip.curves[1]);
    assert!(matches!(jaw.keys, CurveKeys::Linear(_)));
    assert!(close(jaw.sample(0.25), 0.25));
    assert!(close(jaw.sample(1.5), 0.75));
    assert!(close(lid.sample(0.5), 0.5));
    assert!(close(lid.sample(1.5), 0.25));
    // Outside its keys a curve holds its ends.
    assert!(close(jaw.sample(-1.0), 0.0));
    assert!(close(lid.sample(9.0), 0.5));
}

#[test]
fn a_step_channel_holds_each_key_until_the_next() {
    let file = ClipFile {
        interpolation: "STEP",
        ..ClipFile::linear()
    };
    let clip = read_face_clip(FILE, &file.glb()).expect("reads");
    let jaw = &clip.curves[0];
    assert!(close(jaw.sample(0.99), 0.0));
    assert!(close(jaw.sample(1.0), 1.0));
    assert!(close(clip.curves[1].sample(1.9), 0.0));
}

#[test]
fn a_cubic_channel_runs_the_hermite_curve_through_its_tangents() {
    // One target, keys at 0 and 2: value 0 with in-tangent 0 and out-tangent 1, then value 1
    // with in-tangent 0.5 and out-tangent -2, every tangent different so reading the wrong one
    // of either key gives another value.
    let file = ClipFile {
        names: Some(r#"["jawOpen"]"#.to_string()),
        targets: 1,
        interpolation: "CUBICSPLINE",
        times: vec![0.0, 2.0],
        outputs: vec![0.0, 0.0, 1.0, 0.5, 1.0, -2.0],
        ..ClipFile::linear()
    };
    let clip = read_face_clip(FILE, &file.glb()).expect("reads");
    let jaw = &clip.curves[0];
    assert!(matches!(jaw.keys, CurveKeys::Cubic(_)));
    // s = 0.5, span 2: (0.5)·0 + 2·(0.125 - 0.5 + 0.5)·1 + 0.5·1 + 2·(0.125 - 0.25)·0.5 = 0.625.
    assert!(close(jaw.sample(1.0), 0.625), "{}", jaw.sample(1.0));
    // s = 0.25: 2·(1/64 - 1/8 + 1/4)·1 + (-1/32 + 3/16)·1 + 2·(1/64 - 1/16)·0.5 = 0.390625.
    assert!(close(jaw.sample(0.5), 0.390625), "{}", jaw.sample(0.5));
    assert!(close(jaw.sample(0.0), 0.0));
    assert!(close(jaw.sample(2.0), 1.0));
}

#[test]
fn a_clip_laid_on_a_face_moves_only_its_keyed_controls_by_its_weight() {
    let face = test_face().bind(&limb()).expect("binds");
    let file = ClipFile {
        names: Some(r#"["jawOpen"]"#.to_string()),
        targets: 1,
        outputs: vec![0.0, 1.0, 1.0],
        ..ClipFile::linear()
    };
    let clip = read_face_clip(FILE, &file.glb()).expect("reads");
    clip.check(&face).expect("the face has jawOpen");
    let mut values = face.rest();
    face.set(&mut values, "eyeBlinkLeft", 0.4).expect("sets");
    face.set(&mut values, "jawOpen", 0.2).expect("sets");
    clip.lay(&face, 1.0, 0.5, &mut values);
    let jaw = face.index_of("jawOpen").expect("has it");
    let lid = face.index_of("eyeBlinkLeft").expect("has it");
    assert!(close(values.values()[jaw], 0.6));
    assert!(close(values.values()[lid], 0.4));
}

#[test]
fn a_control_the_face_lacks_is_refused_naming_both_files() {
    let face = test_face().bind(&limb()).expect("binds");
    let file = ClipFile {
        names: Some(r#"["jawOpen", "mouthPucker"]"#.to_string()),
        ..ClipFile::linear()
    };
    let error = read_face_clip(FILE, &file.glb())
        .expect("reads")
        .check(&face)
        .expect_err("refused")
        .to_string();
    assert!(
        error.contains(FILE) && error.contains("mouthPucker"),
        "{error}"
    );
    assert!(error.contains("faces/test.json"), "{error}");
}

#[test]
fn malformed_face_clips_are_refused_naming_the_file() {
    let cases: Vec<(ClipFile, &str)> = vec![
        (
            ClipFile {
                names: None,
                ..ClipFile::linear()
            },
            "targetNames",
        ),
        (
            ClipFile {
                names: Some(r#"["jawOpen", ""]"#.to_string()),
                ..ClipFile::linear()
            },
            "has no name",
        ),
        (
            ClipFile {
                names: Some(r#"["jawOpen"]"#.to_string()),
                ..ClipFile::linear()
            },
            "names 1 morph targets",
        ),
        (
            ClipFile {
                names: Some(r#"["jawOpen", "jawOpen"]"#.to_string()),
                ..ClipFile::linear()
            },
            "keyed twice",
        ),
        (
            ClipFile {
                outputs: vec![0.0, 1.0, 1.0, 0.0, 0.5],
                ..ClipFile::linear()
            },
            "key values",
        ),
        (
            ClipFile {
                outputs: vec![0.0, 1.0, 1.5, 0.0, 0.5, 0.5],
                ..ClipFile::linear()
            },
            "from 0 to 1",
        ),
        (
            ClipFile {
                outputs: vec![0.0, 1.0, f32::NAN, 0.0, 0.5, 0.5],
                ..ClipFile::linear()
            },
            "from 0 to 1",
        ),
        (
            ClipFile {
                times: vec![0.0, 2.0, 1.0],
                ..ClipFile::linear()
            },
            "key times rise",
        ),
        (
            ClipFile {
                times: vec![0.0, 1.0, 1.0],
                ..ClipFile::linear()
            },
            "key times rise",
        ),
        (
            ClipFile {
                times: vec![0.5, 1.0, 2.0],
                ..ClipFile::linear()
            },
            "starting at zero",
        ),
        (
            ClipFile {
                animations: 2,
                ..ClipFile::linear()
            },
            "holds 2 animations",
        ),
        (
            ClipFile {
                path: "rotation",
                ..ClipFile::linear()
            },
            "only morph weights",
        ),
    ];
    for (file, words) in cases {
        let error = file.refusal();
        assert!(error.contains(FILE), "{error}");
        assert!(error.contains(words), "expected \"{words}\" in: {error}");
    }
}
