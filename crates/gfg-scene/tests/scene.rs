//! gfg-scene without a GPU: the follow camera keeps north up, leans ahead, eases, and widens on
//! a narrow screen; the shapes are closed, unit-sized and face outward; sRGB turns to linear.

use gfg_scene::{srgb, FollowCamera, FollowSpec, Shape};
use glam::{Vec2, Vec3, Vec4};

fn spec() -> FollowSpec {
    FollowSpec {
        pitch_degrees: 60.0,
        distance: 22.0,
        fov_degrees: 40.0,
        look_ahead: 0.6,
        lift: 2.0,
        smoothing: 6.0,
        min_half_width: 9.0,
    }
}

fn on_screen(view_proj: glam::Mat4, p: Vec3) -> Vec2 {
    let c = view_proj * Vec4::new(p.x, p.y, p.z, 1.0);
    Vec2::new(c.x / c.w, c.y / c.w)
}

#[test]
fn north_is_up_the_screen_and_the_subject_sits_below_centre() {
    let cam = FollowCamera::new(spec(), Vec3::ZERO).camera(0.5);
    let vp = cam.view_proj(0.5);
    let subject = on_screen(vp, Vec3::ZERO);
    let north = on_screen(vp, Vec3::new(0.0, 5.0, 0.0));
    let east = on_screen(vp, Vec3::new(5.0, 0.0, 0.0));
    assert!(
        north.y > subject.y && (north.x - subject.x).abs() < 1e-4,
        "north is up"
    );
    assert!(east.x > subject.x, "east is right");
    assert!(
        subject.y < 0.0,
        "the subject sits below the centre: {subject}"
    );
    assert!(
        cam.eye.y < 0.0 && cam.eye.z > 0.0,
        "it looks from the south, above"
    );
}

#[test]
fn a_narrow_screen_still_shows_the_least_width_of_ground() {
    let follow = FollowCamera::new(spec(), Vec3::ZERO);
    for aspect in [0.45_f32, 1.0, 1.8] {
        let cam = follow.camera(aspect);
        let vp = cam.view_proj(aspect);
        let edge = on_screen(
            vp,
            follow.focus() + Vec3::new(spec().min_half_width, 0.0, 0.0),
        );
        assert!(
            edge.x <= 1.0 + 1e-3,
            "at aspect {aspect} the edge is at {}",
            edge.x
        );
    }
    let wide = follow.camera(1.8);
    let narrow = follow.camera(0.45);
    assert!((narrow.eye - narrow.target).length() > (wide.eye - wide.target).length());
}

#[test]
fn it_leans_ahead_and_eases_rather_than_snaps() {
    let mut follow = FollowCamera::new(spec(), Vec3::ZERO);
    let start = follow.focus();
    follow.update(1.0 / 60.0, Vec3::ZERO, Vec2::new(4.0, 0.0));
    let one = follow.focus();
    assert!(
        one.x > start.x && one.x < 4.0 * 0.6,
        "it moves toward the lead, not onto it"
    );
    for _ in 0..600 {
        follow.update(1.0 / 60.0, Vec3::ZERO, Vec2::new(4.0, 0.0));
    }
    assert!(
        (follow.focus().x - 2.4).abs() < 1e-3,
        "it settles 0.6 s ahead"
    );
    assert!((follow.focus().y - 2.0).abs() < 1e-3, "and its lift north");
}

#[test]
fn settings_that_cannot_work_are_refused() {
    assert!(spec().check().is_ok());
    assert!(FollowSpec {
        pitch_degrees: 0.0,
        ..spec()
    }
    .check()
    .is_err());
    assert!(FollowSpec {
        distance: -1.0,
        ..spec()
    }
    .check()
    .is_err());
    let read: FollowSpec = serde_json::from_str(
        r#"{"pitch_degrees":60,"distance":22,"fov_degrees":40,"look_ahead":0.6,"lift":2,"smoothing":6,"min_half_width":9}"#,
    )
    .expect("reads");
    assert_eq!(read, spec());
}

#[test]
fn every_shape_is_closed_unit_sized_and_faces_out() {
    for shape in Shape::ALL {
        let m = shape.mesh();
        assert_eq!(m.positions.len(), m.normals.len());
        assert_eq!(m.indices.len() % 3, 0);
        assert!(m.positions.len() < u16::MAX as usize);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &m.positions {
            let p = Vec3::from(*p);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        assert!(
            (hi.x - lo.x - 1.0).abs() < 1e-5 && (hi.y - lo.y - 1.0).abs() < 1e-5,
            "{shape:?}"
        );
        // Every triangle winds counter-clockwise seen from outside: its face normal agrees with
        // its vertices' normals.
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.positions[i as usize]));
            let face = (b - a).cross(c - a);
            if face.length() < 1e-9 {
                continue;
            }
            let n = Vec3::from(m.normals[t[0] as usize]);
            assert!(
                face.dot(n) > 0.0,
                "{shape:?} has a triangle facing in: {a} {b} {c}"
            );
        }
        // Closed: every edge is shared by exactly two triangles once positions are welded.
        let key = |i: u16| {
            let p = m.positions[i as usize];
            [p[0], p[1], p[2]].map(|v| (v * 1e4).round() as i64)
        };
        let mut edges = std::collections::BTreeMap::new();
        for t in m.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (ka, kb) = (key(a), key(b));
                if ka == kb {
                    continue;
                }
                let e = if ka < kb { (ka, kb) } else { (kb, ka) };
                *edges.entry(e).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&n| n == 2), "{shape:?} is not closed");
    }
}

#[test]
fn srgb_turns_to_linear() {
    assert_eq!(srgb(0x000000), Vec3::ZERO);
    assert!((srgb(0xffffff) - Vec3::ONE).length() < 1e-6);
    assert!((srgb(0x808080).x - 0.2158).abs() < 1e-3);
}
