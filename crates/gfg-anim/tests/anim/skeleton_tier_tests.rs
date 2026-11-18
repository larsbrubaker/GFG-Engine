// A skeleton's far and near tiers: a skin whose extras name its near bones reads with the far
// bones first and the near after them, each tier parents first, the map from the skin's order
// and the inverse binds following; a skin that names none reads exactly as the walk puts it; a
// clip samples each bone by name the same after the reorder; each malformed near tier is refused
// in words naming the skin and the bone; a skeleton made in code keeps to the same rule; and a
// skeleton may hold up to 512 bones.

use glam::{Mat4, Vec3};
use xrpg_anim::{read_rig, Joint, Pose, Rig, Skeleton, GLTF_TO_GAME, MAX_JOINTS};

use super::joint;
use super::test_glb::{floats, refusal, rig, RigFile, FIRST_EXTRA};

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
