// A clip's travel as the file states it: the art bake writes a captured gait's travel per cycle
// into its animation's extras, and the rig carries it so the game plays the gait at the pace its
// feet were baked for, measuring only a clip that states none.

use super::test_glb::{refusal, rig, RigFile};

/// The standard file with `extras` (JSON) on its one animation, "Wave".
fn stating(extras: &str) -> RigFile {
    let mut file = RigFile::standard();
    let animation = file.animations[0].clone();
    file.animations[0] = format!(r#"{{"extras":{extras},{}"#, &animation[1..]);
    file
}

#[test]
fn a_stated_travel_is_read_by_its_clips_name() {
    let rig = rig(&stating(r#"{"travel":1.75}"#));
    assert_eq!(rig.travel.get("Wave"), Some(&1.75));
}

#[test]
fn a_clip_with_no_extras_or_no_travel_states_none() {
    assert!(rig(&RigFile::standard()).travel.is_empty());
    assert!(rig(&stating(r#"{"made_by":"a bake"}"#)).travel.is_empty());
}

#[test]
fn a_travel_that_is_no_distance_is_refused_naming_the_clip() {
    for bad in [
        r#"{"travel":0}"#,
        r#"{"travel":-1.0}"#,
        r#"{"travel":"far"}"#,
    ] {
        let why = refusal(&stating(bad));
        assert!(why.contains("\"Wave\"") && why.contains("travel"), "{why}");
    }
    let why = refusal(&stating("[1,2]"));
    assert!(why.contains("not an object"), "{why}");
}
