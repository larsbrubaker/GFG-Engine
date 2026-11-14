// A rigged glb written in code for the rig-reading tests: a two-joint skinned strip under a
// turned and scaled armature node, itself under a stage node that moves and stretches unevenly,
// with the strip's own node moved and scaled too, and one animation. Its JSON is held as strings
// a test swaps or edits to write each case the reader must refuse, and a test may add accessors
// of its own after the standard ones. The binary data (the strip, its weights, the inverse
// binds and the animation's keys) is otherwise the same in every file, at fixed accessor indices
// the JSON names.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{read_rig, Rig};

/// The accessors every file carries, by index.
pub const POSITIONS: usize = 0;
pub const JOINTS: usize = 1;
pub const WEIGHTS: usize = 2;
pub const INVERSE_BINDS: usize = 3;
pub const TIMES: usize = 4;
pub const ROTATIONS: usize = 5;
pub const TRANSLATIONS: usize = 6;
/// Three key times, all at the start.
pub const ZERO_TIMES: usize = 7;
/// Three key times, the first a quarter second in.
pub const LATE_TIMES: usize = 8;
/// Where the inverse bind matrices lie in the binary chunk: after the strip's positions (72
/// bytes), joints (24) and weights (96), two matrices of sixteen floats.
pub const INVERSE_BIND_BYTES: std::ops::Range<usize> = 192..320;
/// The index of the first accessor a test adds (`RigFile::extra`).
pub const FIRST_EXTRA: usize = 9;

/// Where each joint rests from its parent: a metre up, in glTF's axes.
pub const BONE: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// The animation's key times, in seconds.
pub const KEY_TIMES: [f32; 3] = [0.0, 0.5, 1.25];

/// A node's placement: translation, rotation, scale.
pub type Placement = (Vec3, Quat, Vec3);

/// The stage node above the armature: moved, and stretched along glTF's Y.
pub fn stage() -> Placement {
    (
        Vec3::new(0.5, -1.0, 2.0),
        Quat::IDENTITY,
        Vec3::new(1.0, 1.5, 1.0),
    )
}

/// The armature node: moved, turned about two axes and scaled.
pub fn armature() -> Placement {
    (
        Vec3::new(1.0, 0.5, -2.0),
        Quat::from_rotation_y(30f32.to_radians()) * Quat::from_rotation_x(20f32.to_radians()),
        Vec3::splat(1.25),
    )
}

/// The strip's own node, at the top of the scene: moved and scaled.
pub fn strip() -> Placement {
    (Vec3::new(0.3, 0.0, 0.4), Quat::IDENTITY, Vec3::splat(1.1))
}

/// A placement as the matrix glTF applies.
pub fn matrix((translation, rotation, scale): Placement) -> Mat4 {
    Mat4::from_scale_rotation_translation(scale, rotation, translation)
}

/// The armature's placement in the scene: the stage's times its own.
pub fn armature_in_scene() -> Mat4 {
    matrix(stage()) * matrix(armature())
}

/// A placement as glTF JSON fields.
fn placed((translation, rotation, scale): Placement) -> String {
    format!(
        r#""translation":{:?},"rotation":{:?},"scale":{:?}"#,
        translation.to_array(),
        rotation.to_array(),
        scale.to_array()
    )
}

/// The forearm's rotation keys: no turn, then 45 and 90 degrees about glTF's Z.
pub fn forearm_turns() -> [Quat; 3] {
    [0.0f32, 45.0, 90.0].map(|degrees| Quat::from_rotation_z(degrees.to_radians()))
}

/// The upper arm's translation keys, stepped.
pub fn upper_moves() -> [Vec3; 3] {
    [BONE, Vec3::new(0.0, 1.2, 0.0), BONE]
}

/// The file's inverse bind matrices, in the skin's joint order (forearm, then upper arm), as an
/// exporter writes them: each joint's placement in the scene at rest, inverted, times the
/// strip's node, so the file's own skinning leaves a vertex at rest where the strip's node puts
/// it.
pub fn file_inverse_binds() -> [Mat4; 2] {
    let upper = armature_in_scene() * Mat4::from_translation(BONE);
    let forearm = upper * Mat4::from_translation(BONE);
    [
        forearm.inverse() * matrix(strip()),
        upper.inverse() * matrix(strip()),
    ]
}

