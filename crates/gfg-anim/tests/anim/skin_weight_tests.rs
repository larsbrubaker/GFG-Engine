// A skinned primitive's bones and weights, read per vertex by the one reader the renderer's
// loader and the art bake share: the rigged strip's come back in the skeleton's bone order with
// weights summing to one, even when the file's weights are so large their sum would overflow a
// float, and up to eight bones a vertex read in the skeleton's order, packed to the front
// whatever slots the file left empty between them; and every attribute the skinning cannot
// trust is refused in words that name it, never read wrong and never a panic: more than eight
// bones, a second set of four without its bones or weights, a missing one, the wrong shape, type
// or normalisation, sparse storage, the wrong count, a view whose stride is shorter than an
// item, a bone past the skin, and weights that are not a number, negative or all zero.

use xrpg_anim::{glb_buffers, parse_glb, read_rig_from, read_skin_weights, AnimError, BoneWeights};

use super::test_glb::{floats, RigFile, FIRST_EXTRA, JOINTS, POSITIONS, WEIGHTS};

/// The strip's vertices.
const VERTICES: usize = 6;

/// The bones and weights of the first primitive of mesh `mesh` in `bytes`, read with the rig's
/// remap.
fn read_bytes(bytes: &[u8], mesh: usize) -> Result<Vec<BoneWeights>, AnimError> {
    let gltf = parse_glb(bytes)?;
    let buffers = glb_buffers(&gltf)?;
    let rig = read_rig_from(&gltf.document, &buffers)?.expect("the file has a rig");
    let mesh = gltf.document.meshes().nth(mesh).expect("the mesh");
    let primitive = mesh.primitives().next().expect("a primitive");
    read_skin_weights(&primitive, &buffers, rig.joint_remap(), VERTICES)
}

/// The words the strip's mesh is refused in when its one primitive has `attributes` (JSON
/// fields) and the file the `extra` accessors (bytes, JSON fields after `bufferView`), which
/// are numbered from `FIRST_EXTRA`.
fn refused_with(attributes: &str, extra: Vec<(Vec<u8>, String)>) -> String {
    match read_bytes(&with_mesh(attributes, extra).glb(), 1) {
        Ok(read) => panic!("the mesh should have been refused, read {read:?}"),
        Err(error) => error.to_string(),
    }
}

