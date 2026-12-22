use super::*;

#[test]
fn off_axis_sphere_torus_booleans_close_and_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        crate::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let vt = 2. * PI * PI * 3. * 1.;
    for (radius, at) in [(1., [3.5, 0.4, 0.3]), (1., [4.5, 0., 0.])] {
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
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
        crate::analysis::mass_properties(m, 1e-5, 2_000_000)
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
        (crate::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 1.5, through_vertex, true),
        // Reaching the top cap of a frustum across its rim.
        (
            crate::analytic::frustum(2., 4., 6.).unwrap(),
            PI * 6. * (4. + 8. + 16.) / 3.,
            2.5,
            [1., 0.5, 5.5],
            false,
        ),
        (crate::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 1., [2.3, 0.4, 3.], true),
        // Reaching the top cap across the rim.
        (crate::analytic::cylinder(2., 8.).unwrap(), PI * 4. * 8., 3., [0.5, 0., 6.], true),
        (
            crate::analytic::frustum(2., 4., 6.).unwrap(),
            PI * 6. * (4. + 8. + 16.) / 3.,
            1.,
            [3., 0., 3.],
            false,
        ),
    ];
    for (other, vo, radius, at, cylinder) in cases {
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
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
        crate::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let small = crate::analytic::torus(2., 0.5).unwrap();
    let big = crate::analytic::torus(3., 1.).unwrap();
    let short_frustum = |at: [f64; 3]| {
        (
            translated(&crate::analytic::frustum(2., 3., 1.5).unwrap(), at),
            PI * 1.5 * (4. + 6. + 9.) / 3.,
            crate::analytic::torus(3., 1.).unwrap(),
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
            translated(&crate::analytic::cylinder(2.2, 1.5).unwrap(), [0.5, 0., -0.75]),
            PI * 2.2 * 2.2 * 1.5,
            crate::analytic::torus(3., 1.).unwrap(),
            2. * PI * PI * 3.,
            true,
        ),
        (
            crate::analytic::cylinder(2., 12.).unwrap(),
            PI * 4. * 12.,
            translated(&small, [1.5, 0.3, 6.]),
            2. * PI * PI * 2. * 0.25,
            true,
        ),
        (
            translated(&crate::analytic::frustum(1., 3., 6.).unwrap(), [0.5, 0., -3.]),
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
    let frustum = translated(&crate::analytic::frustum(2., 3., 1.5).unwrap(), [0.5, 0., -0.75]);
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let error = cone_torus_boolean(&frustum, &torus, "union").unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
}

#[test]
fn cylinder_drilled_through_gear_caps_balances_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| {
        crate::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let spur = crate::gear(&crate::GearSpec {
        module: 2.,
        teeth: 20,
        height: 6.,
        ..crate::GearSpec::default()
    })
    .unwrap();
    // Off the gear axis, through both caps, clear of every tooth.
    let drill = translated(&crate::analytic::cylinder(4., 10.).unwrap(), [0.3, -0.2, -2.]);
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
    let spur = crate::gear(&crate::GearSpec {
        module: 2.,
        teeth: 20,
        height: 6.,
        ..crate::GearSpec::default()
    })
    .unwrap();
    // Reaches the tooth flanks: outside what the drill family certifies.
    let drill = translated(&crate::analytic::cylinder(4., 10.).unwrap(), [18., 0., -2.]);
    let error = cylinder_drill_boolean(&spur, &drill, "difference").unwrap_err();
    assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
}

/// All four Booleans of the torus (3, 1) with `other` of volume `vb`.
fn assert_torus_pair_balances(name: &str, other: &Model, vb: f64) {
    let volume = |m: &Model| {
        crate::analysis::mass_properties(m, 1e-5, 2_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let big = crate::analytic::torus(3., 1.).unwrap();
    let va = 2. * std::f64::consts::PI.powi(2) * 3.;
    let run = |a: &Model, b: &Model, op: &str| {
        torus_torus_boolean(a, b, op).unwrap_or_else(|e| panic!("{name} {op}: {e:?}"))
    };
    let (u, i, d, r) = (
        run(&big, other, "union"),
        run(&big, other, "intersection"),
        run(&big, other, "difference"),
        run(other, &big, "difference"),
    );
    for m in [&u, &i, &d, &r] {
        m.validate().unwrap();
    }
    let (u, i, d, r) = (volume(&u), volume(&i), volume(&d), volume(&r));
    let tol = 1e-3 * (va + vb);
    assert!(i > 0. && i < va.min(vb), "{name}: {i}");
    assert!(
        (u + i - va - vb).abs() <= tol,
        "{name}: union {u} + {i} vs {}",
        va + vb
    );
    assert!(
        (d - (va - i)).abs() <= tol,
        "{name}: difference {d} vs {}",
        va - i
    );
    assert!(
        (r - (vb - i)).abs() <= tol,
        "{name}: reverse difference {r} vs {}",
        vb - i
    );
}

#[test]
fn tilted_and_off_axis_torus_pairs_balance_volumes() {
    use std::f64::consts::PI;
    let (sin, cos) = 1.0_f64.sin_cos();
    let cases: [(Model, f64); 3] = [
        // Parallel axes, shifted off the axis and along it: one loop.
        (
            translated(
                &crate::analytic::torus(3., 1.).unwrap(),
                [4.5, 0.4, 0.3],
            ),
            2. * PI * PI * 3.,
        ),
        // A smaller ring crossing the tube twice: three loops.
        (
            translated(
                &crate::analytic::torus(2., 0.5).unwrap(),
                [2.2, 0.4, 0.3],
            ),
            2. * PI * PI * 2. * 0.25,
        ),
        // A smaller ring tilted about x, biting into the tube.
        (
            crate::transform::affine(
                &crate::analytic::torus(2., 0.5).unwrap(),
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
    for (index, (other, vb)) in cases.into_iter().enumerate() {
        assert_torus_pair_balances(&format!("case {index}"), &other, vb);
    }
}

#[test]
fn a_patch_corner_clipped_between_two_samples_keeps_both_cuts() {
    use super::traced_lift::label_changes;
    // The segment crosses x = 0.3001 and x = 0.3004, both between the
    // samples 153/512 and 154/512.
    let segment = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let label = |p: [f64; 3]| Ok(usize::from(p[0] > 0.3001) + usize::from(p[0] > 0.3004));
    let cuts = label_changes(&segment, &label).unwrap();
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert!((cuts[0] - 0.3001).abs() < 1e-12 && (cuts[1] - 0.3004).abs() < 1e-12);
}

#[test]
fn torus_loop_clipping_a_patch_corner_balances_volumes() {
    // The contact curve passes 0.008 from the patch vertex (0, -3, 1) of the
    // first torus and crosses the corner patch in a run of about 0.002.
    let second = translated(&crate::analytic::torus(3., 1.).unwrap(), [1.5, 0.4, 0.3]);
    let volume = 2. * std::f64::consts::PI.powi(2) * 3.;
    assert_torus_pair_balances("corner", &second, volume);
}
