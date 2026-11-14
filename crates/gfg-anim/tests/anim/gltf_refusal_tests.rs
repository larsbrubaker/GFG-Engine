// The files the rig reader refuses, each by the words that name what is wrong: two skins,
// CUBICSPLINE keys, accessors it cannot trust (which must be refused, never panic), nodes that are
// not a tree, numbers that would not draw, joints, clips and channels it cannot read, and a
// buffer outside the file.

use glam::Mat4;

use super::test_glb::{
    animation, floats, refusal, RigFile, FIRST_EXTRA, INVERSE_BINDS, ROTATIONS, TIMES, TRANSLATIONS,
};
use xrpg_anim::read_rig;

#[test]
fn a_cubic_spline_clip_is_refused_saying_to_sample_it() {
    let mut file = RigFile::standard();
    file.animations[0] = animation(
        Some("Wave"),
        &[(0, "rotation", TIMES, ROTATIONS, "CUBICSPLINE")],
    );
    let message = refusal(&file);
    assert!(
        message.contains("animation \"Wave\", node \"Forearm\"")
            && message.contains("CUBICSPLINE")
            && message.contains("export it sampled"),
        "{message}"
    );
}

#[test]
fn two_skins_are_refused() {
    let mut file = RigFile::standard();
    file.skins.push(format!(
        r#"{{"name":"Spare","joints":[0,1],"inverseBindMatrices":{INVERSE_BINDS}}}"#
    ));
    let message = refusal(&file);
    assert!(
        message.contains("2 skins") && message.contains("skin \"Spare\""),
        "{message}"
    );
}

