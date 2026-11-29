use super::*;

#[test]
fn off_axis_sphere_torus_booleans_close_and_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        brep_core::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let torus = brep_core::analytic::torus(3., 1.).unwrap();
    let vt = 2. * PI * PI * 3. * 1.;
    for (radius, at) in [(1., [3.5, 0.4, 0.3]), (1., [4.5, 0., 0.])] {
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let vs = 4. / 3. * PI * radius * radius * radius;
        let mut v = std::collections::BTreeMap::new();
        for op in ["union", "intersection", "difference"] {
            let result = sphere_torus_boolean(&sphere, &torus, op)
                .unwrap_or_else(|e| panic!("{op} {radius} at {at:?}: {e:?}"));
            result.validate().unwrap();
            assert!(result.tolerance_mm <= 1e-5, "{op}: {}", result.tolerance_mm);
            v.insert(op, volume(&result));
        }
        let (u, i, d) = (v["union"], v["intersection"], v["difference"]);
        let tol = 1e-3 * (vs + vt);
        assert!(i > 0. && i < vs.min(vt), "{i}");
        assert!((u + i - vs - vt).abs() <= tol, "union {u} + inter {i} vs {}", vs + vt);
        assert!((d - (vs - i)).abs() <= tol, "difference {d} vs {}", vs - i);
        // The other operand order mirrors the difference.
        let torus_minus = sphere_torus_boolean(&torus, &sphere, "difference").unwrap();
        assert!((volume(&torus_minus) - (vt - i)).abs() <= tol);
    }
}

#[test]
fn off_axis_sphere_cylinder_and_cone_booleans_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        brep_core::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    // A sphere through the cylinder's rim/seam vertex (2, 0, 8): the network
    // has a vertex at an original vertex.
    let through_vertex = {
        let dir = [-0.6, 0.3, -0.742_f64];
        let n = dir.iter().map(|x| x * x).sum::<f64>().sqrt();
        [2. + 1.5 * dir[0] / n, 1.5 * dir[1] / n, 8. + 1.5 * dir[2] / n]
    };
    let cases: [(Model, f64, f64, [f64; 3], bool); 5] = [
        (brep_core::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 1.5, through_vertex, true),
        // Reaching the top cap of a frustum across its rim.
        (
            brep_core::analytic::frustum(2., 4., 6.).unwrap(),
            PI * 6. * (4. + 8. + 16.) / 3.,
            2.5,
            [1., 0.5, 5.5],
            false,
        ),
        (brep_core::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 1., [2.3, 0.4, 3.], true),
        // Reaching the top cap across the rim.
        (brep_core::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 3., [0.5, 0., 6.], true),
        (
            brep_core::analytic::frustum(2., 4., 6.).unwrap(),
            PI * 6. * (4. + 8. + 16.) / 3.,
            1.,
            [3., 0., 3.],
            false,
        ),
    ];
    for (other, vo, radius, at, cylinder) in cases {
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let vs = 4. / 3. * PI * radius.powi(3);
        let run = |a: &Model, b: &Model, op: &str| {
            if cylinder {
                sphere_cylinder_boolean(a, b, op)
            } else {
                sphere_cone_boolean(a, b, op)
            }
            .unwrap_or_else(|e| panic!("{op} at {at:?}: {e:?}"))
        };
        let u = run(&sphere, &other, "union");
        let i = run(&sphere, &other, "intersection");
        let d = run(&other, &sphere, "difference");
        for m in [&u, &i, &d] {
            m.validate().unwrap();
        }
        let (u, i, d) = (volume(&u), volume(&i), volume(&d));
        let tol = 1e-3 * (vs + vo);
        assert!(i > 0. && i < vs.min(vo), "{i}");
        assert!((u + i - vs - vo).abs() <= tol, "union {u} + {i} vs {}", vs + vo);
        assert!((d - (vo - i)).abs() <= tol, "difference {d} vs {}", vo - i);
    }
}