/// The standard rig with the strip's node holding a mesh of one primitive with `attributes`,
/// after the standard mesh.
fn with_mesh(attributes: &str, extra: Vec<(Vec<u8>, String)>) -> RigFile {
    let mut file = RigFile::standard();
    file.nodes[3] = file.nodes[3].replace(r#""mesh":0"#, r#""mesh":1"#);
    file.extra_meshes.push(format!(
        r#"{{"primitives":[{{"attributes":{{{attributes}}}}}]}}"#
    ));
    file.extra = extra;
    file
}

/// The standard attributes with `WEIGHTS_0` the first extra accessor.
fn own_weights() -> String {
    format!(r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{FIRST_EXTRA}"#)
}

/// Six vertices' weights as an extra float accessor, the first vertex's `first` and the rest
/// on one bone.
fn weights_with_first(first: [f32; 4]) -> (Vec<u8>, String) {
    let mut values: Vec<f32> = first.to_vec();
    values.extend([1.0, 0.0, 0.0, 0.0].repeat(VERTICES - 1));
    (
        floats(&values),
        r#""componentType":5126,"count":6,"type":"VEC4""#.to_string(),
    )
}

#[test]
fn the_strips_bones_come_in_the_skeletons_order_with_weights_summing_to_one() {
    let read = read_bytes(&RigFile::standard().glb(), 0).expect("the strip's weights read");
    assert_eq!(read.len(), VERTICES);
    // The skin lists the forearm first; the skeleton puts its parent, the upper arm, first. The
    // lower corners are on the upper arm, the upper ones on the forearm.
    let bones: Vec<u16> = read.iter().map(|(joints, _)| joints[0]).collect();
    assert_eq!(bones, [0, 0, 1, 0, 1, 1]);
    for (_, weights) in &read {
        assert_eq!(*weights, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
}

#[test]
fn weights_too_large_to_sum_in_a_float_still_share_the_vertex() {
    let read = read_bytes(
        &with_mesh(
            &own_weights(),
            vec![weights_with_first([3e38, 3e38, 0.0, 0.0])],
        )
        .glb(),
        1,
    )
    .expect("the weights read");
    assert_eq!(read[0].1, [0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
}

/// Six vertices' bones as an extra `u8` accessor, the first vertex's `first` and the rest bone 0.
fn bones_with_first(first: [u8; 4]) -> (Vec<u8>, String) {
    let mut values = first.to_vec();
    values.extend([0u8; 4].repeat(VERTICES - 1));
    (
        values,
        r#""componentType":5121,"count":6,"type":"VEC4""#.to_string(),
    )
}

/// Six vertices' weights as an extra float accessor, the first vertex's `first` and the rest
/// zero.
fn weights_after_first(first: [f32; 4]) -> (Vec<u8>, String) {
    let mut values: Vec<f32> = first.to_vec();
    values.extend([0.0; 4].repeat(VERTICES - 1));
    (
        floats(&values),
        r#""componentType":5126,"count":6,"type":"VEC4""#.to_string(),
    )
}

/// The strip's attributes with all eight bones and weights its own: `JOINTS_0`, `WEIGHTS_0`,
/// `JOINTS_1`, `WEIGHTS_1` the first four extra accessors.
fn eight_bones() -> String {
    let (j0, w0, j1, w1) = (
        FIRST_EXTRA,
        FIRST_EXTRA + 1,
        FIRST_EXTRA + 2,
        FIRST_EXTRA + 3,
    );
    format!(
        r#""POSITION":{POSITIONS},"JOINTS_0":{j0},"WEIGHTS_0":{w0},"JOINTS_1":{j1},"WEIGHTS_1":{w1}"#
    )
}

#[test]
fn eight_bones_on_a_vertex_come_in_the_skeletons_order_summing_to_one() {
    // The skin lists the forearm first and the skeleton the upper arm, so the file's bone 0 is
    // the skeleton's 1 and its 1 the skeleton's 0, in both sets of four.
    let extra = vec![
        bones_with_first([0, 1, 0, 1]),
        weights_with_first([1.0, 1.0, 1.0, 1.0]),
        bones_with_first([1, 0, 1, 0]),
        weights_after_first([1.0, 1.0, 1.0, 2.0]),
    ];
    let read = read_bytes(&with_mesh(&eight_bones(), extra).glb(), 1).expect("eight bones read");
    assert_eq!(read[0].0, [1, 0, 1, 0, 0, 1, 0, 1]);
    let file = [1.0f64, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0];
    assert_eq!(read[0].1, file.map(|w| (w / 9.0) as f32));
    let sum: f64 = read[0].1.iter().map(|&w| f64::from(w)).sum();
    assert!((sum - 1.0).abs() < 1e-6, "{sum}");
    // The other vertices have one bone, in the first set; the second set's zero weights read
    // as bone 0.
    assert_eq!(
        read[1],
        (
            [1, 0, 0, 0, 0, 0, 0, 0],
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        )
    );
}

#[test]
fn bones_with_gaps_across_both_sets_are_packed_to_the_front_in_the_files_order() {
    // Three bones in slots 1, 3 and 4 of the file: they come back in slots 0, 1 and 2, the
    // skin's 0 and 1 taken to the skeleton's 1 and 0.
    let extra = vec![
        bones_with_first([0, 1, 0, 0]),
        weights_with_first([0.0, 1.0, 0.0, 2.0]),
        bones_with_first([0, 0, 0, 0]),
        weights_after_first([1.0, 0.0, 0.0, 0.0]),
    ];
    let read = read_bytes(&with_mesh(&eight_bones(), extra).glb(), 1).expect("the bones read");
    assert_eq!(read[0].0, [0, 1, 1, 0, 0, 0, 0, 0]);
    let file = [1.0f64, 2.0, 1.0].map(|w| (w / 4.0) as f32);
    assert_eq!(
        read[0].1,
        [file[0], file[1], file[2], 0.0, 0.0, 0.0, 0.0, 0.0]
    );
}

#[test]
fn more_than_eight_bones_on_a_vertex_are_refused() {
    for third in ["JOINTS_2", "WEIGHTS_2"] {
        let said = refused_with(
            &format!(r#"{},"{third}":{WEIGHTS}"#, eight_bones()),
            vec![
                bones_with_first([0, 1, 0, 1]),
                weights_with_first([1.0, 1.0, 1.0, 1.0]),
                bones_with_first([1, 0, 1, 0]),
                weights_after_first([1.0, 1.0, 1.0, 2.0]),
            ],
        );
        assert!(
            said.contains(third) && said.contains("at most eight"),
            "{said}"
        );
    }
}

#[test]
fn a_second_set_of_bones_without_its_weights_or_weights_without_bones_is_refused() {
    let said = refused_with(
        &format!(
            r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS},"JOINTS_1":{JOINTS}"#
        ),
        Vec::new(),
    );
    assert!(said.contains("JOINTS_1 but no WEIGHTS_1"), "{said}");
    let said = refused_with(
        &format!(
            r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS},"WEIGHTS_1":{WEIGHTS}"#
        ),
        Vec::new(),
    );
    assert!(said.contains("WEIGHTS_1 but no JOINTS_1"), "{said}");
}

#[test]
fn a_second_set_the_skinning_cannot_trust_is_refused_by_its_name() {
    // Bones that are floats, in the second set.
    let said = refused_with(
        &format!(
            r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS},"JOINTS_1":{WEIGHTS},"WEIGHTS_1":{WEIGHTS}"#
        ),
        Vec::new(),
    );
    assert!(said.contains("JOINTS_1") && said.contains("F32"), "{said}");
    // A negative weight among the fifth to eighth.
    let said = refused_with(
        &format!(
            r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS},"JOINTS_1":{JOINTS},"WEIGHTS_1":{FIRST_EXTRA}"#
        ),
        vec![weights_after_first([0.0, -1.0, 0.0, 0.0])],
    );
    assert!(said.contains("vertex 0") && said.contains("-1"), "{said}");
    // A fifth bone past the skin's two.
    let (j1, w1) = (FIRST_EXTRA, FIRST_EXTRA + 1);
    let said = refused_with(
        &format!(
            r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS},"WEIGHTS_0":{WEIGHTS},"JOINTS_1":{j1},"WEIGHTS_1":{w1}"#
        ),
        vec![
            bones_with_first([7, 0, 0, 0]),
            weights_after_first([1.0, 0.0, 0.0, 0.0]),
        ],
    );
    assert!(said.contains("names bone 7"), "{said}");
}

#[test]
fn a_skinned_primitive_without_weights_is_refused() {
    let said = refused_with(
        &format!(r#""POSITION":{POSITIONS},"JOINTS_0":{JOINTS}"#),
        Vec::new(),
    );
    assert!(said.contains("no WEIGHTS_0"), "{said}");
}

#[test]
fn bones_that_are_floats_are_refused() {
    let said = refused_with(
        &format!(r#""POSITION":{POSITIONS},"JOINTS_0":{WEIGHTS},"WEIGHTS_0":{WEIGHTS}"#),
        Vec::new(),
    );
    assert!(said.contains("JOINTS_0") && said.contains("F32"), "{said}");
}

#[test]
fn bones_marked_normalised_and_integer_weights_not_marked_are_refused() {
    let bones: Vec<u8> = [0u8, 0, 0, 0].repeat(VERTICES);
    let said = refused_with(
        &format!(r#""POSITION":{POSITIONS},"JOINTS_0":{FIRST_EXTRA},"WEIGHTS_0":{WEIGHTS}"#),
        vec![(
            bones,
            r#""componentType":5121,"normalized":true,"count":6,"type":"VEC4""#.to_string(),
        )],
    );
    assert!(
        said.contains("JOINTS_0") && said.contains("marked normalised"),
        "{said}"
    );
    let shares: Vec<u8> = [255u8, 0, 0, 0].repeat(VERTICES);
    let said = refused_with(
        &own_weights(),
        vec![(
            shares,
            r#""componentType":5121,"count":6,"type":"VEC4""#.to_string(),
        )],
    );
    assert!(
        said.contains("WEIGHTS_0") && said.contains("not marked normalised"),
        "{said}"
    );
}

#[test]
fn sparse_weights_are_refused() {
    let (bytes, _) = weights_with_first([1.0, 0.0, 0.0, 0.0]);
    let view = FIRST_EXTRA;
    let said = refused_with(
        &own_weights(),
        vec![(
            bytes,
            format!(
                r#""componentType":5126,"count":6,"type":"VEC4","sparse":{{"count":1,"indices":{{"bufferView":{view},"componentType":5121}},"values":{{"bufferView":{view}}}}}"#
            ),
        )],
    );
    assert!(
        said.contains("WEIGHTS_0") && said.contains("sparse"),
        "{said}"
    );
}

#[test]
fn weights_for_another_number_of_vertices_are_refused() {
    let values = [1.0f32, 0.0, 0.0, 0.0].repeat(VERTICES - 1);
    let said = refused_with(
        &own_weights(),
        vec![(
            floats(&values),
            r#""componentType":5126,"count":5,"type":"VEC4""#.to_string(),
        )],
    );
    assert!(
        said.contains("WEIGHTS_0") && said.contains("number 5, where 6"),
        "{said}"
    );
}

#[test]
fn weights_whose_view_steps_less_than_a_weight_are_refused() {
    // glTF allows a byte stride; one of 8 bytes under items of 16 would have the glTF crate
    // read past the view.
    let file = RigFile::standard().glb();
    let stretched = edit_json(&file, |json| {
        let weights = r#""byteOffset":96,"byteLength":96}"#;
        assert!(
            json.contains(weights),
            "the weights' view is where the file lays it"
        );
        json.replacen(
            weights,
            r#""byteOffset":96,"byteLength":96,"byteStride":8}"#,
            1,
        )
    });
    let said = read_bytes(&stretched, 0)
        .expect_err("the stride is refused")
        .to_string();
    assert!(
        said.contains("WEIGHTS_0") && said.contains("do not fit"),
        "{said}"
    );
}

#[test]
fn a_bone_past_the_skin_is_refused() {
    let mut bones: Vec<u8> = [0u8, 0, 0, 0].repeat(VERTICES);
    bones[8] = 7;
    let said = refused_with(
        &format!(r#""POSITION":{POSITIONS},"JOINTS_0":{FIRST_EXTRA},"WEIGHTS_0":{WEIGHTS}"#),
        vec![(
            bones,
            r#""componentType":5121,"count":6,"type":"VEC4""#.to_string(),
        )],
    );
    assert!(
        said.contains("vertex 2") && said.contains("bone 7") && said.contains("2 bones"),
        "{said}"
    );
}

#[test]
fn weights_not_a_number_negative_or_all_zero_are_refused() {
    for (first, words) in [
        ([f32::NAN, 1.0, 0.0, 0.0], "NaN"),
        ([-0.5, 1.0, 0.0, 0.0], "-0.5"),
        ([0.0; 4], "no weight on any bone"),
    ] {
        let said = refused_with(&own_weights(), vec![weights_with_first(first)]);
        assert!(said.contains("vertex 0") && said.contains(words), "{said}");
    }
}

/// `bytes` (a glb) with its JSON chunk changed by `edit` and padded again.
fn edit_json(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let json = std::str::from_utf8(&bytes[20..20 + json_len]).expect("the JSON");
    let mut json = edit(json.trim_end()).into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let bin = &bytes[20 + json_len..];
    let mut out = Vec::new();
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(((12 + 8 + json.len() + bin.len()) as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&json);
    out.extend(bin);
    out
}
