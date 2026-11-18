// A skeleton's far and near tiers: a skin whose extras name its near bones reads with the far
// bones first and the near after them, each tier parents first, the map from the skin's order
// and the inverse binds following; a skin that names none reads exactly as the walk puts it; a
// clip samples each bone by name the same after the reorder; each malformed near tier is refused
// in words naming the skin and the bone; a skeleton made in code keeps to the same rule; a
// skeleton may hold up to 512 bones; and a far pose (sampled, blended, turned into model and
// skin matrices) is the whole pose's prefix bit for bit, on a skeleton made in code and on the
// hero's 138-bone body, with `Pose::fit` between the tiers and every other bone count refused.

use std::time::Instant;

use glam::{Mat4, Quat, Vec3};
use xrpg_anim::{
    model_matrices, read_rig, skin_matrices, BoundClip, Clip, Interpolation, Joint, Pose, Rig,
    Skeleton, Track, Transform, GLTF_TO_GAME, MAX_JOINTS,
};

use super::test_glb::{floats, refusal, rig, RigFile, FIRST_EXTRA};
use super::{channel, joint, yaw};

/// The tree's joints by node index: (name, children). Node 0 is the jaw and node 1 the spine,
/// which the standard animation turns and moves; node 2 is the armature and node 9 the strip.
const TREE: [(usize, &str, &[usize]); 9] = [
    (0, "Jaw", &[]),
    (1, "Spine", &[10, 8]),
    (3, "Hips", &[1, 4, 6]),
    (4, "ThighTwist", &[5]),
    (5, "TwistHelper", &[]),
    (6, "Thigh", &[7]),
    (7, "Shin", &[]),
    (8, "Head", &[0]),
    (10, "SpineTwist", &[]),
];

/// The near tier the tests name: a twist and its helper, the jaw and a spine twist.
const NEAR: &str = r#"["Jaw","ThighTwist","TwistHelper","SpineTwist"]"#;

/// The inverse bind of the skin's joint `file`, as the file writes it: a move of its own, so
/// each joint's can be told apart.
fn file_bind(file: usize) -> Mat4 {
    Mat4::from_translation(Vec3::new(file as f32, 0.5, -0.25))
}

