use super::super::test_utils::{rotated_translated, translated};
use super::*;

fn only_circles(
    report: &Report<SphereConeComponent>,
    count: usize,
) -> &Report<SphereConeComponent> {
    assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert!(!report.permits_topology_change());
    assert_eq!(report.components.len(), count, "{report:?}");
    report
}
#[allow(clippy::type_complexity)]
fn circle_of(
    component: &SphereConeComponent,
) -> (
    &Curve,
    [f64; 3],
    f64,
    [f64; 3],
    &[SpherePatchCircle],
    &[CylinderPatchCurve],
    f64,
) {
    let SphereConeComponent::Circle {
        curve,
        center,
        radius,
        normal,
        sphere_uv,
        cone_uv,
        max_sample_residual,
    } = component
    else {
        panic!("expected a circle component");
    };
    (
        curve,
        *center,
        *radius,
        *normal,
        sphere_uv,
        cone_uv,
        *max_sample_residual,
    )
}
fn sphere_residual(point: [f64; 3], center: [f64; 3], radius: f64) -> f64 {
    let d = sub(point, center);
    (d[0].hypot(d[1]).hypot(d[2]) - radius).abs()
}
/// Cone side profile residual of the canonical z-up frames used here.
fn side_residual_z(point: [f64; 3], r_bottom: f64, slope: f64) -> f64 {
    (point[0].hypot(point[1]) - (r_bottom + slope * point[2])).abs()
}
/// Worst residual of lifted UV arcs evaluated through their own surface,
/// against the sphere equation and a per-circle cone predicate.
fn uv_samples(
    sphere_model: &Model,
    cone_model: &Model,
    sphere_center: [f64; 3],
    sphere_radius: f64,
    sphere_uv: &[SpherePatchCircle],
    cone_uv: &[CylinderPatchCurve],
    cone_check: impl Fn([f64; 3]) -> f64,
) -> f64 {
    let mut worst = 0_f64;
    for lift in sphere_uv {
        let surface = &sphere_model.faces[lift.patch].surface;
        for arc in &lift.arcs {
            for k in 0..=8 {
                let uv = arc.evaluate(k as f64 / 8.).unwrap().point;
                let p = surface
                    .evaluate(uv[0].clamp(0., 1.), uv[1].clamp(0., 1.))
                    .unwrap()
                    .point;
                let p = [p[0], p[1], p[2]];
                worst = worst
                    .max(sphere_residual(p, sphere_center, sphere_radius))
                    .max(cone_check(p));
            }
        }
    }
    for lift in cone_uv {
        let surface = &cone_model.faces[lift.patch].surface;
        for arc in &lift.arcs {
            for k in 0..=8 {
                let uv = arc.evaluate(k as f64 / 8.).unwrap().point;
                assert!((0. ..=1.).contains(&uv[0]) && (0. ..=1.).contains(&uv[1]));
                let p = surface.evaluate(uv[0], uv[1]).unwrap().point;
                let p = [p[0], p[1], p[2]];
                worst = worst
                    .max(sphere_residual(p, sphere_center, sphere_radius))
                    .max(cone_check(p));
            }
        }
    }
    worst
}

