// A skeleton and its bound clips through their byte form (`KeptWriter`, `KeptReader`): a
// shipped body's rig and every clip read back equal to the fresh read, bit for bit, and every
// cut-short run of their bytes refused rather than read or panicking.

use std::path::Path;

use xrpg_anim::{read_rig, BoundClip, KeptReader, KeptWriter, Rig, Skeleton};

fn body_rig() -> Rig {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/meshes/body_elf_slim.glb");
    let bytes = std::fs::read(path).expect("the body's glb reads");
    read_rig(&bytes).expect("it parses").expect("it has a rig")
}

fn kept(rig: &Rig) -> (Vec<u8>, Vec<BoundClip>) {
    let clips: Vec<BoundClip> = (rig.clips.iter())
        .map(|clip| clip.bind(&rig.skeleton).expect("it binds"))
        .collect();
    let mut out = KeptWriter::new();
    rig.skeleton.write_kept(&mut out);
    clips.iter().for_each(|clip| clip.write_kept(&mut out));
    (out.into_bytes(), clips)
}

fn read_back(
    bytes: &[u8],
    clips: usize,
) -> Result<(Skeleton, Vec<BoundClip>), xrpg_anim::AnimError> {
    let mut input = KeptReader::new(bytes);
    let skeleton = Skeleton::read_kept(&mut input)?;
    let clips = (0..clips)
        .map(|_| BoundClip::read_kept(&mut input, &skeleton))
        .collect::<Result<Vec<_>, _>>()?;
    input.finish()?;
    Ok((skeleton, clips))
}

#[test]
fn a_body_rig_and_its_clips_read_back_as_bound() {
    let rig = body_rig();
    assert!(!rig.clips.is_empty(), "the body has clips");
    let (bytes, clips) = kept(&rig);
    let (skeleton, back) = read_back(&bytes, clips.len()).expect("it reads back");
    assert!(skeleton == rig.skeleton, "the skeleton reads back as made");
    assert!(back == clips, "every clip reads back as bound");
}

#[test]
fn every_cut_short_run_is_refused() {
    let rig = body_rig();
    let (bytes, clips) = kept(&rig);
    let stride = (bytes.len() / 3000).max(1);
    for at in (0..bytes.len()).filter(|at| at % stride == 0 || bytes.len() - at < 500) {
        assert!(
            read_back(&bytes[..at], clips.len()).is_err(),
            "{at} of {} read",
            bytes.len()
        );
    }
}

#[test]
fn a_clip_read_against_too_small_a_skeleton_is_refused() {
    let rig = body_rig();
    let clip = rig.clips[0].bind(&rig.skeleton).expect("it binds");
    let mut out = KeptWriter::new();
    clip.write_kept(&mut out);
    let bytes = out.into_bytes();
    let root = rig.skeleton.joints()[0].clone();
    let lone = Skeleton::new(
        "lone",
        vec![root],
        vec![rig.skeleton.inverse_bind()[0]],
        rig.skeleton.root(),
    )
    .expect("one bone is a skeleton");
    assert!(BoundClip::read_kept(&mut KeptReader::new(&bytes), &lone).is_err());
}
