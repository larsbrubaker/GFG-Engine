// Reading a rig from a glb: the joints put parents first under their file names with the map
// from the file's joint order, the root frame that turns glTF's up into the game's, a skinned
// vertex landing where glTF's own skinning puts it (at rest and turned, under a turned, scaled
// armature, a stretched stage and a moved strip), the clips' keys and when a clip starts and
// ends, a clip-only file, joints written as matrices, and thousands of randomly changed files,
// each of which must read as a rig that draws or be refused, never panic. The files the reader
// refuses, by their words, are `gltf_refusal_tests.rs`.

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{
    glb_buffers, gltf_to_game, read_clips, read_rig, read_rig_from, skin_matrices, Interpolation,
    Pose, Rig, GLTF_TO_GAME,
};

use super::near;
use super::test_glb::{
    animation, armature_in_scene, file_inverse_binds, forearm_turns, matrix, refusal, rig, strip,
    upper_moves, RigFile, BONE, INVERSE_BINDS, INVERSE_BIND_BYTES, KEY_TIMES, LATE_TIMES,
    ROTATIONS, TIMES, TRANSLATIONS, ZERO_TIMES,
};

/// Whether two matrices agree to within a hundred-thousandth or so in every entry.
fn near_mat(a: Mat4, b: Mat4) -> bool {
    a.abs_diff_eq(b, 1e-5)
}

/// Whether two points agree to within a hundred-thousandth of a metre or so, for points
/// several metres from the origin.
fn near_far(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-4
}

#[test]
fn a_glb_with_no_skin_has_no_rig() {
    let read = read_rig(&RigFile::clip_only().glb()).expect("a file with no skin reads");
    assert!(read.is_none(), "{read:?}");
}