#[test]
fn two_side_circles_match_the_quadratic_oracle() {
    // Frustum r 1 -> 3 over z 0..6 (slope 1/3); sphere r=2 centered on
    // the axis at z=3: rho_c = 2, discriminant 4(4 * 10/9 - 4) = 16/9,
    // roots q = (-2/3 +- 2/3) * 9/10 = 0 and -1.2 — two exact side
    // circles at z = 3 (radius 2) and z = 1.8 (radius 1.6), the sphere
    // clear of both cap planes and both rims.
    let sphere = translated(&brep_core::analytic::sphere(2.).unwrap(), [0., 0., 3.]);
    let cone = brep_core::analytic::frustum(1., 3., 6.).unwrap();
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let report = only_circles(&report, 2);
    let q = |sign: f64| (-2. / 3. + sign * 2. / 3.) * 0.9;
    for (component, qi) in report.components.iter().zip([q(-1.), q(1.)]) {
        let z = 3. + qi;
        let rho = 1. + z / 3.;
        let (curve, center, radius, normal, sphere_uv, cone_uv, sampled) = circle_of(component);
        assert!((radius - rho).abs() <= 1e-12, "{radius}");
        assert!(
            sub(center, [0., 0., z]).iter().all(|x| x.abs() <= 1e-12),
            "{center:?}"
        );
        assert!(normal[2].abs() >= 1. - 1e-12, "{normal:?}");
        // Exact rational circle: four 90-degree arcs, weights cos(pi/4).
        assert_eq!(curve.degree, 2);
        assert_eq!(
            curve.knots,
            vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.]
        );
        assert_eq!(curve.control_points.len(), 9);
        assert_eq!(
            curve.weights,
            vec![
                1., ARC_WEIGHT, 1., ARC_WEIGHT, 1., ARC_WEIGHT, 1., ARC_WEIGHT, 1.
            ]
        );
        // Sixteen samples satisfy both implicit equations.
        let mut worst = 0_f64;
        for i in 0..16 {
            let p = curve.evaluate(i as f64 / 4.).unwrap().point;
            let p = [p[0], p[1], p[2]];
            worst = worst
                .max(sphere_residual(p, [0., 0., 3.], 2.))
                .max(side_residual_z(p, 1., 1. / 3.));
        }
        assert!(worst <= 1e-12, "{worst}");
        assert!(sampled <= 1e-12, "{sampled}");
        // Side circles lift to iso-v lines on all four side patches.
        assert_eq!(cone_uv.len(), 4);
        for lift in cone_uv {
            assert_eq!(lift.arcs.len(), 1);
            let arc = &lift.arcs[0];
            assert_eq!(arc.degree, 1);
            assert!((arc.control_points[0][1] - z / 6.).abs() <= 1e-12);
            assert!((arc.control_points[1][1] - z / 6.).abs() <= 1e-12);
        }
        assert!(!sphere_uv.is_empty());
        let uv_worst = uv_samples(&sphere, &cone, [0., 0., 3.], 2., sphere_uv, cone_uv, |p| {
            side_residual_z(p, 1., 1. / 3.)
        });
        assert!(uv_worst <= 1e-9, "{uv_worst}");
    }
}

#[test]
fn one_circle_survives_clipping_by_the_finite_height() {
    // Frustum r 2 -> 4 over z 0..6 (slope 1/3); sphere r=2.5 at z=0.5:
    // rho_c = 13/6, discriminant 4(6.25 * 10/9 - 169/36) = 9, roots
    // q = (-13/18 +- 3/2) * 9/10 = 0.7 and -2 — only t = 1.2 survives,
    // radius 2.4. The bottom cap circle would have radius sqrt(6) > 2,
    // outside the disk.
    let sphere = translated(&brep_core::analytic::sphere(2.5).unwrap(), [0., 0., 0.5]);
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let report = only_circles(&report, 1);
    let (curve, center, radius, _, _, cone_uv, sampled) = circle_of(&report.components[0]);
    assert!((radius - 2.4).abs() <= 1e-12, "{radius}");
    assert!(
        sub(center, [0., 0., 1.2]).iter().all(|x| x.abs() <= 1e-12),
        "{center:?}"
    );
    let mut worst = 0_f64;
    for i in 0..16 {
        let p = curve.evaluate(i as f64 / 4.).unwrap().point;
        let p = [p[0], p[1], p[2]];
        worst = worst
            .max(sphere_residual(p, [0., 0., 0.5], 2.5))
            .max(side_residual_z(p, 2., 1. / 3.));
    }
    assert!(worst <= 1e-12, "{worst}");
    assert!(sampled <= 1e-12);
    assert_eq!(cone_uv.len(), 4);
}

