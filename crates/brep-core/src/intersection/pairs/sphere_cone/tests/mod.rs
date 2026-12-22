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
    let sphere = translated(&crate::analytic::sphere(2.).unwrap(), [0., 0., 3.]);
    let cone = crate::analytic::frustum(1., 3., 6.).unwrap();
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
    let sphere = translated(&crate::analytic::sphere(2.5).unwrap(), [0., 0., 0.5]);
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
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
    let sphere = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 5.5]);
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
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
    let sphere = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 0.5]);
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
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
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    // Small sphere strictly inside the side wall, clear of both caps.
    let inside = translated(&crate::analytic::sphere(0.5).unwrap(), [0., 0., 3.]);
    // Sphere beyond the top ring plane, no reach back.
    let beyond = translated(&crate::analytic::sphere(1.).unwrap(), [0., 0., 8.]);
    // Large sphere swallowing the whole frustum (side roots beyond the
    // height, cap circles outside the disks).
    let swallow = translated(&crate::analytic::sphere(20.).unwrap(), [0., 0., 3.]);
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
    let cone = crate::analytic::frustum(1., 3., 6.).unwrap();
    // Tangent to the side line: r == rho_c / sqrt(1+m^2) = 6/sqrt(10)
    // for the sphere centered at z=3 — a double root, never a circle.
    let tangent = 6. / 10_f64.sqrt();
    for r in [tangent, tangent + 2e-15, tangent - 2e-15] {
        let sphere = translated(&crate::analytic::sphere(r).unwrap(), [0., 0., 3.]);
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
        &crate::analytic::sphere(tangent - 1e-9).unwrap(),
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
        &crate::analytic::sphere(tangent + 1e-9).unwrap(),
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
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    let sphere = crate::analytic::sphere(2.).unwrap();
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
    let cone = crate::analytic::frustum(0., 3., 5.).unwrap();
    let sphere = translated(&crate::analytic::sphere(2.).unwrap(), [0., 0., 2.]);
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
    let clear = translated(&crate::analytic::sphere(2.).unwrap(), [0., 0., 1e-6]);
    let report = intersect_sphere_cone(&clear, &cone, Options::default()).unwrap();
    only_circles(&report, 1);
}

#[test]
fn exterior_apex_contact_is_an_isolated_point() {
    let up = crate::analytic::frustum(0., 3., 6.).unwrap();
    let down = crate::analytic::frustum(3., 0., 6.).unwrap();
    // On the axis, and off it with |center - apex| = r exactly (3-4-5). The
    // steepest generator (1, 0, 2) stays behind the tangent plane: 3 - 8 < 0.
    for (cone, at, radius, apex) in [
        (&up, [0., 0., -2.], 2., [0., 0., 0.]),
        (&up, [3., 0., -4.], 5., [0., 0., 0.]),
        (&down, [0., -3., 10.], 5., [0., 0., 6.]),
    ] {
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, cone, Options::default()).unwrap();
        let [SphereConeComponent::Point(hit)] = &report.components[..] else {
            panic!("{report:?}");
        };
        assert!(hit.apex && !hit.cap && !hit.internal);
        assert_eq!(hit.point, apex);
        assert_eq!(hit.wall_uv.len(), 4);
        for lift in &hit.wall_uv {
            let surface = &cone.faces[lift.patch].surface;
            for [u, v] in [lift.uv, lift.end_uv.unwrap()] {
                assert_eq!(surface.evaluate(u, v).unwrap().point, apex);
            }
        }
        assert!(!hit.sphere_uv.is_empty() && report.unresolved.is_empty());
        assert!(!report.permits_topology_change());
    }
}

#[test]
fn apex_contacts_that_enter_the_cone_or_miss_exactness_stay_unresolved() {
    let cone = crate::analytic::frustum(0., 3., 6.).unwrap();
    for (at, radius) in [
        // The generator (1, 0, 2) is in front of the tangent plane, 4 - 3 > 0,
        // so the sphere enters the cone at the apex.
        ([4., 0., -1.5], 4.272001872658765),
        ([4., 0., 3.], 5.),
        // One rounding step away from exact contact.
        ([3., 0., -4. - 3e-14], 5.),
    ] {
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.components.is_empty(), "{at:?}: {report:?}");
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(
            report.unresolved[0].reason,
            UnresolvedReason::TangencyOrMultipleRoot
        );
    }
}

#[test]
fn cap_plane_touch_is_an_isolated_double_point() {
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    // r=1.5 sphere tangent to the top cap plane z=6 from inside.
    let sphere = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 4.5]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    let [SphereConeComponent::Point(hit)]=&report.components[..] else{panic!("{report:?}")};
    assert!(hit.cap && hit.internal);
    assert_eq!(hit.point,[0.,0.,6.]);
    assert_eq!(hit.wall_uv.len(),1);
    assert_eq!(hit.wall_uv[0].uv,[0.5,0.5]);
    assert!(report.unresolved.is_empty());
    assert!(!report.permits_topology_change());
    // Just clear of the band: strictly inside, empty and resolved.
    let clear = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 4.5 - 1e-9]);
    let report = intersect_sphere_cone(&clear, &cone, Options::default()).unwrap();
    assert!(
        report.components.is_empty() && report.unresolved.is_empty(),
        "{report:?}"
    );
    // Just across: a small transverse cap circle.
    let across = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 4.5 + 1e-9]);
    let report = intersect_sphere_cone(&across, &cone, Options::default()).unwrap();
    only_circles(&report, 1);
}

