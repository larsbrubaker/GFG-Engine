//! gfg-scene without a GPU: the follow camera keeps north up, leans ahead, eases, and widens on
//! a narrow screen; the shapes are closed, sized as they say and face outward, the hexagonal
//! prism's corners where they belong; every corner's outline normal is shared at its position
//! and outside every face there, so a hull does not tear; the style defaults to lit, and an
//! instance to outlined; sRGB turns to linear.

use gfg_scene::{srgb, Cel, FollowCamera, FollowSpec, Instance, Outline, Shape, Style};
use glam::{Mat4, Vec2, Vec3, Vec4};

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

/// Where each shape says it reaches.
fn bounds(shape: Shape) -> (Vec3, Vec3) {
    let half = Vec3::splat(0.5);
    match shape {
        Shape::Box | Shape::Cylinder | Shape::Sphere => (-half, half),
        Shape::Dome => (Vec3::new(-0.5, -0.5, 0.0), half),
        // Flat faces toward ±x, √3/4 out; corners toward ±y, 0.5 out.
        Shape::HexPrism => {
            let x = 3f32.sqrt() / 4.0;
            (Vec3::new(-x, -0.5, -0.5), Vec3::new(x, 0.5, 0.5))
        }
    }
}

#[test]
fn every_shape_is_listed_once_at_its_index() {
    assert_eq!(Shape::ALL.len(), 5);
    for (i, shape) in Shape::ALL.into_iter().enumerate() {
        assert_eq!(shape.index(), i, "{shape:?}");
    }
}

#[test]
fn the_hex_prism_has_its_corners_at_thirty_ninety_and_one_fifty_degrees() {
    let m = Shape::HexPrism.mesh();
    let mut corners: Vec<i64> = Vec::new();
    for p in &m.positions {
        let r = Vec2::new(p[0], p[1]).length();
        if r < 1e-6 {
            continue;
        }
        assert!(
            (r - 0.5).abs() < 1e-5,
            "every rim point is a corner at radius 0.5"
        );
        let degrees = (p[1].atan2(p[0]).to_degrees().round() as i64).rem_euclid(360);
        if !corners.contains(&degrees) {
            corners.push(degrees);
        }
    }
    corners.sort_unstable();
    // ±30°, ±90° and ±150°, counted 0 to 360.
    assert_eq!(corners, [30, 90, 150, 210, 270, 330]);
    // Flat-shaded: each side's normals point at its face's middle, one of them along +x.
    let mut sides: Vec<i64> = m
        .normals
        .iter()
        .filter(|n| n[2].abs() < 1e-6)
        .map(|n| (n[1].atan2(n[0]).to_degrees().round() as i64).rem_euclid(360))
        .collect();
    sides.sort_unstable();
    sides.dedup();
    assert_eq!(sides, [0, 60, 120, 180, 240, 300]);
    for (p, n) in m.positions.iter().zip(&m.normals) {
        let (p, n) = (Vec3::from(*p), Vec3::from(*n));
        if n.z.abs() < 1e-6 {
            assert!(
                (p.dot(n) - 3f32.sqrt() / 4.0).abs() < 1e-5,
                "a side vertex lies on its face's plane: {p} {n}"
            );
        }
    }
}

#[test]
fn the_sphere_is_round_and_smooth() {
    let m = Shape::Sphere.mesh();
    for (p, n) in m.positions.iter().zip(&m.normals) {
        let (p, n) = (Vec3::from(*p), Vec3::from(*n));
        assert!((p.length() - 0.5).abs() < 1e-5, "{p} is on the sphere");
        assert!(
            (n - p * 2.0).length() < 1e-5,
            "{n} points straight out from {p}"
        );
    }
}

#[test]
fn outline_normals_are_shared_at_each_corner_and_outside_every_face_there() {
    for shape in Shape::ALL {
        let m = shape.mesh();
        let outline = m.outline_normals();
        assert_eq!(outline.len(), m.positions.len());
        for (i, (p, o)) in m.positions.iter().zip(&outline).enumerate() {
            let o = Vec3::from(*o);
            assert!((o.length() - 1.0).abs() < 1e-5, "{shape:?}: unit length");
            for (j, q) in m.positions.iter().enumerate() {
                if (Vec3::from(*p) - Vec3::from(*q)).length() > 1e-6 {
                    continue;
                }
                assert!(
                    (o - Vec3::from(outline[j])).length() < 1e-5,
                    "{shape:?}: vertices {i} and {j} share a position but not a direction"
                );
                assert!(
                    o.dot(Vec3::from(m.normals[j])) > 0.1,
                    "{shape:?}: the push at {p:?} goes inside a face"
                );
            }
        }
    }
    // A box corner pushes along its diagonal.
    let cube = Shape::Box.mesh();
    for (p, o) in cube.positions.iter().zip(cube.outline_normals()) {
        let diagonal = (Vec3::from(*p) * 2.0).normalize();
        assert!((Vec3::from(o) - diagonal).length() < 1e-5);
    }
}

#[test]
fn the_style_is_lit_until_cel_is_chosen_and_instances_take_outlines() {
    assert_eq!(Style::default(), Style::Lit);
    assert_eq!(Style::Lit.outline(), None);
    assert_eq!(gfg_scene::SceneRenderer::new().style(), Style::Lit);
    let cel = Cel::default();
    assert!(cel.bands >= 2 && cel.softness > 0.0 && cel.softness < 0.5);
    assert_eq!(Style::cel(), Style::Cel(cel));
    assert_eq!(Style::cel().outline(), Some(Outline::default()));
    let no_line = Style::Cel(Cel {
        outline: Outline {
            width: 0.0,
            ..Outline::default()
        },
        ..cel
    });
    assert_eq!(no_line.outline(), None, "a zero width draws no outline");
    let mut renderer = gfg_scene::SceneRenderer::new();
    renderer.set_style(Style::cel());
    assert_eq!(renderer.style(), Style::cel());

    let ground = Instance::new(Shape::HexPrism, Mat4::IDENTITY, Vec3::ONE);
    assert!(ground.outline, "an instance is outlined by default");
    assert!(!ground.without_outline().outline);
    assert!(!ground.glowing(1.0).without_outline().outline);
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
        let (want_lo, want_hi) = bounds(shape);
        assert!(
            (lo - want_lo).abs().max_element() < 1e-5 && (hi - want_hi).abs().max_element() < 1e-5,
            "{shape:?} spans {lo} to {hi}"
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