#[test]
fn joints_come_back_parents_first_under_their_file_names() {
    // The file lists the forearm before the upper arm it hangs from.
    let read = rig(&RigFile::standard());
    let skeleton = &read.skeleton;
    let names: Vec<&str> = skeleton.joints().iter().map(|j| j.name.as_str()).collect();
    assert_eq!(names, ["Upper", "Forearm"]);
    let parents: Vec<Option<u16>> = skeleton.joints().iter().map(|j| j.parent).collect();
    assert_eq!(parents, [None, Some(0)]);
    for joint in skeleton.joints() {
        assert!(near(joint.rest.translation, BONE), "{joint:?}");
        assert!(near(joint.rest.scale, Vec3::ONE), "{joint:?}");
    }
    // Skin joint 0 (the forearm) is skeleton joint 1, and skin joint 1 is skeleton joint 0.
    assert_eq!(read.joint_remap(), [1, 0]);
    let binds = file_inverse_binds();
    let game_to_gltf = GLTF_TO_GAME.inverse();
    assert!(near_mat(
        skeleton.inverse_bind()[0],
        binds[1] * game_to_gltf
    ));
    assert!(near_mat(
        skeleton.inverse_bind()[1],
        binds[0] * game_to_gltf
    ));
    // An unnamed skin takes its armature's name; a named one keeps its own.
    assert_eq!(skeleton.name(), "Armature");
    let mut named = RigFile::standard();
    named.skins[0] =
        format!(r#"{{"name":"Hero","joints":[0,1],"inverseBindMatrices":{INVERSE_BINDS}}}"#);
    assert_eq!(rig(&named).skeleton.name(), "Hero");
}

#[test]
fn the_root_frame_turns_gltf_up_to_the_games_up() {
    // The turn itself: glTF's up is the game's up, and the point form agrees with the matrix.
    assert!(near(GLTF_TO_GAME.transform_vector3(Vec3::Y), Vec3::Z));
    assert!(near(GLTF_TO_GAME.transform_vector3(Vec3::X), Vec3::X));
    assert!(near(GLTF_TO_GAME.transform_vector3(Vec3::Z), -Vec3::Y));
    let p = Vec3::new(0.3, -1.7, 2.9);
    assert!(near(gltf_to_game(p), GLTF_TO_GAME.transform_point3(p)));
    // The root frame is the stage and the armature, in that order, then the turn.
    let root = rig(&RigFile::standard()).skeleton.root();
    assert!(near_mat(root, GLTF_TO_GAME * armature_in_scene()), "{root}");
}

#[test]
fn a_skinned_vertex_at_rest_stays_where_the_file_puts_it() {
    let rig = rig(&RigFile::standard());
    let skeleton = &rig.skeleton;
    let (upper, forearm) = (0, 1);
    // A vertex beside the forearm, in the strip's own space as the file stores it, and where
    // the renderer stores it in the game's axes (the strip's node not baked in).
    let p = 2.4 * BONE + Vec3::new(0.3, 0.0, 0.1);
    let stored = gltf_to_game(p);
    // At rest, glTF's skinning puts the vertex where the strip's node does.
    let at_rest = gltf_to_game(matrix(strip()).transform_point3(p));
    let mut skin = Vec::new();
    skin_matrices(skeleton, &skeleton.rest_pose(), &mut skin).expect("the rest pose fits");
    for joint in [upper, forearm] {
        let at = skin[joint].transform_point3(stored);
        assert!(
            near_far(at, at_rest),
            "joint {joint}: {at} at rest, the file says {at_rest}"
        );
    }

    // Turn the upper arm about glTF's X and the forearm about its Z: the vertex must land where
    // glTF's own skinning puts it (the joint's placement in the scene times the file's inverse
    // bind, the strip's node dropped), turned into the game's axes.
    let (upper_turn, forearm_turn) = (
        Quat::from_rotation_x(30f32.to_radians()),
        Quat::from_rotation_z(60f32.to_radians()),
    );
    let mut pose: Pose = skeleton.rest_pose();
    pose.locals[upper].rotation = upper_turn;
    pose.locals[forearm].rotation = forearm_turn;
    skin_matrices(skeleton, &pose, &mut skin).expect("the pose fits");
    let upper_in_scene = armature_in_scene() * Mat4::from_rotation_translation(upper_turn, BONE);
    let forearm_in_scene = upper_in_scene * Mat4::from_rotation_translation(forearm_turn, BONE);
    let binds = file_inverse_binds();
    let file_says = [
        (upper, upper_in_scene * binds[1]),
        (forearm, forearm_in_scene * binds[0]),
    ];
    for (joint, file_skin) in file_says {
        let expected = gltf_to_game(file_skin.transform_point3(p));
        let at = skin[joint].transform_point3(stored);
        assert!(
            near_far(at, expected),
            "joint {joint}: {at}, glTF says {expected}"
        );
    }
    // The turn moved the vertex from its rest.
    assert!(!near_far(skin[forearm].transform_point3(stored), at_rest));
}

#[test]
fn a_clip_reads_its_keys_and_duration() {
    let rig = rig(&RigFile::standard());
    let [clip] = rig.clips.as_slice() else {
        panic!("one clip expected, got {:?}", rig.clips);
    };
    assert_eq!(clip.name, "Wave");
    assert_eq!(clip.duration, 1.25);
    let forearm = clip
        .tracks
        .iter()
        .find(|t| t.joint == "Forearm")
        .expect("a forearm track");
    let turns = forearm.rotation.as_ref().expect("the forearm turns");
    assert_eq!(turns.times, KEY_TIMES);
    assert_eq!(turns.interpolation, Interpolation::Linear);
    for (read, written) in turns.values.iter().zip(forearm_turns()) {
        assert!(read.abs_diff_eq(written, 1e-6), "{read} against {written}");
    }
    assert!(forearm.translation.is_none() && forearm.scale.is_none());
    let upper = clip
        .tracks
        .iter()
        .find(|t| t.joint == "Upper")
        .expect("an upper arm track");
    let moves = upper.translation.as_ref().expect("the upper arm moves");
    assert_eq!(moves.times, KEY_TIMES);
    assert_eq!(moves.interpolation, Interpolation::Step);
    assert_eq!(moves.values, upper_moves());

    // It plays on the rig: halfway between the first two keys the forearm is half turned and
    // the upper arm still holds its first key.
    let bound = clip.bind(&rig.skeleton).expect("the clip binds to its rig");
    assert_eq!(
        bound.track_count(),
        2,
        "it moves the forearm and the upper arm"
    );
    let mut pose = Pose::default();
    bound.sample(0.25, false, &mut pose);
    let half = Quat::from_rotation_z(22.5f32.to_radians());
    assert!(
        pose.locals[1].rotation.abs_diff_eq(half, 1e-5),
        "{:?}",
        pose.locals[1]
    );
    assert!(near(pose.locals[0].translation, upper_moves()[0]));
}

#[test]
fn a_clip_starts_at_its_earliest_key_across_tracks_and_lasts_to_its_latest() {
    // One track starting late is fine when another starts at zero; the clip lasts to the
    // latest key of any track.
    let mut late_track = RigFile::standard();
    late_track.animations[0] = animation(
        Some("Wave"),
        &[
            (0, "rotation", TIMES, ROTATIONS, "LINEAR"),
            (1, "translation", LATE_TIMES, TRANSLATIONS, "LINEAR"),
        ],
    );
    assert_eq!(rig(&late_track).clips[0].duration, 1.25);
    let mut late_clip = RigFile::standard();
    late_clip.animations[0] = animation(
        Some("Wave"),
        &[(0, "rotation", LATE_TIMES, ROTATIONS, "LINEAR")],
    );
    let message = refusal(&late_clip);
    assert!(
        message.contains("animation \"Wave\" starts at 0.25 seconds")
            && message.contains("export it starting at zero"),
        "{message}"
    );
    let mut still = RigFile::standard();
    still.animations[0] = animation(
        Some("Wave"),
        &[(0, "rotation", ZERO_TIMES, ROTATIONS, "LINEAR")],
    );
    let message = refusal(&still);
    assert!(
        message.contains("animation \"Wave\" has every key at 0 seconds, so no time passes"),
        "{message}"
    );
}

#[test]
fn a_clip_only_file_reads_its_tracks_by_node_name() {
    let bytes = RigFile::clip_only().glb();
    let gltf = gltf::Gltf::from_slice(&bytes).expect("a glb");
    let buffers = glb_buffers(&gltf).expect("the glb's buffers");
    assert!(read_rig_from(&gltf.document, &buffers)
        .expect("it reads")
        .is_none());
    let clips = read_clips(&gltf.document, &buffers).expect("its clips read");
    let [clip] = clips.as_slice() else {
        panic!("one clip expected, got {clips:?}");
    };
    let bones: Vec<&str> = clip.tracks.iter().map(|t| t.joint.as_str()).collect();
    assert_eq!(bones, ["Forearm", "Upper"]);
    assert_eq!(clip.duration, 1.25);
    // The same clip as the skinned file's own.
    assert_eq!(rig(&RigFile::standard()).clips, clips);
}

/// A forearm node written as a column-major matrix.
fn forearm_as_matrix(m: Mat4) -> String {
    format!(r#"{{"name":"Forearm","matrix":{:?}}}"#, m.to_cols_array())
}

#[test]
fn a_joint_written_as_a_matrix_reads_as_its_placement() {
    let turn = Quat::from_rotation_z(30f32.to_radians());
    let mut file = RigFile::standard();
    file.nodes[0] = forearm_as_matrix(Mat4::from_scale_rotation_translation(
        Vec3::splat(0.8),
        turn,
        BONE,
    ));
    let rig = rig(&file);
    let rest = rig.skeleton.joints()[1].rest;
    assert!(near(rest.translation, BONE), "{rest:?}");
    assert!(rest.rotation.abs_diff_eq(turn, 1e-5), "{rest:?}");
    assert!(near(rest.scale, Vec3::splat(0.8)), "{rest:?}");
}

#[test]
fn a_joint_written_as_a_sheared_matrix_is_refused() {
    let mut sheared = Mat4::from_translation(BONE);
    // X leans into Y: a shear no translation, rotation and scale rebuild.
    sheared.x_axis.y = 0.3;
    let mut file = RigFile::standard();
    file.nodes[0] = forearm_as_matrix(sheared);
    let message = refusal(&file);
    assert!(
        message.contains("joint node \"Forearm\" is written as a matrix with a shear"),
        "{message}"
    );
}

/// A small seeded generator for the changed-file test: a 64-bit linear congruential step,
/// read from its high bits, the same numbers on every machine.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    /// A number below `n`, which is above zero.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The seed and the number of files `no_changed_file_panics_the_reader` tries (each must read
/// as a rig whose numbers are finite, or be refused, and never panic); the environment
/// variables `XRPG_GLB_FUZZ_SEED` and `XRPG_GLB_FUZZ_VARIANTS` replace them, to replay a
/// failure or to try many more by hand.
const FUZZ_SEED: u64 = 0x5eed_61b0;
const FUZZ_VARIANTS: usize = 5_000;

fn from_env(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Whether a rig that read draws: its root frame and inverse binds finite, and the skin
/// matrices of its rest pose and of each clip sampled halfway finite too. A clip that does not
/// bind is a refusal in words, which is fine.
fn rig_is_finite(rig: &Rig) -> bool {
    let skeleton = &rig.skeleton;
    let finite = |matrices: &[Mat4]| matrices.iter().all(|m| m.is_finite());
    if !skeleton.root().is_finite() || !finite(skeleton.inverse_bind()) {
        return false;
    }
    let mut skin = Vec::new();
    if skin_matrices(skeleton, &skeleton.rest_pose(), &mut skin).is_err() || !finite(&skin) {
        return false;
    }
    let mut pose = Pose::default();
    for clip in &rig.clips {
        if let Ok(bound) = clip.bind(skeleton) {
            for share in [0.0, 0.5, 1.0] {
                bound.sample(bound.duration() * share, false, &mut pose);
                if skin_matrices(skeleton, &pose, &mut skin).is_err() || !finite(&skin) {
                    return false;
                }
            }
        }
    }
    true
}

/// Numbers out of all proportion that a broken export or a damaged file can hold.
const EXTREMES: [f32; 4] = [1e-35, 1e20, 1e38, -1e38];

/// The standard file with one number made extreme: a float of the inverse binds, or a node's
/// translation, scale or matrix, set to one of `EXTREMES`, or a matrix given a last row that is
/// not (0, 0, 0, 1).
fn extreme_variant(random: &mut Lcg, standard: &[u8], bin_start: usize) -> Vec<u8> {
    let not_affine = random.below(EXTREMES.len() + 1) == EXTREMES.len();
    let value = if not_affine {
        0.5
    } else {
        EXTREMES[random.below(EXTREMES.len())]
    };
    // A float in a matrix's last row (glam and glTF keep columns, so every fourth float).
    let last_row = |random: &mut Lcg| 4 * random.below(4) + 3;
    if random.below(2) == 0 {
        let mut bytes = standard.to_vec();
        let float = if not_affine {
            16 * random.below(2) + last_row(random)
        } else {
            random.below(32)
        };
        let at = bin_start + INVERSE_BIND_BYTES.start + 4 * float;
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        return bytes;
    }
    let shapes = [
        r#""name":"Forearm","translation":[0,1,0]"#,
        r#""name":"Upper","translation":[0,1,0],"children":[0]"#,
        r#""name":"Armature","children":[1]"#,
        r#""name":"Strip","mesh":0,"skin":0"#,
        r#""name":"Stage","children":[2]"#,
    ];
    let node = random.below(shapes.len());
    let field = match (not_affine, random.below(3)) {
        (false, 0) => format!(r#""translation":[{value:e},1,0]"#),
        (false, 1) => format!(r#""scale":[{value:e},{value:e},{value:e}]"#),
        (false, _) => {
            let mut matrix = Mat4::IDENTITY.to_cols_array();
            matrix[random.below(16)] = value;
            format!(r#""matrix":{matrix:?}"#)
        }
        (true, _) => {
            let mut matrix = Mat4::IDENTITY.to_cols_array();
            matrix[last_row(random)] = value;
            format!(r#""matrix":{matrix:?}"#)
        }
    };
    // A node keeps its name and children; its placement becomes the one field.
    let shape = shapes[node].replace(r#","translation":[0,1,0]"#, "");
    let mut file = RigFile::standard();
    file.nodes[node] = format!("{{{shape},{field}}}");
    file.glb()
}

#[test]
fn no_changed_file_panics_the_reader() {
    let seed = from_env("XRPG_GLB_FUZZ_SEED", FUZZ_SEED);
    let variants = from_env("XRPG_GLB_FUZZ_VARIANTS", FUZZ_VARIANTS as u64) as usize;
    let standard = RigFile::standard().glb();
    // The glb's layout: a 12-byte header, then the JSON chunk's length, type and bytes, then
    // the binary chunk's length, type and bytes.
    let json_len = u32::from_le_bytes([standard[12], standard[13], standard[14], standard[15]]);
    let json = 20..20 + json_len as usize;
    let bin = json.end + 8..standard.len();
    let json_places: Vec<usize> = json
        .clone()
        .filter(|&at| standard[at].is_ascii_alphanumeric())
        .collect();
    let alphabet: Vec<u8> = (b'0'..=b'9')
        .chain(b'a'..=b'z')
        .chain(b'A'..=b'Z')
        .collect();
    let mut random = Lcg(seed);
    let (mut read, mut refused, mut extreme_read) = (0usize, 0usize, 0usize);
    let (mut panicked, mut not_finite) = (Vec::new(), Vec::new());
    for variant in 0..variants {
        // One in four files has one number made extreme; the rest have letters and digits of
        // their JSON changed, and every other one a byte of their binary data too.
        let bytes = if variant % 4 == 3 {
            extreme_variant(&mut random, &standard, bin.start)
        } else {
            let mut bytes = standard.clone();
            for _ in 0..=random.below(3) {
                let at = json_places[random.below(json_places.len())];
                bytes[at] = alphabet[random.below(alphabet.len())];
            }
            if variant % 2 == 1 {
                let at = bin.start + random.below(bin.len());
                bytes[at] = random.next() as u8;
            }
            bytes
        };
        let outcome = std::panic::catch_unwind(|| match read_rig(&bytes) {
            Ok(Some(rig)) => Some(rig_is_finite(&rig)),
            Ok(None) => Some(true),
            Err(_) => None,
        });
        match outcome {
            Ok(Some(true)) if variant % 4 == 3 => {
                read += 1;
                extreme_read += 1;
            }
            Ok(Some(true)) => read += 1,
            Ok(Some(false)) => not_finite.push(variant),
            Ok(None) => refused += 1,
            Err(_) => panicked.push(variant),
        }
    }
    assert!(
        panicked.is_empty(),
        "seed {seed}: {} of {variants} changed files panicked the reader, variants {:?} (replay \
         with XRPG_GLB_FUZZ_SEED={seed})",
        panicked.len(),
        &panicked[..panicked.len().min(20)]
    );
    assert!(
        not_finite.is_empty(),
        "seed {seed}: {} of {variants} changed files read as a rig with numbers that are not \
         finite, variants {:?} (replay with XRPG_GLB_FUZZ_SEED={seed})",
        not_finite.len(),
        &not_finite[..not_finite.len().min(20)]
    );
    // The changes reach the reader: some files still read and some are refused.
    assert!(
        read > 0 && refused > 0 && extreme_read > 0,
        "{read} read ({extreme_read} with an extreme number), {refused} refused"
    );
    println!(
        "seed {seed}: {variants} changed files, {read} read ({extreme_read} with an extreme \
         number), {refused} refused, none panicked, every rig finite"
    );
}
