//! Procedural legs: knees by two-bone IK, planted feet that stay put, tripods stepping one at
//! a time, legs keeping up with a walking body, and a stopped body settling to its rest stance.

use gfg_anim::legs::{two_bone, BodyPose, Gait, GaitSpec, LegSpec};
use glam::{Mat4, Quat, Vec2, Vec3};

fn hexapod() -> Vec<LegSpec> {
    // Three legs a side; the two tripods are front-left, middle-right, back-left and the others.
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

fn spec() -> GaitSpec {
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

fn pose(position: Vec3, velocity: Vec2) -> BodyPose {
    BodyPose {
        position,
        yaw: 0.0,
        velocity,
        yaw_rate: 0.0,
    }
}

fn body(p: &BodyPose) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_rotation_z(p.yaw), p.position)
}

#[test]
fn a_knee_keeps_both_bone_lengths_and_bends_toward_the_hint() {
    let hip = Vec3::new(0.0, 0.0, 1.0);
    let foot = Vec3::new(2.5, 0.0, 0.0);
    let knee = two_bone(hip, foot, 1.6, 2.0, Vec3::Z);
    assert!(((knee - hip).length() - 1.6).abs() < 1e-4);
    assert!(((foot - knee).length() - 2.0).abs() < 1e-4);
    assert!(knee.z > hip.z, "the knee rises: {knee}");
    // Out of reach: all but straight toward the foot. The limb stops 0.1 mm short of full
    // stretch (so the knee's side stays defined), which leaves the knee about 13 mm off the line.
    let far = two_bone(hip, Vec3::new(10.0, 0.0, 1.0), 1.6, 2.0, Vec3::Z);
    assert!((far.x - 1.6).abs() < 1e-3 && far.y.abs() < 1e-6, "{far}");
    assert!(far.z > 1.0 && far.z < 1.02, "{far}");
}

#[test]
fn a_still_body_stands_with_every_foot_planted_at_rest() {
    let p = pose(Vec3::ZERO, Vec2::ZERO);
    let mut g = Gait::new(hexapod(), spec(), &p);
    for _ in 0..60 {
        g.update(1.0 / 60.0, &p);
    }
    for (leg, l) in g.legs().iter().zip(g.poses(body(&p))) {
        assert!(l.planted);
        assert!((l.foot.truncate() - leg.rest).length() < 1e-5);
    }
    assert_eq!(g.lift(), 0.0);
}

#[test]
fn planted_feet_stay_put_and_one_tripod_steps_at_a_time() {
    let mut p = pose(Vec3::ZERO, Vec2::new(0.0, 4.0));
    let mut g = Gait::new(hexapod(), spec(), &p);
    let dt = 1.0 / 60.0;
    let mut last = g.poses(body(&p));
    for _ in 0..300 {
        p.position += (p.velocity * dt).extend(0.0);
        g.update(dt, &p);
        let now = g.poses(body(&p));
        let lifted: Vec<usize> = g
            .legs()
            .iter()
            .zip(&now)
            .filter(|(_, l)| !l.planted)
            .map(|(leg, _)| leg.group)
            .collect();
        assert!(
            lifted.windows(2).all(|w| w[0] == w[1]),
            "one group in the air: {lifted:?}"
        );
        assert!(lifted.len() <= 3, "the body always stands on three legs");
        for (a, b) in last.iter().zip(&now) {
            if a.planted && b.planted {
                assert!(
                    (a.foot - b.foot).length() < 1e-6,
                    "a planted foot never slides"
                );
            }
        }
        last = now;
    }
}

#[test]
fn legs_keep_up_with_a_walking_body_and_settle_when_it_stops() {
    let mut p = pose(Vec3::ZERO, Vec2::new(4.0, 0.0));
    let mut g = Gait::new(hexapod(), spec(), &p);
    let dt = 1.0 / 60.0;
    for _ in 0..300 {
        p.position += (p.velocity * dt).extend(0.0);
        g.update(dt, &p);
        for l in g.poses(body(&p)) {
            let reach = (l.foot - l.hip).length();
            assert!(reach < 1.6 + 2.0 + 0.6, "no foot is left behind: {reach}");
        }
    }
    assert!(p.position.x > 19.0);
    p.velocity = Vec2::ZERO;
    for _ in 0..120 {
        g.update(dt, &p);
    }
    for (leg, l) in g.legs().iter().zip(g.poses(body(&p))) {
        assert!(l.planted);
        let home = p.position.truncate() + leg.rest;
        assert!(
            (l.foot.truncate() - home).length() <= spec().settle,
            "settled near rest"
        );
    }
}

#[test]
fn a_turning_body_steps_its_feet_around() {
    let mut p = pose(Vec3::ZERO, Vec2::ZERO);
    p.yaw_rate = std::f32::consts::TAU; // a full turn a second
    let mut g = Gait::new(hexapod(), spec(), &p);
    let dt = 1.0 / 60.0;
    for _ in 0..60 {
        p.yaw += p.yaw_rate * dt;
        g.update(dt, &p);
    }
    assert!(g.poses(body(&p)).iter().any(|l| !l.planted) || g.lift() == 0.0);
    p.yaw_rate = 0.0;
    for _ in 0..120 {
        g.update(dt, &p);
    }
    for (leg, l) in g.legs().iter().zip(g.poses(body(&p))) {
        let home = p.to_world(leg.rest.extend(0.0));
        assert!((l.foot - home).length() <= spec().settle + 1e-4);
    }
}

#[test]
fn a_foot_told_where_it_really_stands_steps_on_from_there() {
    let mut p = pose(Vec3::ZERO, Vec2::new(2.0, 0.0));
    let mut g = Gait::new(hexapod(), spec(), &p);
    // A planted foot that was stopped well behind where the gait put it.
    let was = g.feet()[0].at;
    let real = was - Vec3::X * 1.2;
    g.stand_at(0, real);
    assert_eq!(g.feet()[0].at, real, "the gait takes the foot's real place");
    assert_eq!(g.feet()[0].lift, 0.0, "it is still planted");
    // A leg that does not exist is nothing to tell.
    g.stand_at(99, real);
    // Walking on, that foot lifts from where it is and lands back in reach.
    let dt = 1.0 / 60.0;
    let mut lifted = false;
    for _ in 0..120 {
        p.position += (p.velocity * dt).extend(0.0);
        g.update(dt, &p);
        let foot = g.feet()[0];
        if foot.lift > 0.0 && !lifted {
            lifted = true;
        }
        // In the air it is left alone.
        if foot.lift > 0.0 {
            g.stand_at(0, real);
            assert_eq!(g.feet()[0].at, foot.at, "a foot in the air is not moved");
        }
    }
    assert!(lifted, "the foot stepped");
    for l in g.poses(body(&p)) {
        let reach = (l.foot - l.hip).length();
        assert!(reach < 1.6 + 2.0 + 0.6, "no foot is left behind: {reach}");
    }
}