#[test]
fn small_sphere_poking_through_a_cap_yields_a_cap_circle() {
    // Frustum r 2 -> 4 over z 0..6; sphere r=1.5 centered 0.5 below the
    // top ring plane z=6: circle of radius sqrt(2) in the cap plane,
    // inside the top disk (ring radius 4); the side line stays
    // unreachable (distance 3.64 > 1.5).
    let sphere = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 5.5]);
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let report = only_circles(&report, 1);
    let (curve, center, radius, _, sphere_uv, cone_uv, sampled) =
        circle_of(&report.components[0]);
    let oracle = 2_f64.sqrt();
    assert!((radius - oracle).abs() <= 1e-12, "{radius}");
    assert!(
        sub(center, [0., 0., 6.]).iter().all(|x| x.abs() <= 1e-12),
        "{center:?}"
    );
    let mut worst = 0_f64;
    for i in 0..16 {
        let p = curve.evaluate(i as f64 / 4.).unwrap().point;
        let p = [p[0], p[1], p[2]];
        worst = worst
            .max(sphere_residual(p, [0., 0., 5.5], 1.5))
            .max((p[2] - 6.).abs());
    }
    assert!(worst <= 1e-12, "{worst}");
    assert!(sampled <= 1e-12);
    // Cap lift: one face, four exact 90-degree arcs of the UV circle of
    // radius sqrt(2)/(2*4) about [1/2, 1/2].
    assert_eq!(cone_uv.len(), 1);
    let lift = &cone_uv[0];
    assert_eq!(lift.arcs.len(), 4);
    for arc in &lift.arcs {
        assert_eq!(arc.degree, 2);
        assert_eq!(arc.weights, vec![1., ARC_WEIGHT, 1.]);
        let endpoint = &arc.control_points[0];
        let uvr = (endpoint[0] - 0.5).hypot(endpoint[1] - 0.5);
        assert!((uvr - oracle / 8.).abs() <= 1e-12, "{uvr}");
    }
    let uv_worst = uv_samples(
        &sphere,
        &cone,
        [0., 0., 5.5],
        1.5,
        sphere_uv,
        cone_uv,
        |p| (p[2] - 6.).abs(),
    );
    assert!(uv_worst <= 1e-9, "{uv_worst}");
}

#[test]
fn bottom_cap_circle_uses_the_bottom_cap_face() {
    // Sphere r=1.5 centered 0.5 above the bottom ring plane z=0 of
    // frustum r 2 -> 4 over z 0..6: circle of radius sqrt(2) inside the
    // bottom disk (ring radius 2), on the bottom cap face.
    let sphere = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 0.5]);
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let report = only_circles(&report, 1);
    let (_, center, radius, _, _, cone_uv, _) = circle_of(&report.components[0]);
    assert!((radius - 2_f64.sqrt()).abs() <= 1e-12);
    assert!(sub(center, [0., 0., 0.]).iter().all(|x| x.abs() <= 1e-12));
    assert_eq!(cone_uv.len(), 1);
    // The bottom cap is a different face than the top cap; its lift
    // still evaluates onto the sphere and the cap plane.
    let lift = &cone_uv[0];
    let surface = &cone.faces[lift.patch].surface;
    for arc in &lift.arcs {
        for k in 0..=8 {
            let uv = arc.evaluate(k as f64 / 8.).unwrap().point;
            let p = surface.evaluate(uv[0], uv[1]).unwrap().point;
            let p = [p[0], p[1], p[2]];
            assert!(sphere_residual(p, [0., 0., 0.5], 1.5) <= 1e-9);
            assert!(p[2].abs() <= 1e-9);
        }
    }
}

#[test]
fn zero_circle_configurations_resolve_empty() {
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    // Small sphere strictly inside the side wall, clear of both caps.
    let inside = translated(&brep_core::analytic::sphere(0.5).unwrap(), [0., 0., 3.]);
    // Sphere beyond the top ring plane, no reach back.
    let beyond = translated(&brep_core::analytic::sphere(1.).unwrap(), [0., 0., 8.]);
    // Large sphere swallowing the whole frustum (side roots beyond the
    // height, cap circles outside the disks).
    let swallow = translated(&brep_core::analytic::sphere(20.).unwrap(), [0., 0., 3.]);
    for sphere in [&inside, &beyond, &swallow] {
        let report = intersect_sphere_cone(sphere, &cone, Options::default()).unwrap();
        assert!(
            report.components.is_empty() && report.unresolved.is_empty(),
            "{report:?}"
        );
        assert_eq!(report.coverage, Coverage::NumericallyResolved);
    }
}