#[test]
fn near_axial_offset_within_the_band_stays_unresolved() {
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    let sphere = translated(&crate::analytic::sphere(2.5).unwrap(), [1e-10, 0., 0.5]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::NearCoincidence
    );
}

/// Every cycle is closed, complete, within both tolerances, on the finite
/// solid's boundary and on the sphere.
fn assert_cycles_on_finite_cone(
    report: &Report<SphereConeComponent>,
    [r_bottom, r_top, height]: [f64; 3],
    center: [f64; 3],
    radius: f64,
) {
    assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
    let slope = (r_top - r_bottom) / height;
    for component in &report.components {
        let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, .. } =
            component
        else {
            panic!("expected a traced cycle");
        };
        assert!(*complete && *distance_bound <= crate::intersection::pairs::TRACE_TOLERANCE);
        assert!(*lift_deviation <= crate::intersection::pairs::LIFT_TOLERANCE);
        assert_eq!(
            pieces.last().unwrap().control_points.last(),
            pieces[0].control_points.first()
        );
        for piece in pieces {
            let [lo, hi] = piece.domain();
            for k in 0..=40 {
                let p = piece.evaluate(lo + (hi - lo) * k as f64 / 40.).unwrap().point;
                let p = [p[0], p[1], p[2]];
                assert!(sphere_residual(p, center, radius).abs() <= 1e-6, "{p:?}");
                let rho = p[0].hypot(p[1]);
                let wall = (rho - r_bottom - slope * p[2]).abs() <= 1e-6;
                let cap = (p[2].abs() <= 1e-6 && rho <= r_bottom + 1e-6)
                    || ((p[2] - height).abs() <= 1e-6 && rho <= r_top + 1e-6);
                assert!((-1e-6..=height + 1e-6).contains(&p[2]) && (wall || cap), "{p:?}");
            }
        }
    }
}

