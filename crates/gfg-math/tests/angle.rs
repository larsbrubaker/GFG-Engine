//! `Angle`: exact quarter turns, sines close to the platform's, facings found back exactly, the
//! turn toward a facing, and the file form.

use gfg_math::{Angle, FULL_TURN};

#[test]
fn quarter_turns_are_exact() {
    assert_eq!(Angle::quarter_turns(0).sin_cos(), (0.0, 1.0));
    assert_eq!(Angle::quarter_turns(1).sin_cos(), (1.0, 0.0));
    assert_eq!(Angle::quarter_turns(2).sin_cos(), (0.0, -1.0));
    assert_eq!(Angle::quarter_turns(3).sin_cos(), (-1.0, 0.0));
}

#[test]
fn sines_match_the_platform_closely() {
    for h in (0..FULL_TURN).step_by(7) {
        let a = Angle::from_hundredths(h);
        let (s, c) = a.sin_cos();
        let r = a.degrees().to_radians();
        assert!((s - r.sin()).abs() < 1e-14, "sin at {h}");
        assert!((c - r.cos()).abs() < 1e-14, "cos at {h}");
    }
}

#[test]
fn every_facing_gives_its_angle_back() {
    for h in 0..FULL_TURN {
        let a = Angle::from_hundredths(h);
        assert_eq!(Angle::of_facing(a.facing()), Some(a), "angle {h}");
    }
    assert_eq!(Angle::of_facing([0.0, 0.0]), None);
    assert_eq!(Angle::of_facing([f64::NAN, 1.0]), None);
}

#[test]
fn turning_takes_the_short_way_and_stops_on_the_target() {
    let east = Angle::ZERO;
    let north = Angle::quarter_turns(1);
    let south = Angle::quarter_turns(3);
    assert_eq!(east.turn_to(north), 9_000);
    assert_eq!(east.turn_to(south), -9_000);
    assert_eq!(east.turn_to(Angle::quarter_turns(2)), 18_000);
    assert_eq!(
        east.turned_toward(north, 1_000),
        Angle::from_hundredths(1_000)
    );
    assert_eq!(
        east.turned_toward(south, 1_000),
        Angle::from_hundredths(-1_000)
    );
    assert_eq!(east.turned_toward(north, 50_000), north);
    assert_eq!(east.turned_toward(north, -5), east);
    // Across the wrap: 350 degrees toward 10 degrees goes up through 0.
    let a = Angle::from_hundredths(35_000);
    assert_eq!(
        a.turned_toward(Angle::from_hundredths(1_000), 1_500),
        Angle::from_hundredths(500)
    );
}

#[test]
fn a_file_writes_whole_hundredths_and_reads_any_whole_number() {
    let a: Angle = serde_json::from_str("-9000").expect("reads");
    assert_eq!(a, Angle::quarter_turns(3));
    assert_eq!(serde_json::to_string(&a).expect("writes"), "27000");
    assert!(serde_json::from_str::<Angle>("1.5").is_err());
}