#[test]
fn side_tangency_stays_a_tangency_region() {
    let cone = brep_core::analytic::frustum(1., 3., 6.).unwrap();
    // Tangent to the side line: r == rho_c / sqrt(1+m^2) = 6/sqrt(10)
    // for the sphere centered at z=3 — a double root, never a circle.
    let tangent = 6. / 10_f64.sqrt();
    for r in [tangent, tangent + 2e-15, tangent - 2e-15] {
        let sphere = translated(&brep_core::analytic::sphere(r).unwrap(), [0., 0., 3.]);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.components.is_empty(), "{report:?}");
        assert_eq!(report.coverage, Coverage::Incomplete);
        assert_eq!(
            report.unresolved[0].reason,
            UnresolvedReason::TangencyOrMultipleRoot
        );
        assert!(!report.permits_topology_change());
    }
    // Just clear of the band on the outside: provable miss, resolved.
    let clear = translated(
        &brep_core::analytic::sphere(tangent - 1e-9).unwrap(),
        [0., 0., 3.],
    );
    let report = intersect_sphere_cone(&clear, &cone, Options::default()).unwrap();
    assert!(
        report.components.is_empty() && report.unresolved.is_empty(),
        "{report:?}"
    );
    // Just across: two small transverse side circles around the foot
    // t = 3 - 0.6 = 2.4.
    let across = translated(
        &brep_core::analytic::sphere(tangent + 1e-9).unwrap(),
        [0., 0., 3.],
    );
    let report = intersect_sphere_cone(&across, &cone, Options::default()).unwrap();
    only_circles(&report, 2);
}

#[test]
fn rim_contact_stays_unresolved() {
    // Sphere centered on the bottom ring plane with r == r_bottom: the
    // whole bottom rim circle lies on the sphere — a tangent boundary
    // contact, never a guessed circle.
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let sphere = brep_core::analytic::sphere(2.).unwrap();
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::TangencyOrMultipleRoot
    );
}

#[test]
fn apex_contact_stays_unresolved() {
    // True-apex cone r 0 -> 3 over z 0..5 (apex at the bottom ring
    // plane). Sphere r=2 centered at z=2 passes through the apex (rim
    // distance sqrt(4+0) == r): the apex root stays a tangency region
    // while the other root — a clean transverse side circle — still
    // reports as a component.
    let cone = brep_core::analytic::frustum(0., 3., 5.).unwrap();
    let sphere = translated(&brep_core::analytic::sphere(2.).unwrap(), [0., 0., 2.]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::TangencyOrMultipleRoot
    );
    assert_eq!(report.components.len(), 1, "{report:?}");
    let (_, center, radius, _, _, cone_uv, sampled) = circle_of(&report.components[0]);
    // Oracle: rho_c = 6/5, roots q = (-18/25 +- 2) * 25/34; the in-range
    // root is q = 32/34 = 16/17, t = 50/17, rho = 3 * 10/17 = 30/17.
    let t = 50. / 17.;
    assert!((radius - 30. / 17.).abs() <= 1e-12, "{radius}");
    assert!(
        sub(center, [0., 0., t]).iter().all(|x| x.abs() <= 1e-12),
        "{center:?}"
    );
    assert!(sampled <= 1e-12);
    assert_eq!(cone_uv.len(), 4);
    // Sphere centered at the apex height cutting the side transversally
    // (apex strictly inside the sphere) stays resolved.
    let clear = translated(&brep_core::analytic::sphere(2.).unwrap(), [0., 0., 1e-6]);
    let report = intersect_sphere_cone(&clear, &cone, Options::default()).unwrap();
    only_circles(&report, 1);
}

#[test]
fn cap_plane_touch_stays_a_tangency_region() {
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    // r=1.5 sphere tangent to the top cap plane z=6 from inside.
    let sphere = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 4.5]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::TangencyOrMultipleRoot
    );
    // Just clear of the band: strictly inside, empty and resolved.
    let clear = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 4.5 - 1e-9]);
    let report = intersect_sphere_cone(&clear, &cone, Options::default()).unwrap();
    assert!(
        report.components.is_empty() && report.unresolved.is_empty(),
        "{report:?}"
    );
    // Just across: a small transverse cap circle.
    let across = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 4.5 + 1e-9]);
    let report = intersect_sphere_cone(&across, &cone, Options::default()).unwrap();
    only_circles(&report, 1);
}

#[test]
fn near_axial_offset_within_the_band_stays_unresolved() {
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let sphere = translated(&brep_core::analytic::sphere(2.5).unwrap(), [1e-10, 0., 0.5]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::NearCoincidence
    );
}