#[test]
fn off_axis_torus_cylinder_and_cone_booleans_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        brep_core::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let small = brep_core::analytic::torus(2., 0.5).unwrap();
    let big = brep_core::analytic::torus(3., 1.).unwrap();
    let short_frustum = |at: [f64; 3]| {
        (
            translated(&brep_core::analytic::frustum(2., 3., 1.5).unwrap(), at),
            PI * 1.5 * (4. + 6. + 9.) / 3.,
            brep_core::analytic::torus(3., 1.).unwrap(),
            2. * PI * PI * 3.,
            false,
        )
    };
    let cases: [(Model, f64, Model, f64, bool); 6] = [
        // A short frustum whose bottom cap the torus crosses.
        short_frustum([0.6, 0.25, -0.9]),
        // Both caps crossed; the loop grazes the bottom rim, and a run
        // between two cuts spans several traced pieces.
        short_frustum([0.5, 0.21, -0.75]),
        short_frustum([0.37, 0.13, -0.75]),
        // A short cylinder whose caps the torus crosses.
        (
            translated(&brep_core::analytic::cylinder(2.2, 1.5).unwrap(), [0.5, 0., -0.75]),
            PI * 2.2 * 2.2 * 1.5,
            brep_core::analytic::torus(3., 1.).unwrap(),
            2. * PI * PI * 3.,
            true,
        ),
        (
            brep_core::analytic::cylinder(2., 12.).unwrap(),
            PI * 4. * 12.,
            translated(&small, [1.5, 0.3, 6.]),
            2. * PI * PI * 2. * 0.25,
            true,
        ),
        (
            translated(&brep_core::analytic::frustum(1., 3., 6.).unwrap(), [0.5, 0., -3.]),
            PI * 6. * (1. + 3. + 9.) / 3.,
            big,
            2. * PI * PI * 3.,
            false,
        ),
    ];
    for (other, vo, torus, vt, cylinder) in cases {
        let run = |op: &str| {
            if cylinder {
                cylinder_torus_boolean(&other, &torus, op)
            } else {
                cone_torus_boolean(&other, &torus, op)
            }
            .unwrap_or_else(|e| panic!("{op} cylinder={cylinder}: {e:?}"))
        };
        let (u, i, d) = (run("union"), run("intersection"), run("difference"));
        for m in [&u, &i, &d] {
            m.validate().unwrap();
        }
        let (u, i, d) = (volume(&u), volume(&i), volume(&d));
        let tol = 1e-3 * (vo + vt);
        assert!(i > 0. && i < vo.min(vt), "{i}");
        assert!((u + i - vo - vt).abs() <= tol, "union {u} + {i} vs {}", vo + vt);
        assert!((d - (vo - i)).abs() <= tol, "difference {d} vs {}", vo - i);
    }
}

#[test]
fn torus_tangent_to_its_own_seam_at_a_vertex_is_refused() {
    // The mirror plane y = 0 makes the contact curve touch the torus's inner
    // equator seam at its vertex (-2, 0, 0): the chart cannot order the two
    // tangent edges, so the Boolean refuses instead of guessing.
    let frustum = translated(&brep_core::analytic::frustum(2., 3., 1.5).unwrap(), [0.5, 0., -0.75]);
    let torus = brep_core::analytic::torus(3., 1.).unwrap();
    let error = cone_torus_boolean(&frustum, &torus, "union").unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
}

#[test]
fn cylinder_drilled_through_gear_caps_balances_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        brep_core::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let spur = brep_core::gear(&brep_core::GearSpec {
        module: 2.,
        teeth: 20,
        height: 6.,
        ..brep_core::GearSpec::default()
    })
    .unwrap();
    // Off the gear axis, through both caps, clear of every tooth.
    let drill = translated(&brep_core::analytic::cylinder(4., 10.).unwrap(), [0.3, -0.2, -2.]);
    let (vg, vc) = (volume(&spur), PI * 16. * 10.);
    let hole = PI * 16. * 6.;
    let tol = 1e-3 * vg;
    let d = cylinder_drill_boolean(&spur, &drill, "difference").unwrap();
    let i = cylinder_drill_boolean(&drill, &spur, "intersection").unwrap();
    let u = cylinder_drill_boolean(&spur, &drill, "union").unwrap();
    let c = cylinder_drill_boolean(&drill, &spur, "difference").unwrap();
    for m in [&d, &i, &u, &c] {
        m.validate().unwrap();
    }
    assert!((volume(&d) - (vg - hole)).abs() <= tol, "difference {}", volume(&d));
    assert!((volume(&i) - hole).abs() <= tol, "intersection {}", volume(&i));
    assert!((volume(&u) - (vg + vc - hole)).abs() <= tol, "union {}", volume(&u));
    assert!((volume(&c) - (vc - hole)).abs() <= tol, "cylinder minus gear {}", volume(&c));
}