/// The skinned tree with the standard animation ("Wave": the jaw turned, the spine moved), the
/// skin named "Body" with `extras` (none for `None`) and an inverse bind per joint.
fn tree(extras: Option<&str>) -> RigFile {
    let mut file = RigFile::standard();
    let mut nodes = vec![String::new(); 11];
    for (index, name, children) in TREE {
        nodes[index] =
            format!(r#"{{"name":"{name}","translation":[0,1,0],"children":{children:?}}}"#);
    }
    nodes[2] = r#"{"name":"Armature","children":[3]}"#.to_string();
    nodes[9] = r#"{"name":"Strip","mesh":0,"skin":0}"#.to_string();
    file.nodes = nodes;
    file.roots = "[2,9]".to_string();
    let joints: Vec<usize> = TREE.iter().map(|(index, ..)| *index).collect();
    let binds: Vec<f32> = (0..joints.len())
        .flat_map(|file| file_bind(file).to_cols_array())
        .collect();
    file.extra.push((
        floats(&binds),
        format!(
            r#""componentType":5126,"count":{},"type":"MAT4""#,
            joints.len()
        ),
    ));
    let extras = extras.map_or(String::new(), |extras| format!(r#","extras":{extras}"#));
    file.skins = vec![format!(
        r#"{{"name":"Body","joints":{joints:?},"inverseBindMatrices":{FIRST_EXTRA}{extras}}}"#
    )];
    file
}

/// The tree with its skin's extras naming `near` as the near tier.
fn tree_with_near(near: &str) -> RigFile {
    tree(Some(&format!(r#"{{"near":{near}}}"#)))
}

fn names(rig: &Rig) -> Vec<&str> {
    rig.skeleton
        .joints()
        .iter()
        .map(|j| j.name.as_str())
        .collect()
}

fn parents(rig: &Rig) -> Vec<Option<u16>> {
    rig.skeleton.joints().iter().map(|j| j.parent).collect()
}

#[test]
fn near_bones_come_after_the_far_each_tier_parents_first() {
    let read = rig(&tree_with_near(NEAR));
    assert_eq!(
        names(&read),
        [
            "Hips",
            "Spine",
            "Head",
            "Thigh",
            "Shin",
            "SpineTwist",
            "Jaw",
            "ThighTwist",
            "TwistHelper"
        ]
    );
    assert_eq!(
        parents(&read),
        [
            None,
            Some(0),
            Some(1),
            Some(0),
            Some(3),
            Some(1),
            Some(2),
            Some(0),
            Some(7)
        ]
    );
    assert_eq!(read.skeleton.far_len(), 5);
    assert_eq!(read.skeleton.near_len(), 4);
    // The skin lists Jaw, Spine, Hips, ThighTwist, TwistHelper, Thigh, Shin, Head, SpineTwist.
    assert_eq!(read.joint_remap(), [6, 1, 0, 7, 8, 3, 4, 2, 5]);
    // Each joint keeps its own inverse bind wherever it now stands.
    let game_to_gltf = GLTF_TO_GAME.inverse();
    for (file, &at) in read.joint_remap().iter().enumerate() {
        let bind = read.skeleton.inverse_bind()[usize::from(at)];
        assert!(
            bind.abs_diff_eq(file_bind(file) * game_to_gltf, 1e-6),
            "skin joint {file} (skeleton bone {at}) has the inverse bind {bind}"
        );
    }
}

#[test]
fn a_skin_that_names_no_near_tier_reads_as_the_walk_puts_it() {
    let plain = rig(&tree(None));
    assert_eq!(
        names(&plain),
        [
            "Hips",
            "Spine",
            "SpineTwist",
            "Head",
            "Jaw",
            "ThighTwist",
            "TwistHelper",
            "Thigh",
            "Shin"
        ]
    );
    assert_eq!(plain.joint_remap(), [4, 1, 0, 5, 6, 7, 8, 3, 2]);
    assert_eq!(plain.skeleton.far_len(), plain.skeleton.len());
    assert_eq!(plain.skeleton.near_len(), 0);
    // Extras with no near, and a near that names nothing, read the same rig exactly.
    for extras in [r#"{}"#, r#"{"other":1}"#, r#"{"near":[]}"#] {
        assert_eq!(rig(&tree(Some(extras))), plain, "{extras}");
    }
    let standard = rig(&RigFile::standard());
    assert_eq!(standard.skeleton.far_len(), 2);
}

#[test]
fn a_clip_samples_each_bone_by_name_the_same_after_the_reorder() {
    let plain = rig(&tree(None));
    let tiered = rig(&tree_with_near(NEAR));
    let bound = |rig: &Rig| {
        let clip = rig.clips.iter().find(|c| c.name == "Wave").expect("Wave");
        clip.bind(&rig.skeleton).expect("Wave binds")
    };
    let (plain_clip, tiered_clip) = (bound(&plain), bound(&tiered));
    let (mut plain_pose, mut tiered_pose) = (Pose::default(), Pose::default());
    for time in [0.0, 0.3, 0.5, 0.9, 1.25] {
        plain_clip.sample(time, false, &mut plain_pose);
        tiered_clip.sample(time, false, &mut tiered_pose);
        for (at, bone) in plain.skeleton.joints().iter().enumerate() {
            let there = tiered.skeleton.joint_index(&bone.name).expect("the bone");
            assert_eq!(
                plain_pose.locals[at], tiered_pose.locals[there],
                "{} at {time} s",
                bone.name
            );
        }
    }
    // The clip moves both tiers: the jaw (near) turns and the spine (far) has stepped up.
    tiered_clip.sample(0.6, false, &mut tiered_pose);
    let rest = tiered.skeleton.rest_pose();
    for name in ["Jaw", "Spine"] {
        let at = tiered.skeleton.joint_index(name).expect("the bone");
        assert_ne!(tiered_pose.locals[at], rest.locals[at], "{name}");
    }
}

#[test]
fn a_far_bone_under_a_near_one_is_refused_naming_both() {
    let message = refusal(&tree_with_near(r#"["Spine"]"#));
    assert!(
        message.contains("skin \"Body\"")
            && message.contains("far joint \"SpineTwist\" hangs under near joint \"Spine\""),
        "{message}"
    );
}

#[test]
fn a_near_root_is_refused_naming_it() {
    // The root alone, and every joint with it: either way a far figure would pose nothing.
    for near in [
        r#"["Hips"]"#,
        r#"["Hips","Spine","SpineTwist","Head","Jaw","ThighTwist","TwistHelper","Thigh","Shin"]"#,
    ] {
        let message = refusal(&tree_with_near(near));
        assert!(
            message.contains("skin \"Body\"")
                && message.contains("near names the root joint \"Hips\""),
            "{near}: {message}"
        );
    }
}

#[test]
fn a_malformed_near_tier_is_refused_in_words() {
    let cases = [
        (
            tree_with_near(r#"["Jaw","Tail"]"#),
            "near names \"Tail\", but the skin has no joint of that name",
        ),
        (
            tree_with_near(r#"["Jaw","SpineTwist","Jaw"]"#),
            "near names \"Jaw\" twice",
        ),
        (
            tree_with_near(r#""Jaw""#),
            "near is \"Jaw\", not a list of the near tier's joint names",
        ),
        (
            tree_with_near(r#"["Jaw",3]"#),
            "near holds 3, not a joint's name",
        ),
        (
            tree(Some(r#"["Jaw"]"#)),
            "extras are [\"Jaw\"], not an object",
        ),
    ];
    for (file, words) in cases {
        let message = refusal(&file);
        assert!(
            message.contains("skin \"Body\"") && message.contains(words),
            "expected \"{words}\" in: {message}"
        );
    }
}

/// A root, a far child and a near child of the root, for skeletons made in code.
fn three() -> Vec<Joint> {
    vec![
        joint("hips", None, Vec3::ZERO),
        joint("spine", Some(0), Vec3::Z),
        joint("twist", Some(0), Vec3::X),
    ]
}

fn tiered(joints: Vec<Joint>, far_len: usize) -> Result<Skeleton, String> {
    let binds = vec![Mat4::IDENTITY; joints.len()];
    Skeleton::tiered("rig", joints, far_len, binds, Mat4::IDENTITY).map_err(|e| e.to_string())
}

#[test]
fn a_skeleton_made_in_code_keeps_its_far_tier_first() {
    let skeleton = tiered(three(), 2).expect("two far bones and a near one");
    assert_eq!((skeleton.far_len(), skeleton.near_len()), (2, 1));
    let all_far =
        Skeleton::new("rig", three(), vec![Mat4::IDENTITY; 3], Mat4::IDENTITY).expect("all far");
    assert_eq!((all_far.far_len(), all_far.near_len()), (3, 0));

    // The spine, a far bone, under the twist, which is past the far tier.
    let mut far_under_near = three();
    far_under_near[1].parent = Some(2);
    let message = tiered(far_under_near, 2).expect_err("the spine under the twist");
    assert!(
        message.contains("far bone \"spine\" hangs under near bone \"twist\""),
        "{message}"
    );
    // Every bone near, the root with them.
    let message = tiered(three(), 0).expect_err("a near root");
    assert!(
        message.contains("skeleton \"rig\": root bone \"hips\" is in the near tier"),
        "{message}"
    );
    let message = tiered(three(), 4).expect_err("a far tier past the bones");
    assert!(
        message.contains("has 3 bones, fewer than the 4 its far tier is said to hold"),
        "{message}"
    );
}

/// A skin of `count` joints: a root with every other joint its child.
fn fan(count: usize) -> RigFile {
    let mut file = RigFile::standard();
    let children: Vec<usize> = (1..count).collect();
    file.nodes = vec![format!(r#"{{"name":"Root","children":{children:?}}}"#)];
    file.nodes
        .extend((1..count).map(|i| format!(r#"{{"name":"Bone{i}","translation":[0,1,0]}}"#)));
    file.nodes
        .push(r#"{"name":"Strip","mesh":0,"skin":0}"#.to_string());
    file.roots = format!("[0,{count}]");
    let joints: Vec<usize> = (0..count).collect();
    file.skins = vec![format!(r#"{{"name":"Fan","joints":{joints:?}}}"#)];
    file
}

#[test]
fn a_skeleton_holds_up_to_512_bones() {
    assert_eq!(MAX_JOINTS, 512);
    for count in [300, MAX_JOINTS] {
        let read = read_rig(&fan(count).glb())
            .unwrap_or_else(|e| panic!("{count} joints: {e}"))
            .expect("a rig");
        assert_eq!(read.skeleton.len(), count);
    }
    let message = refusal(&fan(MAX_JOINTS + 1));
    assert!(
        message.contains("skin \"Fan\" has 513 joints, more than the 512 a skeleton may have"),
        "{message}"
    );
}

/// Hips, spine and head far, then a hip twist and a jaw near, each turned and placed off its
/// parent, with inverse binds and a root frame of their own, so every matrix carries bits.
fn posed_tiers() -> Skeleton {
    let turned = |name: &str, parent: Option<u16>, at: Vec3, degrees: f32| Joint {
        rest: Transform {
            translation: at,
            rotation: Quat::from_rotation_x(degrees.to_radians()),
            scale: Vec3::splat(1.0 + degrees / 1000.0),
        },
        ..joint(name, parent, at)
    };
    let joints = vec![
        turned("hips", None, Vec3::new(0.1, 0.2, 1.0), 3.0),
        turned("spine", Some(0), Vec3::new(0.0, 0.05, 0.3), 7.0),
        turned("head", Some(1), Vec3::new(0.0, 0.02, 0.4), -11.0),
        turned("twist", Some(0), Vec3::new(0.15, 0.0, -0.1), 13.0),
        turned("jaw", Some(2), Vec3::new(0.0, 0.08, 0.1), 17.0),
    ];
    let binds = (0..joints.len())
        .map(|i| Mat4::from_rotation_y(0.1 * i as f32) * Mat4::from_translation(Vec3::splat(-0.3)))
        .collect();
    let root = GLTF_TO_GAME * Mat4::from_scale(Vec3::splat(0.97));
    Skeleton::tiered("tiers", joints, 3, binds, root).expect("three far bones and two near")
}

/// A clip that turns and moves every bone of `posed_tiers`, far and near, `phase` apart.
fn moving_clip(name: &str, phase: f32) -> Clip {
    let track = |bone: &str, degrees: f32| Track {
        joint: bone.to_string(),
        translation: Some(channel(
            &[
                (0.0, Vec3::ZERO),
                (0.6, Vec3::new(0.03, -0.02, 0.05) * phase),
            ],
            Interpolation::Linear,
        )),
        rotation: Some(channel(
            &[(0.0, yaw(phase)), (0.4, yaw(degrees)), (1.0, yaw(-degrees))],
            Interpolation::Linear,
        )),
        scale: None,
    };
    Clip {
        name: name.to_string(),
        duration: 1.0,
        tracks: ["jaw", "spine", "twist", "head", "hips"]
            .iter()
            .enumerate()
            .map(|(i, bone)| track(bone, phase * (i as f32 + 1.0)))
            .collect(),
    }
}

fn bits(matrices: &[Mat4]) -> Vec<[u32; 16]> {
    (matrices.iter())
        .map(|m| m.to_cols_array().map(f32::to_bits))
        .collect()
}

/// Samples `clips` at each of `times`, blends the first two, and holds the far pose's locals,
/// model matrices and skin matrices to the first `far_len` of the whole pose's, bit for bit.
fn far_is_the_near_prefix(skeleton: &Skeleton, clips: [&BoundClip; 2], times: &[f32]) {
    let (far, all) = (skeleton.far_len(), skeleton.len());
    assert!(far < all, "{} has a near tier", skeleton.name());
    let mut poses = [(); 6].map(|()| Pose::default());
    let [far_a, far_b, near_a, near_b, far_blend, near_blend] = &mut poses;
    let (mut far_out, mut near_out) = (Vec::new(), Vec::new());
    for &time in times {
        clips[0]
            .sample_bones(time, true, far, far_a)
            .expect("far a");
        clips[1]
            .sample_bones(time * 0.7, true, far, far_b)
            .expect("far b");
        clips[0]
            .sample_bones(time, true, all, near_a)
            .expect("near a");
        clips[1].sample(time * 0.7, true, near_b);
        assert_eq!(far_a.locals.len(), far);
        assert_eq!(
            far_a.locals[..],
            near_a.locals[..far],
            "sampled at {time} s"
        );
        assert_eq!(
            far_b.locals[..],
            near_b.locals[..far],
            "sampled at {time} s"
        );
        Pose::blend(far_a, far_b, 0.35, far_blend).expect("far blend");
        Pose::blend(near_a, near_b, 0.35, near_blend).expect("near blend");
        for (far_pose, near_pose) in [(&*far_a, &*near_a), (&*far_blend, &*near_blend)] {
            model_matrices(skeleton, far_pose, &mut far_out).expect("far model");
            model_matrices(skeleton, near_pose, &mut near_out).expect("near model");
            assert_eq!(far_out.len(), far);
            assert_eq!(bits(&far_out), bits(&near_out[..far]), "model at {time} s");
            skin_matrices(skeleton, far_pose, &mut far_out).expect("far skin");
            skin_matrices(skeleton, near_pose, &mut near_out).expect("near skin");
            assert_eq!(bits(&far_out), bits(&near_out[..far]), "skin at {time} s");
        }
    }
}

const TIMES: [f32; 6] = [0.0, 0.13, 0.37, 0.5, 0.81, 2.6];

#[test]
fn a_far_pose_is_the_whole_poses_prefix_bit_for_bit() {
    let skeleton = posed_tiers();
    let a = moving_clip("sway", 9.0)
        .bind(&skeleton)
        .expect("sway binds");
    let b = moving_clip("lean", -23.0)
        .bind(&skeleton)
        .expect("lean binds");
    far_is_the_near_prefix(&skeleton, [&a, &b], &TIMES);
    // The near bones move too, so the whole pose is more than its far prefix at rest.
    let mut pose = Pose::default();
    a.sample(0.37, true, &mut pose);
    let rest = skeleton.rest_pose();
    assert_ne!(pose.locals[3..], rest.locals[3..]);
}

/// The hero's body, its 138 bones in two tiers, and its clips bound to it.
fn hero() -> (Skeleton, Vec<BoundClip>) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/meshes/body_human_heavy.glb"
    );
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let rig = read_rig(&bytes).expect("the hero reads").expect("a skin");
    let clips = (rig.clips.iter())
        .map(|clip| clip.bind(&rig.skeleton).expect("binds"))
        .collect();
    (rig.skeleton, clips)
}

#[test]
fn the_heros_far_pose_is_its_whole_poses_prefix_bit_for_bit() {
    let (skeleton, clips) = hero();
    assert_eq!((skeleton.far_len(), skeleton.len()), (63, 138));
    let clip = |name: &str| {
        (clips.iter())
            .find(|clip| clip.name() == name)
            .unwrap_or_else(|| panic!("the hero has no clip \"{name}\""))
    };
    far_is_the_near_prefix(&skeleton, [clip("walk"), clip("run")], &TIMES);
    far_is_the_near_prefix(&skeleton, [clip("idle"), clip("armed")], &TIMES);
}

#[test]
fn fit_grows_a_far_pose_with_near_bones_at_rest_and_cuts_a_whole_one() {
    let skeleton = posed_tiers();
    let clip = moving_clip("sway", 9.0).bind(&skeleton).expect("binds");
    let (mut far, mut all) = (Pose::default(), Pose::default());
    clip.sample_bones(0.5, false, 3, &mut far).expect("far");
    clip.sample(0.5, false, &mut all);

    let mut grown = far.clone();
    grown.fit(&skeleton, 5).expect("grows to every bone");
    let rest = skeleton.rest_pose();
    assert_eq!(grown.locals[..3], far.locals[..]);
    assert_eq!(grown.locals[3..], rest.locals[3..]);
    // A grown pose blends with a whole one: a far death's last pose eased into a near clip.
    Pose::blend(&grown, &all, 0.5, &mut Pose::default()).expect("same length");

    let mut cut = all.clone();
    cut.fit(&skeleton, 3).expect("cuts to the far tier");
    assert_eq!(cut, far);
    // Fitting to the length a pose already has changes nothing.
    for (pose, bones) in [(&far, 3), (&all, 5)] {
        let mut same = pose.clone();
        same.fit(&skeleton, bones).expect("fits");
        assert_eq!(&same, pose);
    }

    for bones in [0, 2, 4, 6] {
        let message = cut
            .fit(&skeleton, bones)
            .expect_err("neither tier")
            .to_string();
        assert!(
            message.contains(&format!(
                "fitting a pose: the length asked for, a pose of {bones} bones does not fit \
                 skeleton \"tiers\", whose far tier is 3 bones of 5"
            )),
            "{message}"
        );
    }
    let mut misfit = Pose {
        locals: rest.locals[..4].to_vec(),
    };
    let message = misfit.fit(&skeleton, 5).expect_err("4 bones").to_string();
    assert!(
        message.contains(
            "fitting a pose to 5 bones: the pose of 4 bones does not fit skeleton \"tiers\", \
             whose far tier is 3 bones of 5"
        ),
        "{message}"
    );
}

#[test]
fn a_bone_count_of_neither_tier_is_refused_sampling_posing_and_blending() {
    let skeleton = posed_tiers();
    let clip = moving_clip("sway", 9.0).bind(&skeleton).expect("binds");
    let mut pose = Pose::default();
    for bones in [0, 1, 4, 6] {
        let message = (clip.sample_bones(0.2, true, bones, &mut pose))
            .expect_err("neither tier")
            .to_string();
        assert!(
            message.contains(&format!(
                "sampling clip \"sway\" into a pose of {bones} bones does not fit skeleton \
                 \"tiers\", whose far tier is 3 bones of 5"
            )),
            "{message}"
        );
    }
    let rest = skeleton.rest_pose();
    let mut out = Vec::new();
    for bones in [1, 4] {
        let short = Pose {
            locals: rest.locals[..bones].to_vec(),
        };
        for result in [
            model_matrices(&skeleton, &short, &mut out),
            skin_matrices(&skeleton, &short, &mut out),
        ] {
            let message = result.expect_err("neither tier").to_string();
            assert!(
                message.contains(&format!("a pose of {bones} bones does not fit")),
                "{message}"
            );
        }
    }
    // An all-far skeleton names its one tier.
    let arm = super::arm();
    let message = (model_matrices(&arm, &Pose::default(), &mut out))
        .expect_err("no bones")
        .to_string();
    assert!(message.contains("which has 3 bones, all far"), "{message}");

    let mut far = Pose::default();
    clip.sample_bones(0.2, true, 3, &mut far).expect("far");
    clip.sample(0.2, true, &mut pose);
    let message = (Pose::blend(&far, &pose, 0.5, &mut Pose::default()))
        .expect_err("3 bones with 5")
        .to_string();
    assert!(
        message.contains(
            "cannot blend a pose of 3 bones with one of 5: they are poses of different tiers or \
             different skeletons; Pose::fit brings a pose of one tier to the other's length"
        ),
        "{message}"
    );
}

/// How long sampling a clip and posing its skin matrices takes the hero at each tier, printed
/// (run with `--nocapture`): a measure, not a bound, since a loaded machine slows either run,
/// so what it holds is that each tier poses its own number of bones.
#[test]
fn the_heros_far_and_whole_tiers_are_timed() {
    let (skeleton, clips) = hero();
    let walk = (clips.iter())
        .find(|clip| clip.name() == "walk")
        .expect("walk");
    let (mut pose, mut out) = (Pose::default(), Vec::new());
    const ROUNDS: u32 = 4000;
    let mut measure = |bones: usize| {
        let start = Instant::now();
        for round in 0..ROUNDS {
            let time = round as f32 * 0.004;
            walk.sample_bones(time, true, bones, &mut pose)
                .expect("samples");
            skin_matrices(&skeleton, &pose, &mut out).expect("poses");
        }
        assert_eq!(out.len(), bones);
        start.elapsed() / ROUNDS
    };
    // Once each to warm the buffers and caches, then measured.
    let _ = (measure(skeleton.len()), measure(skeleton.far_len()));
    let (all, far) = (measure(skeleton.len()), measure(skeleton.far_len()));
    println!(
        "the hero's walk sampled and posed: {far:?} at {} far bones, {all:?} at all {}",
        skeleton.far_len(),
        skeleton.len()
    );
}