/// Every traced cycle is closed, certified complete and within tolerance,
/// lies on the sphere and on the solid's own nappe inside the slab.
fn assert_own_nappe_cycles(report: &Report<SphereConeComponent>, cone: &Model, radius: f64, at: [f64; 3]) {
    let canon = recognize_cone(cone).unwrap().unwrap();
    assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.permits_topology_change());
    for component in &report.components {
        let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, sphere_uv, cone_uv, .. } =
            component
        else {
            panic!("expected a traced cycle");
        };
        assert!(*complete && *distance_bound <= crate::TRACE_TOLERANCE, "{distance_bound}");
        assert!(*lift_deviation <= crate::LIFT_TOLERANCE, "{lift_deviation}");
        assert!(!sphere_uv.is_empty() && !cone_uv.is_empty());
        assert_eq!(pieces.last().unwrap().control_points.last(), pieces[0].control_points.first());
        for w in pieces.windows(2) {
            assert_eq!(w[0].control_points.last(), w[1].control_points.first());
        }
        for piece in pieces {
            let [lo, hi] = piece.domain();
            for k in 0..=40 {
                let p = point3(&piece.evaluate(lo + (hi - lo) * k as f64 / 40.).unwrap().point);
                let d = sub(p, at);
                assert!((d[0].hypot(d[1]).hypot(d[2]) - radius).abs() <= crate::TRACE_TOLERANCE);
                let q = sub(p, canon.bottom);
                let z = dot(q, canon.axis);
                let rho = dot(q, canon.frame[0]).hypot(dot(q, canon.frame[1]));
                let c = canon.r_bottom + canon.slope * z;
                assert!((-1e-6..=canon.height + 1e-6).contains(&z), "outside the slab: {p:?}");
                // Wall pieces sit on the own nappe (c > 0); cap pieces sit
                // in a cap plane inside the wall.
                let on_wall = (rho - c).abs() / canon.slope.hypot(1.) <= crate::TRACE_TOLERANCE;
                let on_cap = z.abs().min((z - canon.height).abs()) <= crate::TRACE_TOLERANCE && rho <= c + 1e-6;
                assert!(c > 0. && (on_wall || on_cap), "{p:?}: c {c} rho {rho}");
            }
        }
    }
}

#[test]
fn off_axis_spheres_containing_the_apex_are_traced_on_the_own_nappe() {
    // The apex is strictly inside the sphere: every ruling leaves the sphere
    // once, so each nappe carries one loop and only the own one is kept.
    for (rb, rt, h, radius, at, apex) in [
        // True apex on the bottom plane, sphere centre above and below it.
        (0., 3., 6., 1., [0.5, 0., 0.5], [0., 0., 0.]),
        (0., 3., 6., 1., [0.9, 0., -0.3], [0., 0., 0.]),
        // True apex on the top plane.
        (3., 0., 6., 1., [0.5, 0., 5.5], [0., 0., 6.]),
        // Frustum: the apex is 6 below the bottom cap, the cap is crossed.
        (2., 4., 6., 5.5, [1.5, 0., -3.], [0., 0., -6.]),
    ] {
        let cone = brep_core::analytic::frustum(rb, rt, h).unwrap();
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert_eq!(report.components.len(), 1, "{rb} {rt} at {at:?}");
        assert_own_nappe_cycles(&report, &cone, radius, at);
        // The kept loop stays away from the apex by the sphere's clearance.
        let d = sub(apex, at);
        let clearance = radius - d[0].hypot(d[1]).hypot(d[2]);
        assert!(clearance > 0.);
        let SphereConeComponent::Traced { pieces, .. } = &report.components[0] else { unreachable!() };
        for piece in pieces {
            let [lo, hi] = piece.domain();
            for k in 0..=40 {
                let p = point3(&piece.evaluate(lo + (hi - lo) * k as f64 / 40.).unwrap().point);
                let q = sub(p, apex);
                assert!(q[0].hypot(q[1]).hypot(q[2]) >= clearance - 1e-6);
            }
        }
    }
}

#[test]
fn off_axis_spheres_crossing_both_nappes_keep_only_the_own_nappe_loop() {
    // Wide cone (slope 2, apex at the origin). A sphere centred in the apex
    // plane 2 off the axis is 2 / sqrt(5) = 0.894 from either nappe and 2
    // from the apex: radius 1.4 crosses both nappes and misses the apex.
    let cone = brep_core::analytic::frustum(0., 6., 3.).unwrap();
    let (radius, at) = (1.4, [2., 0.3, 0.]);
    let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert_eq!(report.components.len(), 1, "{report:?}");
    assert_own_nappe_cycles(&report, &cone, radius, at);
    // Mirrored below the apex plane the sphere only crosses the other
    // nappe, which is outside the solid: resolved and empty.
    let below = translated(&brep_core::analytic::sphere(1.3).unwrap(), [1.4, 0., -0.6]);
    let narrow = brep_core::analytic::frustum(0., 3., 6.).unwrap();
    let report = intersect_sphere_cone(&below, &narrow, Options::default()).unwrap();
    assert!(report.components.is_empty() && report.unresolved.is_empty(), "{report:?}");
}