#[test]
fn an_accessor_the_reader_cannot_trust_is_refused_not_a_panic() {
    // Each file adds one accessor (index `FIRST_EXTRA`) and keys or binds with it.
    let moved_by = |bytes: Vec<u8>, fields: &str, path: &str| {
        let mut file = RigFile::standard();
        file.extra.push((bytes, fields.to_string()));
        file.animations[0] = animation(Some("Wave"), &[(0, path, TIMES, FIRST_EXTRA, "LINEAR")]);
        file
    };
    let mut timed_by_bytes = RigFile::standard();
    timed_by_bytes.extra.push((
        vec![0, 1, 2],
        r#""componentType":5121,"normalized":true,"count":3,"type":"SCALAR""#.to_string(),
    ));
    timed_by_bytes.animations[0] = animation(
        Some("Wave"),
        &[(0, "rotation", FIRST_EXTRA, ROTATIONS, "LINEAR")],
    );
    let mut one_bind = RigFile::standard();
    one_bind.extra.push((
        floats(&Mat4::IDENTITY.to_cols_array()),
        r#""componentType":5126,"count":1,"type":"MAT4""#.to_string(),
    ));
    one_bind.skins[0] = format!(r#"{{"joints":[0,1],"inverseBindMatrices":{FIRST_EXTRA}}}"#);
    let mut sparse = RigFile::standard();
    sparse.extra.push((
        vec![0; 4],
        [
            r#""componentType":5126,"count":3,"type":"VEC3","#,
            r#""sparse":{"count":1,"indices":{"bufferView":9,"componentType":5121},"#,
            r#""values":{"bufferView":9}}"#,
        ]
        .concat(),
    ));
    sparse.animations[0] = animation(
        Some("Wave"),
        &[(1, "translation", TIMES, FIRST_EXTRA, "LINEAR")],
    );
    let mut endless = RigFile::standard();
    endless.extra.push((
        floats(&[0.0, f32::INFINITY, 1.0]),
        r#""componentType":5126,"count":3,"type":"SCALAR""#.to_string(),
    ));
    endless.animations[0] = animation(
        Some("Wave"),
        &[(0, "rotation", FIRST_EXTRA, ROTATIONS, "LINEAR")],
    );
    let mut nan_bind = RigFile::standard();
    nan_bind.extra.push((
        floats(&[f32::NAN; 32]),
        r#""componentType":5126,"count":2,"type":"MAT4""#.to_string(),
    ));
    nan_bind.skins[0] = format!(r#"{{"joints":[0,1],"inverseBindMatrices":{FIRST_EXTRA}}}"#);
    let mut short_buffer = RigFile::standard();
    short_buffer.buffer_length = Some(100);
    let cases: Vec<(&str, RigFile, &[&str])> = vec![
        (
            "an inverse bind of numbers that are not finite",
            nan_bind,
            &["skeleton \"Armature\", bone \"Upper\": its inverse bind matrix is not finite"],
        ),
        (
            "a buffer view past the end of its buffer",
            short_buffer,
            &[
                "skin 0 (no name)'s inverse bind matrices lie in buffer view 3",
                "past the buffer's end at 100 bytes",
            ],
        ),
        (
            "key values off a multiple of their component's size",
            moved_by(
                floats(&[0.0; 10]),
                r#""byteOffset":2,"componentType":5126,"count":3,"type":"VEC3""#,
                "translation",
            ),
            &[
                "key values start at byte",
                "F32 components lie on multiples of 4 bytes",
            ],
        ),
        (
            "sparse key values",
            sparse,
            &[
                "animation \"Wave\", node \"Upper\": key values are stored sparse",
                "which is not read: export them dense",
            ],
        ),
        (
            "a rotation of bytes not marked normalised",
            moved_by(
                vec![0; 12],
                r#""componentType":5121,"count":3,"type":"VEC4""#,
                "rotation",
            ),
            &["key values are U8 not marked normalised"],
        ),
        (
            "a key time that is not finite",
            endless,
            &[
                "animation \"Wave\", node \"Forearm\": a key at inf seconds",
                "which is not a finite number",
            ],
        ),
        (
            "a rotation stored as 32-bit integers",
            moved_by(
                vec![0; 48],
                r#""componentType":5125,"count":3,"type":"VEC4""#,
                "rotation",
            ),
            &["animation \"Wave\", node \"Forearm\": key values are Vec4 of U32"],
        ),
        (
            "a translation stored as bytes",
            moved_by(
                vec![0; 9],
                r#""componentType":5121,"normalized":true,"count":3,"type":"VEC3""#,
                "translation",
            ),
            &["key values are Vec3 of U8"],
        ),
        (
            "a translation with no items",
            moved_by(
                floats(&[0.0; 3]),
                r#""componentType":5126,"count":0,"type":"VEC3""#,
                "translation",
            ),
            &["key values have no items"],
        ),
        (
            "fewer values than key times",
            moved_by(
                floats(&[0.0; 6]),
                r#""componentType":5126,"count":2,"type":"VEC3""#,
                "translation",
            ),
            &["key values number 2, where 3 are needed"],
        ),
        (
            "more values than the view holds",
            moved_by(
                floats(&[0.0; 6]),
                r#""componentType":5126,"count":3,"type":"VEC3""#,
                "translation",
            ),
            &["key values do not fit their buffer view"],
        ),
        (
            "key times stored as bytes",
            timed_by_bytes,
            &["key times are Scalar of U8"],
        ),
        (
            "one inverse bind for two joints",
            one_bind,
            &["skin 0 (no name)'s inverse bind matrices number 1, where 2 are needed"],
        ),
    ];
    for (case, file, words) in cases {
        let message = refusal(&file);
        for word in words {
            assert!(message.contains(word), "{case}: {message:?} lacks {word:?}");
        }
    }
}

#[test]
fn each_file_the_reader_cannot_trust_is_refused_by_name() {
    let with = |edit: &dyn Fn(&mut RigFile)| {
        let mut file = RigFile::standard();
        edit(&mut file);
        file
    };
    let wave = |channels: &[(usize, &str, usize, usize, &str)]| animation(Some("Wave"), channels);
    let forearm = |fields: &str| format!(r#"{{"name":"Forearm","translation":[0,1,0],{fields}}}"#);
    let cases: Vec<(&str, RigFile, &[&str])> = vec![
        (
            "a channel moving a node that is not a joint",
            with(&|f| {
                f.nodes.push(r#"{"name":"Lantern"}"#.to_string());
                f.roots = "[4,3,5]".to_string();
                f.animations[0] = wave(&[(5, "translation", TIMES, TRANSLATIONS, "LINEAR")]);
            }),
            &[
                "animation \"Wave\", node \"Lantern\"",
                "not a joint of skin 0",
            ],
        ),
        (
            "a negative rest scale",
            with(&|f| f.nodes[0] = forearm(r#""scale":[-1,-1,-1]"#)),
            &["joint node \"Forearm\"", "negative scale"],
        ),
        (
            "an uneven rest scale",
            with(&|f| f.nodes[0] = forearm(r#""scale":[1,1.5,1]"#)),
            &["joint node \"Forearm\"", "uneven scale"],
        ),
        (
            "two clips of one name",
            with(&|f| {
                f.animations
                    .push(wave(&[(0, "rotation", TIMES, ROTATIONS, "LINEAR")]))
            }),
            &["two animations are named \"Wave\""],
        ),
        (
            "a clip with no name",
            with(&|f| {
                f.animations[0] = animation(None, &[(0, "rotation", TIMES, ROTATIONS, "LINEAR")])
            }),
            &["animation 0 has no name"],
        ),
        (
            "the armature animated",
            with(&|f| f.animations[0] = wave(&[(2, "translation", TIMES, TRANSLATIONS, "LINEAR")])),
            &[
                "node \"Armature\"",
                "holds the root joint of skin 0",
                "key the root joint",
            ],
        ),
        (
            "the stage above the armature animated",
            with(&|f| f.animations[0] = wave(&[(4, "translation", TIMES, TRANSLATIONS, "LINEAR")])),
            &["node \"Stage\"", "holds the root joint of skin 0"],
        ),
        (
            "a joint with no name",
            with(&|f| f.nodes[0] = r#"{"translation":[0,1,0]}"#.to_string()),
            &["node 0 (no name) is a joint with no name"],
        ),
        (
            "two joints of one name",
            with(&|f| f.nodes[0] = r#"{"name":"Upper","translation":[0,1,0]}"#.to_string()),
            &["two joints named \"Upper\""],
        ),
        (
            "morph weights keyed",
            with(&|f| f.animations[0] = wave(&[(3, "weights", TIMES, TIMES, "LINEAR")])),
            &["node \"Strip\"", "morph weights, which are not read yet"],
        ),
        (
            "two root joints",
            with(&|f| {
                f.nodes[1] = r#"{"name":"Upper","translation":[0,1,0]}"#.to_string();
                f.nodes[2] = r#"{"name":"Armature","children":[0,1]}"#.to_string();
            }),
            &[
                "2 root joints",
                "node \"Forearm\"",
                "node \"Upper\"",
                "a second root joint beside the skeleton's root often means a vertex bound to no \
                 bone",
            ],
        ),
        (
            "a skin and an armature with no name",
            with(&|f| f.nodes[2] = r#"{"children":[1]}"#.to_string()),
            &["needs a name", "root joint \"Upper\""],
        ),
        (
            "an armature scaled past what a float holds",
            with(&|f| {
                f.nodes[2] = r#"{"name":"Armature","scale":[1e39,1,1],"children":[1]}"#.to_string()
            }),
            &["skeleton \"Armature\" has a root frame that is not finite numbers"],
        ),
        (
            "a top node written as a matrix of tiny numbers over huge joints",
            with(&|f| {
                f.nodes[4] = format!(
                    r#"{{"name":"Stage","matrix":{:?},"children":[2]}}"#,
                    [1e-35f32; 16]
                );
                f.nodes[0] = r#"{"name":"Forearm","translation":[0,1,0],"scale":[1e20,1e20,1e20]}"#
                    .to_string();
                f.nodes[1] = [
                    r#"{"name":"Upper","translation":[0,1,0],"#,
                    r#""scale":[1e20,1e20,1e20],"children":[0]}"#,
                ]
                .concat();
            }),
            &["skeleton \"Armature\" has a root frame that is not a placement"],
        ),
        (
            "a node named as a child by two nodes",
            with(&|f| {
                f.nodes[4] = r#"{"name":"Stage","children":[2,0]}"#.to_string();
            }),
            &["node 0 (\"Forearm\") is a child of both node 1 (\"Upper\") and node 4 (\"Stage\")"],
        ),
        (
            "a node that is its own child",
            with(&|f| f.nodes[0] = r#"{"name":"Forearm","children":[0]}"#.to_string()),
            &["node 0 (\"Forearm\") is its own child"],
        ),
        (
            "nodes that loop",
            with(&|f| {
                f.nodes
                    .push(r#"{"name":"Loop A","children":[6]}"#.to_string());
                f.nodes.push(r#"{"children":[5]}"#.to_string());
            }),
            &["node 5 (\"Loop A\") is its own ancestor"],
        ),
        (
            "an animation with no channels",
            with(&|f| {
                f.animations[0] = r#"{"name":"Wave","channels":[],"samplers":[]}"#.to_string()
            }),
            &["animation \"Wave\" has no keys"],
        ),
        (
            "a channel moving a node past the end of the list",
            with(&|f| f.animations[0] = wave(&[(9, "translation", TIMES, TRANSLATIONS, "LINEAR")])),
            &["animation \"Wave\", channel 0 moves node 9, but the file has 5"],
        ),
        (
            "a channel keying a part with a misspelt name",
            with(&|f| f.animations[0] = wave(&[(1, "translatiox", TIMES, TRANSLATIONS, "LINEAR")])),
            &[
                "animation \"Wave\", channel 0 keys a part that is none of translation, rotation,",
                "scale and weights",
            ],
        ),
        (
            "a primitive whose POSITION names an accessor past the end",
            with(&|f| {
                f.extra_meshes
                    .push(r#"{"primitives":[{"attributes":{"POSITION":99}}]}"#.to_string())
            }),
            &["mesh 1, primitive 0: POSITION names accessor 99"],
        ),
        (
            "a joint under a node that is not a joint",
            with(&|f| {
                f.nodes[1] = r#"{"name":"Upper","translation":[0,1,0],"children":[5]}"#.to_string();
                f.nodes
                    .push(r#"{"name":"Elbow pad","children":[0]}"#.to_string());
            }),
            &["joint \"Forearm\" hangs under node \"Elbow pad\""],
        ),
    ];
    for (case, file, words) in cases {
        let message = refusal(&file);
        for word in words {
            assert!(message.contains(word), "{case}: {message:?} lacks {word:?}");
        }
    }
}

#[test]
fn a_buffer_outside_the_file_is_refused_without_quoting_all_of_it() {
    // A .gltf whose buffer is written into its address: the message shows only its start.
    let address = format!("data:application/octet-stream;base64,{}", "A".repeat(4000));
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":3000,"uri":"{address}"}}]}}"#
    );
    let message = match read_rig(json.as_bytes()) {
        Ok(_) => panic!("the file should have been refused"),
        Err(error) => error.to_string(),
    };
    assert!(
        message.contains("buffer 0 lies outside the file, at \"data:application/octet-stream")
            && message.contains("…")
            && message.len() < 200,
        "{message}"
    );
}
