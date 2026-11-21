// A grip clip's handle as the file states it: the art bake writes what a hand closes round into
// the grip's animation extras, with the bones the clip places on it (`held`), and the rig carries
// it, so the game and its tools know the haft a fist was shaped for and which bone lies on it.

use xrpg_anim::{Handle, HandleKind};

use super::test_glb::{refusal, rig, RigFile};

/// The standard file with `extras` (JSON) on its one animation, "Wave".
fn stating(extras: &str) -> RigFile {
    let mut file = RigFile::standard();
    let animation = file.animations[0].clone();
    file.animations[0] = format!(r#"{{"extras":{extras},{}"#, &animation[1..]);
    file
}

#[test]
fn a_stated_handle_is_read_by_clip_beside_the_travel() {
    let rig = rig(&stating(
        r#"{"travel":1.5,"handle":{"id":"haft_13","kind":"haft","radius":0.013,
            "held":["Upper","Forearm"]}}"#,
    ));
    let handle = rig.handles.get("Wave").expect("Wave's handle");
    assert_eq!(
        handle,
        &Handle {
            id: "haft_13".to_string(),
            kind: HandleKind::Haft,
            radius: 0.013,
            held: vec!["Forearm".to_string(), "Upper".to_string()],
        }
    );
    assert!(handle.places("Forearm") && !handle.places("Hand"));
    let none_held = rig_of(r#"{"handle":{"id":"h","kind":"haft","radius":0.01}}"#);
    assert!(
        none_held.handles["Wave"].held.is_empty(),
        "held may be left out"
    );
    assert_eq!(HandleKind::Haft.name(), "haft");
    assert_eq!(rig.travel.get("Wave"), Some(&1.5));
}

fn rig_of(extras: &str) -> xrpg_anim::Rig {
    rig(&stating(extras))
}

#[test]
fn a_clip_with_no_handle_states_none() {
    assert!(rig(&RigFile::standard()).handles.is_empty());
    assert!(rig(&stating(r#"{"travel":1.0}"#)).handles.is_empty());
}

#[test]
fn a_malformed_handle_is_refused_naming_the_clip_and_what_is_wrong() {
    for (bad, names) in [
        (r#"{"handle":"haft_13"}"#, "an object"),
        (r#"{"handle":[0.013]}"#, "an object"),
        (r#"{"handle":{"kind":"haft","radius":0.013}}"#, "no id"),
        (
            r#"{"handle":{"id":"","kind":"haft","radius":0.013}}"#,
            "no id",
        ),
        (
            r#"{"handle":{"id":7,"kind":"haft","radius":0.013}}"#,
            "no id",
        ),
        (
            r#"{"handle":{"id":"h","kind":"knob","radius":0.013}}"#,
            "kinds are haft",
        ),
        (r#"{"handle":{"id":"h","radius":0.013}}"#, "kinds are haft"),
        (r#"{"handle":{"id":"h","kind":"haft"}}"#, "radius"),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0}}"#,
            "radius",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":-0.01}}"#,
            "radius",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":"thin"}}"#,
            "radius",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.013,"raduis":1}}"#,
            "\"raduis\"",
        ),
        // Finite as a double, past the largest f32: infinite as the game reads it.
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":1e300}}"#,
            "radius",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.01,"held":"Upper"}}"#,
            "held",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.01,"held":[3]}}"#,
            "held",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.01,"held":[""]}}"#,
            "held",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.01,"held":["Upper","Upper"]}}"#,
            "held",
        ),
        (
            r#"{"handle":{"id":"h","kind":"haft","radius":0.01,"held":["Hand"]}}"#,
            "\"Hand\", which the skeleton",
        ),
    ] {
        let why = refusal(&stating(bad));
        assert!(
            why.contains("\"Wave\"") && why.contains("handle") && why.contains(names),
            "{bad}: {why}"
        );
    }
}