#[test]
fn spheres_through_the_apex_or_tangent_to_the_other_nappe_are_refused() {
    let tangency = |report: &Report<SphereConeComponent>| {
        assert!(report.components.is_empty(), "{report:?}");
        assert_eq!(report.coverage, Coverage::Incomplete);
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(report.unresolved[0].reason, UnresolvedReason::TangencyOrMultipleRoot);
    };
    // Through the true apex (3-4-5 offset, radius 1): a singular contact.
    let cone = brep_core::analytic::frustum(0., 3., 6.).unwrap();
    for at in [[0.6, 0., 0.8], [0.6, 0., -0.8], [0.8, 0., -0.6]] {
        let sphere = translated(&brep_core::analytic::sphere(1.).unwrap(), at);
        tangency(&intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap());
    }
    // Through the apex of a frustum, 6 below its bottom cap.
    let frustum = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let sphere = translated(&brep_core::analytic::sphere(5.).unwrap(), [3., 0., -2.]);
    tangency(&intersect_sphere_cone(&sphere, &frustum, Options::default()).unwrap());
    // Tangent to the other nappe from outside: slope 1/2, centre 1 below
    // the apex plane and 3 off the axis is (3 * 2 - 1 * 1) / sqrt(5) from
    // the other nappe line, with its foot on that nappe.
    let sphere = translated(&brep_core::analytic::sphere(5_f64.sqrt()).unwrap(), [3., 0., -1.]);
    tangency(&intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap());
    // A hair off the apex is never guessed: either an explicit unresolved
    // region with no components, or cycles that pass every certificate.
    for radius in [1. + 1e-7, 1. - 1e-7] {
        let at = [0.6, 0., 0.8];
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        if report.unresolved.is_empty() {
            assert_own_nappe_cycles(&report, &cone, radius, at);
        } else {
            assert!(report.components.is_empty(), "{report:?}");
            assert_eq!(report.coverage, Coverage::Incomplete);
        }
    }
}

