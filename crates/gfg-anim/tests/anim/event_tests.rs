// A clip's events as the file states them: the art bake writes a clip's named moments (its `hit`)
// into its animation's extras, and the rig carries them so the game can place an action's clip
// in time with the blow it shows.

use super::test_glb::{refusal, rig, RigFile};

/// The standard file with `extras` (JSON) on its one animation, "Wave" (1.25 seconds long).
fn stating(extras: &str) -> RigFile {
    let mut file = RigFile::standard();
    let animation = file.animations[0].clone();
    file.animations[0] = format!(r#"{{"extras":{extras},{}"#, &animation[1..]);
    file
}

#[test]
fn stated_events_are_read_by_clip_and_name_beside_the_travel() {
    let rig = rig(&stating(
        r#"{"travel":1.5,"events":{"hit":0.5,"release":1.25}}"#,
    ));
    let events = rig.events.get("Wave").expect("Wave's events");
    assert_eq!(events.get("hit"), Some(&0.5));
    assert_eq!(events.get("release"), Some(&1.25));
    assert_eq!(rig.travel.get("Wave"), Some(&1.5));
}

#[test]
fn a_clip_with_no_events_states_none() {
    assert!(rig(&RigFile::standard()).events.is_empty());
    assert!(rig(&stating(r#"{"travel":1.0}"#)).events.is_empty());
}

#[test]
fn an_event_time_off_the_clip_is_refused_naming_the_clip_and_the_event() {
    for bad in [
        r#"{"events":{"hit":1.5}}"#,
        r#"{"events":{"hit":-0.1}}"#,
        r#"{"events":{"hit":"soon"}}"#,
    ] {
        let why = refusal(&stating(bad));
        assert!(
            why.contains("\"Wave\"") && why.contains("\"hit\""),
            "{bad}: {why}"
        );
    }
    let why = refusal(&stating(r#"{"events":[0.5]}"#));
    assert!(why.contains("\"Wave\"") && why.contains("events"), "{why}");
}
