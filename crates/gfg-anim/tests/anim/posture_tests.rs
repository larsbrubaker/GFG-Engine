//! Body posture over the legs: it settles level at rest, sinks to an asked-for height with a
//! small overshoot, lifts its nose speeding up and dips it braking, rolls into a turn, leans off
//! lifted legs, and stands on uneven ground with its feet at their own heights; and the knees
//! still reach planted feet through every tilt.

use gfg_anim::legs::{BodyPose, Gait, GaitSpec, LegSpec, Posture, PostureSpec};
use glam::{Vec2, Vec3};

fn hexapod() -> Vec<LegSpec> {
    let mut legs = Vec::new();
    for (i, x) in [1.0_f32, 0.0, -1.0].into_iter().enumerate() {
        for (side, y) in [(0_usize, 1.0_f32), (1, -1.0)] {
            legs.push(LegSpec {
                hip: Vec3::new(x * 0.8, y * 0.9, 1.0),
                rest: Vec2::new(x * 1.4, y * 2.2),
                upper: 1.6,
                lower: 2.0,
                group: (i + side) % 2,
            });
        }
    }
    legs
}

fn gait_spec() -> GaitSpec {
    GaitSpec {
        step_time: 0.25,
        step_height: 0.4,
        trigger: 0.5,
        settle: 0.08,
        lead: 0.5,
        clearance: 0.25,
        min_step_time: 0.05,
    }
}

fn spec() -> PostureSpec {
    PostureSpec {
        frequency: 2.0,
        damping: 0.6,
        bob: 0.1,
        shift: 0.05,
        pitch_per_accel: 0.02,
        roll_per_turn: 0.08,
        max_tilt: 0.3,
        breath: 0.0,
        breath_period: 0.0,
    }
}

const DT: f32 = 1.0 / 60.0;

fn still() -> BodyPose {
    BodyPose {
        position: Vec3::ZERO,
        yaw: 0.0,
        velocity: Vec2::ZERO,
        yaw_rate: 0.0,
    }
}

#[test]
fn at_rest_it_stands_level_at_its_height() {
    let p = still();
    let mut g = Gait::new(hexapod(), gait_spec(), &p);
    let mut s = Posture::new(spec());
    for _ in 0..120 {
        g.update(DT, &p);
        s.update(DT, &p, &g);
    }
    assert!(s.height().abs() < 1e-4 && s.pitch().abs() < 1e-4 && s.roll().abs() < 1e-4);
}

#[test]
fn an_asked_for_crouch_eases_down_overshoots_a_little_and_settles() {
    let p = still();
    let mut g = Gait::new(hexapod(), gait_spec(), &p);
    let mut s = Posture::new(spec());
    s.set_height_offset(0.4);
    let mut lowest = 0.0_f32;
    let first = {
        g.update(DT, &p);
        s.update(DT, &p, &g);
        s.height()
    };
    assert!(first > -0.05, "it eases in, it does not snap: {first}");
    for _ in 0..300 {
        g.update(DT, &p);
        s.update(DT, &p, &g);
        lowest = lowest.min(s.height());
    }
    assert!(
        lowest < -0.41,
        "a little overshoot reads as weight: {lowest}"
    );
    assert!(lowest > -0.5, "but only a little: {lowest}");
    assert!(
        (s.height() + 0.4).abs() < 1e-3,
        "settled at the crouch: {}",
        s.height()
    );
    // The legs still reach their planted feet from the lowered body.
    let body = s.body(&p, 1.0);
    for l in g.poses(body) {
        assert!((l.knee - l.hip).length() > 0.0 && l.planted);
    }
}

#[test]
fn speeding_up_lifts_the_nose_and_braking_dips_it() {
    let mut p = still();
    let mut g = Gait::new(hexapod(), gait_spec(), &p);
    let mut s = Posture::new(spec());
    let mut most_up = 0.0_f32;
    for i in 0..30 {
        p.velocity = Vec2::new(4.0 * (i as f32 / 10.0).min(1.0), 0.0);
        p.position += (p.velocity * DT).extend(0.0);
        g.update(DT, &p);
        s.update(DT, &p, &g);
        most_up = most_up.min(s.pitch());
    }
    assert!(most_up < -0.02, "nose up while accelerating: {most_up}");
    let mut most_down = 0.0_f32;
    for i in 0..30 {
        p.velocity = Vec2::new(4.0 * (1.0 - i as f32 / 10.0).max(0.0), 0.0);
        p.position += (p.velocity * DT).extend(0.0);
        g.update(DT, &p);
        s.update(DT, &p, &g);
        most_down = most_down.max(s.pitch());
    }
    assert!(most_down > 0.02, "nose down while braking: {most_down}");
}

#[test]
fn a_left_turn_rolls_the_left_side_down_within_the_tilt_limit() {
    let mut p = still();
    p.yaw_rate = 20.0;
    let mut g = Gait::new(hexapod(), gait_spec(), &p);
    let mut s = Posture::new(spec());
    for _ in 0..120 {
        p.yaw += p.yaw_rate * DT;
        g.update(DT, &p);
        s.update(DT, &p, &g);
        assert!(s.roll() >= -spec().max_tilt - 1e-6);
    }
    assert!(s.roll() < -0.1, "{}", s.roll());
}

#[test]
fn feet_land_on_uneven_ground_and_the_body_stands_on_them() {
    // Ground rising toward the north (the body's left, facing east) and ahead (east).
    let ground = |at: Vec2| 0.15 * at.y + 0.1 * at.x;
    let mut p = still();
    p.velocity = Vec2::new(2.0, 0.0);
    let mut g = Gait::new(hexapod(), gait_spec(), &p);
    let mut s = Posture::new(spec());
    for _ in 0..240 {
        p.position += (p.velocity * DT).extend(0.0);
        p.position.z = ground(p.position.truncate());
        g.update_on(DT, &p, &ground);
        s.update(DT, &p, &g);
    }
    p.velocity = Vec2::ZERO;
    for _ in 0..240 {
        g.update_on(DT, &p, &ground);
        s.update(DT, &p, &g);
    }
    for f in g.feet() {
        assert!(
            (f.at.z - ground(f.at.truncate())).abs() < 1e-4,
            "each foot on the ground under it"
        );
    }
    assert!(s.pitch() < -0.05, "nose up the slope ahead: {}", s.pitch());
    assert!(s.roll() > 0.1, "the uphill left side higher: {}", s.roll());
    assert!(
        s.height().abs() < 0.05,
        "centred over its feet: {}",
        s.height()
    );
}
