use brep_core::{
    Model, analytic,
    direct_edit::{CarrierChange::*, edit_carrier, move_support},
    transform,
};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;
fn move_axes(m: &Model) -> Model {
    transform::affine(
        m,
        [
            [0., -1., 0., 17.],
            [0.8, 0., 0.6, -12.],
            [-0.6, 0., 0.8, 51.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-7 * b.abs().max(1.), "{a} vs {b}")
}
fn run(m: &Model, f: usize, a: brep_core::direct_edit::CarrierChange, v: f64) -> Model {
    let old = m.clone();
    let r = edit_carrier(m, f, a, 1_000_000).unwrap_or_else(|e| panic!("face {f} {a:?} {e:?}"));
    eprintln!(
        "{} {a:?} volume {} deviation {}",
        r.carrier, r.volume_after_mm3, r.support_error_mm
    );
    close(r.volume_after_mm3, v);
    assert_eq!(m, &old);
    assert!(r.support_error_mm <= m.tolerance_mm);
    assert!(r.driven_faces.contains(&f));
    assert_eq!(r.model.1.faces, m.1.faces);
    assert_eq!(r.model.1.edges, m.1.edges);
    assert_eq!(r.model.1.vertices, m.1.vertices);
    assert_eq!(r.model.loops, m.loops);
    assert!(r.model.persistent_naming_complete());
    r.model
}
fn side(m: &Model) -> usize {
    m.faces
        .iter()
        .position(|f| f.surface.degree_u == 2 && f.surface.degree_v == 1)
        .unwrap()
}
fn top(m: &Model, h: f64) -> usize {
    m.faces
        .iter()
        .position(|f| {
            f.surface.degree_u == 1
                && f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| (p[2] - h).abs() < 1e-9)
        })
        .unwrap()
}
fn vol(a: f64, b: f64, h: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.
}
#[test]
fn offsets_are_normal_distances_and_an_apex_is_never_truncated() {
    let offset = Offset { distance_mm: 0.8 };
    let k = 0.8 * 1.25;
    for [a, b] in [[6., 3.], [3., 6.], [3., 0.], [0., 3.]] {
        let m = move_axes(&analytic::frustum(a, b, 4.).unwrap());
        let f = side(&m);
        let expected = if a == 0. || b == 0. {
            vol(3. + k, 0., 4. * (3. + k) / 3.)
        } else {
            vol(a + k, b + k, 4.)
        };
        let out = run(&m, f, offset, expected);
        run(&out, f, Offset { distance_mm: -0.8 }, vol(a, b, 4.));
    }
}
#[test]
fn parallel_cap_translations_project_off_normal_and_extend_both_rims_of_a_tube() {
    let a = analytic::frustum(6., 3., 4.).unwrap();
    let i = top(&a, 4.);
    let b = run(
        &a,
        i,
        Translate {
            vector_mm: [2., 4., 2.],
        },
        vol(6., 1.5, 6.),
    );
    run(
        &b,
        i,
        Cap {
            point_mm: [4., 3., 4.],
        },
        vol(6., 3., 4.),
    );
    let c = analytic::cylinder(6., 4.).unwrap();
    run(
        &c,
        top(&c, 4.),
        Offset { distance_mm: -1. },
        vol(6., 6., 3.),
    );
    let tube = analytic::tube(6., 5., 4.).unwrap();
    run(
        &move_axes(&tube),
        top(&tube, 4.),
        Translate {
            vector_mm: [20., 0.6, 0.8],
        },
        55. * PI,
    );
    let box3 = brep_core::cuboid([0.; 3], [3., 5., 7.]).unwrap();
    let q = move_support(
        &box3,
        top(&box3, 7.),
        [5., -4., 1.],
        &Budget::new(10_000_000, 8, 60000).unwrap(),
    )
    .unwrap();
    close(q.volume_after_mm3, 120.);
}
#[test]
fn coaxial_replacement_and_cone_translation_preserve_all_loops() {
    let s = analytic::cylinder(5., 4.).unwrap();
    let f = side(&s);
    let cone = run(&s, f, Frustum { radii_mm: [6., 3.] }, vol(6., 3., 4.));
    let shifted = run(
        &move_axes(&cone),
        f,
        Translate {
            vector_mm: [0., 0.6, 0.8],
        },
        vol(6.75, 3.75, 4.),
    );
    run(&shifted, f, Frustum { radii_mm: [5., 5.] }, vol(5., 5., 4.));
}
#[test]
fn both_sphere_parameterizations_and_torus_are_rebuilt_with_their_original_seams() {
    for s in [
        analytic::sphere(3.).unwrap(),
        analytic::sphere_exact(3.).unwrap(),
    ] {
        let next = run(&move_axes(&s), 1, Sphere { radius_mm: 4. }, 256. * PI / 3.);
        run(
            &next,
            1,
            Translate {
                vector_mm: [2., 0., -1.],
            },
            256. * PI / 3.,
        );
    }
    let t = move_axes(&analytic::torus(6., 1.).unwrap());
    let out = run(&t, 7, Offset { distance_mm: 1. }, 2. * PI * PI * 6. * 4.);
    let out = run(
        &out,
        4,
        Torus {
            major_mm: 5.,
            minor_mm: 1.5,
        },
        2. * PI * PI * 5. * 2.25,
    );
    run(
        &out,
        1,
        Translate {
            vector_mm: [-3., 2., 5.],
        },
        2. * PI * PI * 5. * 2.25,
    );
}
#[test]
fn rejects_missed_axis_collapse_unknown_faces_tangent_shifts_and_wrong_replacements() {
    let m = analytic::frustum(6., 3., 4.).unwrap();
    let old = m.clone();
    for (f, a) in [
        (
            side(&m),
            Translate {
                vector_mm: [1., 0., 0.],
            },
        ),
        (side(&m), Offset { distance_mm: -3. }),
        (side(&m), Frustum { radii_mm: [0., 3.] }),
        (side(&m), Sphere { radius_mm: 5. }),
        (top(&m, 4.), Offset { distance_mm: 5. }),
        (
            top(&m, 4.),
            Translate {
                vector_mm: [3., 1., 0.],
            },
        ),
        (
            usize::MAX,
            Translate {
                vector_mm: [0., 0., 1.],
            },
        ),
        (
            0,
            Offset {
                distance_mm: f64::NAN,
            },
        ),
    ] {
        assert!(edit_carrier(&m, f, a, 1_000_000).is_err());
        assert_eq!(m, old);
    }
    assert!(edit_carrier(&m, 0, Offset { distance_mm: 1. }, 0).is_err());
    let torus = analytic::torus(6., 3.).unwrap();
    assert!(edit_carrier(&torus, 1, Offset { distance_mm: 3. }, 1_000_000).is_err());
}
#[test]
fn malformed_wire_cannot_reach_plane_or_support_evaluation() {
    let mut m = analytic::cylinder(6., 4.).unwrap();
    m.faces[0].outer = usize::MAX;
    assert!(edit_carrier(&m, 0, Offset { distance_mm: 1. }, 1_000_000).is_err());
    assert!(move_support(&m, 0, [1., 1., 1.], &Budget::default()).is_err());
}

#[test]
fn wall_offsets_follow_the_solid_normal_and_retrim_both_caps() {
    let m = move_axes(&analytic::tube(6., 5., 4.).unwrap());
    let mut prev = m.clone();
    for (f, a, ro, ri, driven) in [
        (1, Offset { distance_mm: 0.5 }, 6.5, 5., 4),
        (5, Offset { distance_mm: 0.25 }, 6.5, 4.75, 4),
        (
            7,
            Tube {
                outer_mm: 8.,
                inner_mm: 7.5,
            },
            8.,
            7.5,
            8,
        ),
        (
            2,
            Tube {
                outer_mm: 6.,
                inner_mm: 5.,
            },
            6.,
            5.,
            8,
        ),
    ] {
        let r = edit_carrier(&prev, f, a, 1_000_000).unwrap();
        assert_eq!(r.carrier, "tube");
        assert!(r.driven_faces.contains(&f));
        assert_eq!(r.driven_faces.len(), driven);
        assert_eq!(r.adjacent_faces, vec![8, 9]);
        close(r.volume_after_mm3, 4. * PI * (ro * ro - ri * ri));
        assert_eq!(r.model.1.faces, m.1.faces);
        assert_eq!(r.model.1.edges, m.1.edges);
        assert_eq!(r.model.1.vertices, m.1.vertices);
        for k in 0..8 {
            let face = &m.faces[k];
            assert_eq!(m.loops[face.outer], r.model.loops[face.outer]);
        }
        assert!(r.model.persistent_naming_complete());
        prev = r.model;
    }
    for (a, b) in m.vertices.iter().zip(&prev.vertices) {
        for k in 0..3 {
            close(a.point[k], b.point[k]);
        }
    }
    for (f, a) in [
        (0, Offset { distance_mm: -1. }),
        (5, Offset { distance_mm: -1. }),
        (
            3,
            Tube {
                outer_mm: 4.,
                inner_mm: 5.,
            },
        ),
        (6, Offset { distance_mm: 5. }),
    ] {
        assert!(edit_carrier(&m, f, a, 1_000_000).is_err());
    }
}