#[test]
fn off_axis_spheres_meeting_the_other_nappe_keep_only_the_solid_nappe() {
    // Apex on the bottom plane, strictly inside the sphere: one loop on each
    // nappe, of which the solid owns the upper one.
    let cone = crate::analytic::frustum(0., 3., 6.).unwrap();
    let at = [0.5, 0., 0.5];
    let sphere = translated(&crate::analytic::sphere(1.).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert_eq!(report.components.len(), 1, "{report:?}");
    assert_cycles_on_finite_cone(&report, [0., 3., 6.], at, 1.);

    // The same solid upside down.
    let down = crate::analytic::frustum(3., 0., 6.).unwrap();
    let at = [0.5, 0., 5.5];
    let sphere = translated(&crate::analytic::sphere(1.).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &down, Options::default()).unwrap();
    assert_eq!(report.components.len(), 1, "{report:?}");
    assert_cycles_on_finite_cone(&report, [3., 0., 6.], at, 1.);

    // Apex plane z = -6 below the bottom cap: the sphere crosses the cap, the
    // wall and the lower nappe.
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    let at = [1.5, 0., -4.];
    let sphere = translated(&crate::analytic::sphere(5.).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(!report.components.is_empty());
    assert_cycles_on_finite_cone(&report, [2., 4., 6.], at, 5.);
}

#[test]
fn a_sphere_on_the_other_nappe_alone_misses_the_solid() {
    // Axis distance 1, 2 below the apex: the sphere cuts only the lower nappe
    // and stays under the apex plane except for its top.
    let cone = crate::analytic::frustum(0., 3., 6.).unwrap();
    let sphere = translated(&crate::analytic::sphere(1.5).unwrap(), [1.6, 0., -1.]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(
        report.components.is_empty() && report.unresolved.is_empty(),
        "{report:?}"
    );
}

#[test]
fn off_axis_apex_contact_stays_a_tangency_region() {
    let cone = crate::analytic::frustum(0., 3., 6.).unwrap();
    // |center - apex| == radius (3-4-5).
    let sphere = translated(&crate::analytic::sphere(0.5).unwrap(), [0.3, 0., 0.4]);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::TangencyOrMultipleRoot
    );
}

#[test]
fn off_axis_spheres_crossing_the_apex_plane_but_missing_the_other_nappe_are_traced() {
    // Frustum r 2 -> 4 over 0..6: apex plane at z = -6. The sphere spans
    // z -6.5..2.5 (crosses the apex plane and the bottom cap) but stays 5
    // from the apex and farther from the lower nappe, so it only meets the
    // solid's own nappe.
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    let (radius, at) = (4.5, [3., 0., -2.]);
    let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
    let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
    assert!(!report.components.is_empty());
    for component in &report.components {
        let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, .. } = component else {
            panic!("expected a traced cycle");
        };
        assert!(*complete && *distance_bound <= crate::intersection::pairs::TRACE_TOLERANCE);
        assert!(*lift_deviation <= crate::intersection::pairs::LIFT_TOLERANCE);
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
    use super::off_axis::other_nappe_distance;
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
        (crate::analytic::frustum(2., 4., 6.).unwrap(), 1., [3., 0., 3.]),
        (crate::analytic::frustum(4., 1., 6.).unwrap(), 1.2, [1.5, 1., 2.5]),
    ] {
        let canon = recognize_cone(&cone).unwrap().unwrap();
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{radius} at {at:?}: {:?}", report.unresolved);
        assert!(!report.components.is_empty());
        for component in &report.components {
            let SphereConeComponent::Traced { pieces, distance_bound, complete, sphere_uv, cone_uv, lift_deviation, .. } = component else {
                panic!("expected a traced loop");
            };
            assert!(*distance_bound <= crate::intersection::pairs::TRACE_TOLERANCE);
            assert!(*complete, "{radius} at {at:?}");
            assert!(*lift_deviation <= crate::intersection::pairs::LIFT_TOLERANCE);
            assert!(!sphere_uv.is_empty() && !cone_uv.is_empty());
            for piece in pieces {
                for k in 0..=40 {
                    let p = piece.evaluate(k as f64 / 40.).unwrap().point;
                    let p = [p[0], p[1], p[2]];
                    let d = sub(p, at);
                    assert!((d[0].hypot(d[1]).hypot(d[2]) - radius).abs() <= crate::intersection::pairs::TRACE_TOLERANCE);
                    // Meridian distance to the cone line.
                    let q = sub(p, canon.bottom);
                    let z = dot(q, canon.axis);
                    let rho = dot(q, canon.frame[0]).hypot(dot(q, canon.frame[1]));
                    let gap = (rho - canon.r_bottom - canon.slope * z).abs() / canon.slope.hypot(1.);
                    assert!(gap <= crate::intersection::pairs::TRACE_TOLERANCE, "{gap}");
                }
            }
        }
    }
}

#[test]
fn off_axis_spheres_reaching_a_frustum_cap_give_closed_certified_cycles() {
    let cone = crate::analytic::frustum(2., 4., 6.).unwrap();
    for (radius, at) in [(2.5, [1., 0.5, 5.5]), (1., [0.5, 0., -0.3])] {
        let sphere = translated(&crate::analytic::sphere(radius).unwrap(), at);
        let report = intersect_sphere_cone(&sphere, &cone, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{radius} at {at:?}: {:?}", report.unresolved);
        assert!(!report.components.is_empty());
        for component in &report.components {
            let SphereConeComponent::Traced { pieces, distance_bound, complete, lift_deviation, .. } = component
            else {
                panic!("expected a traced cycle");
            };
            assert!(*complete && *distance_bound <= crate::intersection::pairs::TRACE_TOLERANCE);
            assert!(*lift_deviation <= crate::intersection::pairs::LIFT_TOLERANCE);
            assert_eq!(pieces.last().unwrap().control_points.last(), pieces[0].control_points.first());
        }
    }
}

#[test]
fn noncanonical_operands_are_explicit_unsupported_regions() {
    let sphere = crate::analytic::sphere(2.).unwrap();
    let cone = crate::analytic::frustum(1., 2., 3.).unwrap();
    // An equal-radius frustum is a cylinder (refused as a cone operand),
    // and tubes, cuboids and tori are neither canonical operand; swapped
    // operand order is refused by the fixed order.
    for (a, b) in [
        (
            crate::analytic::sphere(2.).unwrap(),
            crate::analytic::cylinder(1., 3.).unwrap(),
        ),
        (
            crate::analytic::sphere(2.).unwrap(),
            crate::analytic::tube(2., 1., 3.).unwrap(),
        ),
        (
            crate::cuboid([0., 0., 0.], [1., 1., 1.]).unwrap(),
            crate::analytic::frustum(1., 2., 3.).unwrap(),
        ),
        (
            crate::analytic::torus(3., 1.).unwrap(),
            crate::analytic::frustum(1., 2., 3.).unwrap(),
        ),
        (
            crate::analytic::frustum(1., 2., 3.).unwrap(),
            crate::analytic::sphere(2.).unwrap(),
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
    let s15 = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 1.]);
    let report = intersect_sphere_cone(&s15, &cone, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert_eq!(report.components.len(), 1);
    // A structurally perturbed cone fails validation as a hard error.
    let mut perturbed = crate::analytic::frustum(1., 2., 3.).unwrap();
    perturbed.faces[0].surface.weights[1][0] = 0.5;
    assert!(intersect_sphere_cone(&sphere, &perturbed, Options::default()).is_err());
}

#[test]
fn rotated_translated_placement_keeps_the_exact_circles() {
    // Rigid placement of the whole axial configuration about X by 0.5.
    let angle = 0.5;
    let offset = [0.3, -0.2, 1.1];
    let sphere = rotated_translated(
        &translated(&crate::analytic::sphere(2.).unwrap(), [0., 0., 3.]),
        angle,
        offset,
    );
    let cone = rotated_translated(
        &crate::analytic::frustum(1., 3., 6.).unwrap(),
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