#[test]
fn apex_and_other_nappe_booleans_balance_volumes() {
    use std::f64::consts::PI;
    let volume = |m: &Model| brep_core::analysis::mass_properties(m, 1e-5, 2_000_000).unwrap().signed_volume_mm3;
    for (rb, rt, h, radius, at) in [
        // Apex inside the sphere.
        (0., 3., 6., 1., [0.5, 0., 0.5]),
        // Both nappes crossed, apex outside.
        (0., 6., 3., 1.4, [2., 0.3, 0.]),
    ] {
        let cone = brep_core::analytic::frustum(rb, rt, h).unwrap();
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let vo = PI * h * (rb * rb + rb * rt + rt * rt) / 3.;
        let vs = 4. / 3. * PI * radius.powi(3);
        let run = |a: &Model, b: &Model, op: &str| {
            crate::sphere_cone_boolean(a, b, op).unwrap_or_else(|e| panic!("{op} at {at:?}: {e:?}"))
        };
        let u = run(&sphere, &cone, "union");
        let i = run(&sphere, &cone, "intersection");
        let d = run(&cone, &sphere, "difference");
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
fn off_axis_spheres_crossing_the_apex_plane_but_missing_the_other_nappe_are_traced() {
    // Frustum r 2 -> 4 over 0..6: apex plane at z = -6. The sphere spans
    // z -6.5..2.5 (crosses the apex plane and the bottom cap) but stays 5
    // from the apex and farther from the lower nappe, so it only meets the
    // solid's own nappe.
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    let (radius, at) = (4.5, [3., 0., -2.]);
    let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
    assert!(!report.components.is_empty());
    for component in &report.components {
        let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, .. } = component else {
            panic!("expected a traced cycle");
        };
        assert!(*complete && *distance_bound <= crate::TRACE_TOLERANCE);
        assert!(*lift_deviation <= crate::LIFT_TOLERANCE);
        assert_eq!(pieces.last().unwrap().control_points.last(), pieces[0].control_points.first());
        for piece in pieces {
            for k in 0..=40 {
                let p = piece.evaluate(k as f64 / 40.).unwrap().point;
                assert!(p[2] >= -1e-6, "point below the bottom cap: {p:?}");
            }
        }
    }
}

#[test]
fn other_nappe_distance_matches_the_meridian_geometry() {
    use super::sphere_cone_component::other_nappe_distance;
    // slope 1/3, point 4 above the apex, 3 off axis: closest is the apex.
    assert!((other_nappe_distance(4., 3., 1. / 3.) - 5.).abs() < 1e-12);
    // A point on the other nappe is at distance zero.
    assert!(other_nappe_distance(-3., 1., 1. / 3.).abs() < 1e-12);
    // Negative slope mirrors the configuration.
    assert!(other_nappe_distance(3., 1., -1. / 3.).abs() < 1e-12);
    assert!((other_nappe_distance(-4., 3., -1. / 3.) - 5.).abs() < 1e-12);
}

#[test]
fn off_axis_spheres_between_the_caps_are_traced_and_complete() {
    for (cone, radius, at) in [
        (brep_core::analytic::frustum(2., 4., 6.).unwrap(), 1., [3., 0., 3.]),
        (brep_core::analytic::frustum(4., 1., 6.).unwrap(), 1.2, [1.5, 1., 2.5]),
    ] {
        let canon = recognize_cone(&cone).unwrap().unwrap();
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{radius} at {at:?}: {:?}", report.unresolved);
        assert!(!report.components.is_empty());
        for component in &report.components {
            let SphereConeComponent::Traced { pieces, distance_bound, complete, sphere_uv, cone_uv, lift_deviation, .. } = component else {
                panic!("expected a traced loop");
            };
            assert!(*distance_bound <= crate::TRACE_TOLERANCE);
            assert!(*complete, "{radius} at {at:?}");
            assert!(*lift_deviation <= crate::LIFT_TOLERANCE);
            assert!(!sphere_uv.is_empty() && !cone_uv.is_empty());
            for piece in pieces {
                for k in 0..=40 {
                    let p = piece.evaluate(k as f64 / 40.).unwrap().point;
                    let p = [p[0], p[1], p[2]];
                    let d = sub(p, at);
                    assert!((d[0].hypot(d[1]).hypot(d[2]) - radius).abs() <= crate::TRACE_TOLERANCE);
                    // Meridian distance to the cone line.
                    let q = sub(p, canon.bottom);
                    let z = dot(q, canon.axis);
                    let rho = dot(q, canon.frame[0]).hypot(dot(q, canon.frame[1]));
                    let gap = (rho - canon.r_bottom - canon.slope * z).abs() / canon.slope.hypot(1.);
                    assert!(gap <= crate::TRACE_TOLERANCE, "{gap}");
                }
            }
        }
    }
}

#[test]
fn off_axis_spheres_reaching_a_frustum_cap_give_closed_certified_cycles() {
    let cone = brep_core::analytic::frustum(2., 4., 6.).unwrap();
    for (radius, at) in [(2.5, [1., 0.5, 5.5]), (1., [0.5, 0., -0.3])] {
        let sphere = translated(&brep_core::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{radius} at {at:?}: {:?}", report.unresolved);
        assert!(!report.components.is_empty());
        for component in &report.components {
            let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, .. } = component
            else {
                panic!("expected a traced cycle");
            };
            assert!(*complete && *distance_bound <= crate::TRACE_TOLERANCE);
            assert!(*lift_deviation <= crate::LIFT_TOLERANCE);
            assert_eq!(pieces.last().unwrap().control_points.last(), pieces[0].control_points.first());
        }
    }
}

#[test]
fn noncanonical_operands_are_explicit_unsupported_regions() {
    let sphere = brep_core::analytic::sphere(2.).unwrap();
    let cone = brep_core::analytic::frustum(1., 2., 3.).unwrap();
    // An equal-radius frustum is a cylinder (refused as a cone operand),
    // and tubes, cuboids and tori are neither canonical operand; swapped
    // operand order is refused by the fixed order.
    for (a, b) in [
        (
            brep_core::analytic::sphere(2.).unwrap(),
            brep_core::analytic::cylinder(1., 3.).unwrap(),
        ),
        (
            brep_core::analytic::sphere(2.).unwrap(),
            brep_core::analytic::tube(2., 1., 3.).unwrap(),
        ),
        (
            brep_core::cuboid([0., 0., 0.], [1., 1., 1.]).unwrap(),
            brep_core::analytic::frustum(1., 2., 3.).unwrap(),
        ),
        (
            brep_core::analytic::torus(3., 1.).unwrap(),
            brep_core::analytic::frustum(1., 2., 3.).unwrap(),
        ),
        (
            brep_core::analytic::frustum(1., 2., 3.).unwrap(),
            brep_core::analytic::sphere(2.).unwrap(),
        ),
    ] {
        let report = intersect_sphere_cone(&a, &b, Options::default()).unwrap();
        assert!(report.components.is_empty(), "{report:?}");
        assert_eq!(report.coverage, Coverage::Incomplete);
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(
            report.unresolved[0].reason,
            UnresolvedReason::UnsupportedSurface
        );
    }
    // A canonical pair still resolves: sphere r=1.5 at z=1 against the
    // frustum r 1 -> 2 over z 0..3 crosses the side once (the other root
    // is below the bottom ring; the bottom cap circle radius sqrt(1.25)
    // lies outside the unit disk).
    let s15 = translated(&brep_core::analytic::sphere(1.5).unwrap(), [0., 0., 1.]);
    let report = intersect_sphere_cone(&s15, &cone, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert_eq!(report.components.len(), 1);
    // A structurally perturbed cone fails validation as a hard error.
    let mut perturbed = brep_core::analytic::frustum(1., 2., 3.).unwrap();
    perturbed.faces[0].surface.weights[1][0] = 0.5;
    assert!(intersect_sphere_cone(&sphere, &perturbed, Options::default()).is_err());
}

#[test]
fn rotated_translated_placement_keeps_the_exact_circles() {
    // Rigid placement of the whole axial configuration about X by 0.5.
    let angle = 0.5;
    let offset = [0.3, -0.2, 1.1];
    let sphere = rotated_translated(
        &translated(&brep_core::analytic::sphere(2.).unwrap(), [0., 0., 3.]),
        angle,
        offset,
    );
    let cone = rotated_translated(
        &brep_core::analytic::frustum(1., 3., 6.).unwrap(),
        angle,
        offset,
    );
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let report = only_circles(&report, 2);
    // Independent binary64 oracle in the placed frame.
    let (sin, cos) = angle.sin_cos();
    let placed = |p: [f64; 3]| {
        [
            p[0] + offset[0],
            cos * p[1] - sin * p[2] + offset[1],
            sin * p[1] + cos * p[2] + offset[2],
        ]
    };
    let sphere_center = placed([0., 0., 3.]);
    let axis = {
        let a = placed([0., 0., 1.]);
        let b = placed([0., 0., 0.]);
        sub(a, b)
    };
    let q = |sign: f64| (-2. / 3. + sign * 2. / 3.) * 0.9;
    for (component, qi) in report.components.iter().zip([q(-1.), q(1.)]) {
        let z = 3. + qi;
        let rho = 1. + z / 3.;
        let (curve, center, radius, normal, sphere_uv, cone_uv, sampled) = circle_of(component);
        let expected = placed([0., 0., z]);
        assert!((radius - rho).abs() <= 1e-12, "{radius}");
        assert!(
            sub(center, expected).iter().all(|x| x.abs() <= 1e-12),
            "{center:?}"
        );
        assert!(
            sub(normal, axis).iter().all(|x| x.abs() <= 1e-12),
            "{normal:?}"
        );
        let mut worst = 0_f64;
        for i in 0..16 {
            let p = curve.evaluate(i as f64 / 4.).unwrap().point;
            let p = [p[0], p[1], p[2]];
            worst = worst.max(sphere_residual(p, sphere_center, 2.)).max({
                let rel = sub(p, expected);
                let a = dot(rel, axis);
                let perp = sub(rel, axis.map(|x| x * a));
                (perp[0].hypot(perp[1]).hypot(perp[2]) - rho).abs()
            });
        }
        assert!(worst <= 1e-12, "{worst}");
        assert!(sampled <= 1e-12);
        assert_eq!(cone_uv.len(), 4);
        assert!(!sphere_uv.is_empty());
        let axis = normal;
        let uv_worst = uv_samples(&sphere, &cone, sphere_center, 2., sphere_uv, cone_uv, |p| {
            let rel = sub(p, placed([0., 0., 0.]));
            let a = dot(rel, axis);
            let perp = sub(rel, axis.map(|x| x * a));
            (perp[0].hypot(perp[1]).hypot(perp[2]) - (1. + a / 3.)).abs()
        });
        assert!(uv_worst <= 1e-9, "{uv_worst}");
    }
}