/// A rigged file's JSON, in parts. Nodes 0 to 4 are the forearm joint (listed first, so the
/// skin's order is child before parent), the upper arm joint, the armature, the strip and the
/// stage. `extra` holds accessors a test adds, from `FIRST_EXTRA` on, as their bytes and the
/// JSON fields after `bufferView`, `extra_meshes` meshes after the strip's, and
/// `buffer_length` a declared buffer length that differs from the bytes written.
pub struct RigFile {
    pub nodes: Vec<String>,
    pub roots: String,
    pub skins: Vec<String>,
    pub animations: Vec<String>,
    pub extra: Vec<(Vec<u8>, String)>,
    /// Meshes after the strip's, as JSON.
    pub extra_meshes: Vec<String>,
    /// The length the file declares for its buffer, when not the binary chunk's own.
    pub buffer_length: Option<usize>,
}

impl RigFile {
    /// The skinned strip with its one animation, "Wave": the forearm turning (linear) and the
    /// upper arm moving (stepped).
    pub fn standard() -> RigFile {
        RigFile {
            nodes: vec![
                r#"{"name":"Forearm","translation":[0,1,0]}"#.to_string(),
                r#"{"name":"Upper","translation":[0,1,0],"children":[0]}"#.to_string(),
                format!(
                    r#"{{"name":"Armature",{},"children":[1]}}"#,
                    placed(armature())
                ),
                format!(
                    r#"{{"name":"Strip","mesh":0,"skin":0,{}}}"#,
                    placed(strip())
                ),
                format!(r#"{{"name":"Stage",{},"children":[2]}}"#, placed(stage())),
            ],
            roots: "[4,3]".to_string(),
            skins: vec![format!(
                r#"{{"joints":[0,1],"inverseBindMatrices":{INVERSE_BINDS}}}"#
            )],
            animations: vec![animation(
                Some("Wave"),
                &[
                    (0, "rotation", TIMES, ROTATIONS, "LINEAR"),
                    (1, "translation", TIMES, TRANSLATIONS, "STEP"),
                ],
            )],
            extra: Vec::new(),
            extra_meshes: Vec::new(),
            buffer_length: None,
        }
    }

    /// The same nodes and animation with no skin: a clip-only file.
    pub fn clip_only() -> RigFile {
        let mut file = RigFile::standard();
        file.skins.clear();
        file.nodes[3] = format!(r#"{{"name":"Strip","mesh":0,{}}}"#, placed(strip()));
        file
    }

    /// The file as glb bytes.
    pub fn glb(&self) -> Vec<u8> {
        let mut json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":{}}}],"nodes":[{}],"#,
            self.roots,
            self.nodes.join(",")
        );
        let attributes =
            format!(r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS}"#);
        let meshes = std::iter::once(format!(
            r#"{{"primitives":[{{"attributes":{{{attributes}}}}}]}}"#
        ))
        .chain(self.extra_meshes.iter().cloned())
        .collect::<Vec<String>>();
        json += &format!(r#""meshes":[{}]"#, meshes.join(","));
        if !self.skins.is_empty() {
            json += &format!(r#","skins":[{}]"#, self.skins.join(","));
        }
        if !self.animations.is_empty() {
            json += &format!(r#","animations":[{}]"#, self.animations.join(","));
        }
        let (bin, accessors, views) = data(&self.extra);
        json += &format!(
            r#","accessors":[{}],"bufferViews":[{}],"buffers":[{{"byteLength":{}}}]}}"#,
            accessors.join(","),
            views.join(","),
            self.buffer_length.unwrap_or(bin.len())
        );
        pack(json.into_bytes(), bin)
    }
}

/// One animation's JSON: its name (none for `None`) and its channels as (node, path, input
/// accessor, output accessor, interpolation), each with a sampler of its own.
pub fn animation(name: Option<&str>, channels: &[(usize, &str, usize, usize, &str)]) -> String {
    let named = name.map_or(String::new(), |name| format!(r#""name":"{name}","#));
    let targets: Vec<String> = channels
        .iter()
        .enumerate()
        .map(|(sampler, (node, path, ..))| {
            format!(r#"{{"sampler":{sampler},"target":{{"node":{node},"path":"{path}"}}}}"#)
        })
        .collect();
    let samplers: Vec<String> = channels
        .iter()
        .map(|(_, _, input, output, interpolation)| {
            format!(r#"{{"input":{input},"output":{output},"interpolation":"{interpolation}"}}"#)
        })
        .collect();
    format!(
        r#"{{{named}"channels":[{}],"samplers":[{}]}}"#,
        targets.join(","),
        samplers.join(",")
    )
}

/// The binary chunk and the accessors and views into it, in the order of the constants above,
/// then `extra`.
fn data(extra: &[(Vec<u8>, String)]) -> (Vec<u8>, Vec<String>, Vec<String>) {
    // The strip, in its node's own space: two triangles from the upper arm's joint up past the
    // forearm's, the lower corners on the upper arm (skin joint 1) and the upper ones on the
    // forearm (skin joint 0).
    let (low, high) = (BONE, 2.5 * BONE);
    let side = Vec3::X * 0.2;
    let corners = [low, low + side, high, low + side, high + side, high];
    let positions: Vec<f32> = corners.iter().flat_map(|c| c.to_array()).collect();
    let joints: Vec<u8> = corners
        .iter()
        .flat_map(|c| [u8::from(c.y < high.y), 0, 0, 0])
        .collect();
    let weights: Vec<f32> = corners.iter().flat_map(|_| [1.0, 0.0, 0.0, 0.0]).collect();
    let binds: Vec<f32> = file_inverse_binds()
        .iter()
        .flat_map(|m| m.to_cols_array())
        .collect();
    let rotations: Vec<f32> = forearm_turns().iter().flat_map(|q| q.to_array()).collect();
    let moves: Vec<f32> = upper_moves().iter().flat_map(|v| v.to_array()).collect();
    let floats_of = |count: usize, kind: &str| {
        format!(r#""componentType":5126,"count":{count},"type":"{kind}""#)
    };
    let times_of = |values: &[f32]| {
        let (low, high) = (values[0], values[values.len() - 1]);
        let fields = format!(
            r#"{},"min":[{low:?}],"max":[{high:?}]"#,
            floats_of(3, "SCALAR")
        );
        (floats(values), fields)
    };
    let mut parts: Vec<(Vec<u8>, String)> = vec![
        (
            floats(&positions),
            format!(
                r#"{},"min":{:?},"max":{:?}"#,
                floats_of(6, "VEC3"),
                low.to_array(),
                (high + side).to_array()
            ),
        ),
        (
            joints,
            r#""componentType":5121,"count":6,"type":"VEC4""#.to_string(),
        ),
        (floats(&weights), floats_of(6, "VEC4")),
        (floats(&binds), floats_of(2, "MAT4")),
        times_of(&KEY_TIMES),
        (floats(&rotations), floats_of(3, "VEC4")),
        (floats(&moves), floats_of(3, "VEC3")),
        times_of(&[0.0; 3]),
        times_of(&[0.25, 0.5, 1.0]),
    ];
    parts.extend(extra.iter().cloned());
    let mut bin = Vec::new();
    let (mut accessors, mut views) = (Vec::new(), Vec::new());
    for (view, (bytes, accessor)) in parts.into_iter().enumerate() {
        views.push(format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            bin.len(),
            bytes.len()
        ));
        bin.extend(bytes);
        // Every view starts on four bytes, as glTF asks of a float's.
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        accessors.push(format!(r#"{{"bufferView":{view},{accessor}}}"#));
    }
    (bin, accessors, views)
}

/// Floats as glTF stores them, little-endian.
pub fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A glb of `json` and the binary chunk `bin`, the JSON padded to four bytes.
fn pack(mut json: Vec<u8>, bin: Vec<u8>) -> Vec<u8> {
    while !json.len().is_multiple_of(4) {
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

/// The rig a file holds, which it must hold.
pub fn rig(file: &RigFile) -> Rig {
    read_rig(&file.glb())
        .expect("the file reads")
        .expect("the file has a rig")
}

/// The words a file is refused in, which it must be.
pub fn refusal(file: &RigFile) -> String {
    match read_rig(&file.glb()) {
        Ok(_) => panic!("the file should have been refused"),
        Err(error) => error.to_string(),
    }
}
