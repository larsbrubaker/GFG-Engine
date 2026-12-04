//! gfg-drive: intents, the floating stick, held keys, fixed ticks and the walker.

use gfg_drive::{
    first_moving, Direction, FixedTicks, FloatingStick, HeldDirections, MoveIntent, StickSettings,
    Walker, WalkerSpec, Zone,
};
use gfg_math::Angle;

const W: f64 = 400.0;
const H: f64 = 800.0;

fn settings() -> StickSettings {
    StickSettings {
        zone: Zone {
            left: 0.0,
            bottom: 0.0,
            right: 0.66,
            top: 0.4,
        },
        radius: 0.15,
        dead_zone: 0.1,
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn intents_are_cut_to_length_one_and_dead_zones_rescale() {
    let i = MoveIntent::new(3.0, 4.0);
    assert!(close(i.x, 0.6) && close(i.y, 0.8));
    assert_eq!(MoveIntent::new(f64::NAN, 0.0), MoveIntent::ZERO);
    assert_eq!(MoveIntent::from_axes(0.05, 0.0, 0.1), MoveIntent::ZERO);
    let edge = MoveIntent::from_axes(0.55, 0.0, 0.1);
    assert!(
        close(edge.x, 0.5),
        "halfway past the dead zone is half speed"
    );
    assert!(close(MoveIntent::from_axes(1.0, 0.0, 0.1).x, 1.0));
    let first = first_moving(&[
        MoveIntent::ZERO,
        MoveIntent::new(0.0, 1.0),
        MoveIntent::new(1.0, 0.0),
    ]);
    assert_eq!(first, MoveIntent::new(0.0, 1.0));
    assert_eq!(first_moving(&[]), MoveIntent::ZERO);
}

#[test]
fn a_thumb_landing_in_the_zone_takes_the_stick_and_up_is_north() {
    let mut s = FloatingStick::new(settings());
    s.update(&[(7, 100.0, 100.0)], W, H);
    assert_eq!(
        s.intent(),
        MoveIntent::ZERO,
        "the landing point is the centre"
    );
    let rim = 0.15 * W;
    s.update(&[(7, 100.0, 100.0 + rim)], W, H);
    let i = s.intent();
    assert!(close(i.x, 0.0) && close(i.y, 1.0), "{i:?}");
    s.update(&[], W, H);
    assert_eq!(s.intent(), MoveIntent::ZERO, "lifting the thumb stops");
    assert!(s.pose().is_none());
}

#[test]
fn a_touch_outside_the_zone_or_sliding_in_never_takes_the_stick() {
    let mut s = FloatingStick::new(settings());
    s.update(&[(1, 350.0, 100.0)], W, H); // right third: the buttons' side
    s.update(&[(1, 100.0, 100.0)], W, H); // slid into the zone
    s.update(&[(1, 100.0, 180.0)], W, H);
    assert!(s.pose().is_none());
    assert_eq!(s.intent(), MoveIntent::ZERO);
}

#[test]
fn dragging_past_the_rim_pulls_the_centre_along() {
    let mut s = FloatingStick::new(settings());
    s.update(&[(2, 100.0, 100.0)], W, H);
    s.update(&[(2, 100.0, 300.0)], W, H);
    let pose = s.pose().expect("held");
    assert!(close(pose.centre.1, 300.0 - pose.radius));
    // Turning back answers at once: a short pull south is already a full push south.
    s.update(&[(2, 100.0, 300.0 - 2.0 * pose.radius)], W, H);
    assert!(close(s.intent().y, -1.0), "{:?}", s.intent());
}

#[test]
fn a_second_finger_does_not_steal_a_held_stick() {
    let mut s = FloatingStick::new(settings());
    s.update(&[(1, 100.0, 100.0)], W, H);
    s.update(&[(1, 100.0, 100.0), (2, 50.0, 50.0)], W, H);
    assert_eq!(s.pose().expect("held").centre, (100.0, 100.0));
}

#[test]
fn held_keys_walk_diagonals_at_full_speed_and_opposites_cancel() {
    let mut k = HeldDirections::default();
    k.press(Direction::North);
    k.press(Direction::East);
    let i = k.intent();
    assert!(close(i.length(), 1.0) && close(i.x, i.y));
    k.press(Direction::South);
    assert!(close(k.intent().y, 0.0) && close(k.intent().x, 1.0));
    k.clear();
    assert_eq!(k.intent(), MoveIntent::ZERO);
    // W and Up together: letting go of one keeps walking.
    k.press(Direction::North);
    k.press(Direction::North);
    k.release(Direction::North);
    assert!(close(k.intent().y, 1.0));
    assert_eq!(Direction::of_wasd('W'), Some(Direction::North));
    assert_eq!(Direction::of_wasd('q'), None);
}

#[test]
fn fixed_ticks_carry_the_rest_and_drop_a_long_stall() {
    let mut t = FixedTicks::new(0.01, 5);
    assert_eq!(t.advance(0.025), 2);
    assert!((t.alpha() - 0.5).abs() < 1e-6);
    assert_eq!(t.advance(0.006), 1);
    assert_eq!(t.advance(10.0), 5);
    assert!(t.alpha() < 1e-9, "a stall's leftover is dropped");
}

fn spec() -> WalkerSpec {
    WalkerSpec {
        speed: 4.0,
        turn_rate: 360.0,
        radius: 1.2,
    }
}

#[test]
fn a_walker_walks_where_pointed_at_once_and_turns_at_its_rate() {
    let mut w = Walker::new([0.0, 0.0], Angle::quarter_turns(1)); // facing north
    let east = MoveIntent::new(1.0, 0.0);
    w.step(&spec(), east, 0.1);
    assert!(
        close(w.position[0], 0.4) && close(w.position[1], 0.0),
        "it steps sideways"
    );
    assert_eq!(
        w.heading,
        Angle::from_hundredths(9_000 - 3_600),
        "36 degrees in a tenth"
    );
    for _ in 0..3 {
        w.step(&spec(), east, 0.1);
    }
    assert_eq!(
        w.heading,
        Angle::ZERO,
        "it faces east once the turn is done"
    );
    w.step(&spec(), MoveIntent::ZERO, 0.1);
    assert_eq!(w.velocity, [0.0, 0.0]);
    assert_eq!(w.heading, Angle::ZERO, "letting go keeps the facing");
}

#[test]
fn the_same_intents_give_the_same_walk_bit_for_bit() {
    let intents: Vec<MoveIntent> = (0..600)
        .map(|i| {
            let t = i as f64 * 0.013;
            MoveIntent::from_axes((t * 1.7).fract() - 0.5, (t * 0.9).fract() * 1.3 - 0.4, 0.1)
        })
        .collect();
    let walk = || {
        let mut w = Walker::new([2.0, -3.0], Angle::ZERO);
        for &i in &intents {
            w.step(&spec(), i, 1.0 / 60.0);
        }
        (w.position[0].to_bits(), w.position[1].to_bits(), w.heading)
    };
    assert_eq!(walk(), walk());
}

#[test]
fn settings_that_cannot_work_are_refused() {
    assert!(settings().check().is_ok());
    let mut bad = settings();
    bad.zone.left = 0.8;
    assert!(bad.check().is_err());
    assert!(spec().check().is_ok());
    assert!(WalkerSpec {
        speed: 0.0,
        ..spec()
    }
    .check()
    .is_err());
    let read: WalkerSpec =
        serde_json::from_str(r#"{"speed": 4, "turn_rate": 360, "radius": 1.2}"#).expect("reads");
    assert_eq!(read, spec());
    assert!(serde_json::from_str::<WalkerSpec>(
        r#"{"speed": 4, "turn_rate": 360, "radius": 1.2, "x": 1}"#
    )
    .is_err());
}