#[test]
fn drill_refuses_a_cylinder_that_grazes_the_teeth() {
    let spur = brep_core::gear(&brep_core::GearSpec {
        module: 2.,
        teeth: 20,
        height: 6.,
        ..brep_core::GearSpec::default()
    })
    .unwrap();
    // Reaches the tooth flanks: outside what the drill family certifies.
    let drill = translated(&brep_core::analytic::cylinder(4., 10.).unwrap(), [18., 0., -2.]);
    let error = cylinder_drill_boolean(&spur, &drill, "difference").unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
}

#[test]
fn tilted_and_off_axis_torus_pairs_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        brep_core::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let big = brep_core::analytic::torus(3., 1.).unwrap();
    let (sin, cos) = 1.0_f64.sin_cos();
    let cases: [(Model, f64); 3] = [
        // Parallel axes, shifted off the axis and along it: one loop.
        (
            translated(
                &brep_core::analytic::torus(3., 1.).unwrap(),
                [4.5, 0.4, 0.3],
            ),
            2. * PI * PI * 3.,
        ),
        // A smaller ring crossing the tube twice: three loops.
        (
            translated(
                &brep_core::analytic::torus(2., 0.5).unwrap(),
                [2.2, 0.4, 0.3],
            ),
            2. * PI * PI * 2. * 0.25,
        ),
        // A smaller ring tilted about x, biting into the tube.
        (
            brep_core::transform::affine(
                &brep_core::analytic::torus(2., 0.5).unwrap(),
                [
                    [1., 0., 0., 2.],
                    [0., cos, -sin, 0.2],
                    [0., sin, cos, 0.1],
                    [0., 0., 0., 1.],
                ],
            )
            .unwrap(),
            2. * PI * PI * 2. * 0.25,
        ),
    ];
    let va = 2. * PI * PI * 3.;
    for (index, (other, vb)) in cases.into_iter().enumerate() {
        let run = |a: &Model, b: &Model, op: &str| {
            torus_torus_boolean(a, b, op).unwrap_or_else(|e| panic!("case {index} {op}: {e:?}"))
        };
        let (u, i, d, r) = (
            run(&big, &other, "union"),
            run(&big, &other, "intersection"),
            run(&big, &other, "difference"),
            run(&other, &big, "difference"),
        );
        for m in [&u, &i, &d, &r] {
            m.validate().unwrap();
        }
        let (u, i, d, r) = (volume(&u), volume(&i), volume(&d), volume(&r));
        let tol = 1e-3 * (va + vb);
        assert!(i > 0. && i < va.min(vb), "case {index}: {i}");
        assert!(
            (u + i - va - vb).abs() <= tol,
            "case {index}: union {u} + {i} vs {}",
            va + vb
        );
        assert!(
            (d - (va - i)).abs() <= tol,
            "case {index}: difference {d} vs {}",
            va - i
        );
        assert!(
            (r - (vb - i)).abs() <= tol,
            "case {index}: reverse difference {r} vs {}",
            vb - i
        );
    }
}

#[test]
fn torus_loop_clipping_a_patch_corner_is_refused() {
    // The contact curve passes 0.008 from the patch vertex (0, -3, 1) of the
    // first torus and cuts the corner with a run too short for the lift
    // certificate, so the Boolean refuses instead of guessing.
    let first = brep_core::analytic::torus(3., 1.).unwrap();
    let second = translated(
        &brep_core::analytic::torus(3., 1.).unwrap(),
        [1.5, 0.4, 0.3],
    );
    let error = torus_torus_boolean(&first, &second, "union").unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
}
