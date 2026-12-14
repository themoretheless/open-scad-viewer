use super::*;

#[test]
fn sphere_cylinder_components_and_degeneracies_are_redundantly_verified() {
    let cylinder = crate::analytic::cylinder(2., 8.).unwrap();

    // Sphere r = 3 centered on the axis at the cylinder midpoint: the two
    // side circles at z = 4 +- sqrt(9 - 4), radius R = 2. Every sample is
    // re-checked against the sphere and the cylinder side equations.
    let sphere = translated(&crate::analytic::sphere(3.).unwrap(), [0., 0., 4.]);
    let report = intersect_sphere_cylinder(&sphere, &cylinder, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let offset = (9_f64 - 4.).sqrt();
    let mut heights = Vec::new();
    for component in &report.components {
        let SphereCylinderComponent::Circle {
            curve,
            center,
            radius,
            normal,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected a side circle: {report:?}");
        };
        assert!((*radius - 2.).abs() <= EXACT_TOLERANCE, "{radius}");
        assert!(
            (normal[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
            "{normal:?}"
        );
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        heights.push(center[2]);
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            sphere_center_residual(point, [0., 0., 4.], 3.)
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            cylinder_axis_side_residual(point, [0., 0., 0.], [0., 0., 1.], 2.)
        });
        for point in curve_samples(curve, 17) {
            let height = axial3(point, [0., 0., 0.], [0., 0., 1.]);
            assert!(
                (-EXACT_TOLERANCE..=8. + EXACT_TOLERANCE).contains(&height),
                "{point:?} height {height}"
            );
        }
    }
    heights.sort_by(f64::total_cmp);
    assert!(
        (heights[0] - (4. - offset)).abs() <= EXACT_TOLERANCE,
        "{heights:?}"
    );
    assert!(
        (heights[1] - (4. + offset)).abs() <= EXACT_TOLERANCE,
        "{heights:?}"
    );
    assert_reports_equal(
        &report,
        &intersect_sphere_cylinder(&sphere, &cylinder, Options::default()).unwrap(),
    );

    // Small sphere poking through the top cap: the exact cap circle of radius
    // sqrt(1.5^2 - 0.5^2) in the cap plane, inside the disk.
    let cap_sphere = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 7.5]);
    let report = intersect_sphere_cylinder(&cap_sphere, &cylinder, Options::default()).unwrap();
    assert_resolved(&report, 1);
    let SphereCylinderComponent::Circle {
        curve,
        center,
        radius,
        max_sample_residual,
        ..
    } = &report.components[0]
    else {
        panic!("expected the cap circle: {report:?}");
    };
    assert!(
        (*radius - 2_f64.sqrt()).abs() <= EXACT_TOLERANCE,
        "{radius}"
    );
    assert!((center[2] - 8.).abs() <= EXACT_TOLERANCE, "{center:?}");
    assert!(
        *max_sample_residual <= IMPLICIT_TOLERANCE,
        "{max_sample_residual}"
    );
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        sphere_center_residual(point, [0., 0., 7.5], 1.5)
    });
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| (point[2] - 8.).abs());
    for point in curve_samples(curve, 17) {
        assert!(
            point[0].hypot(point[1]) <= 2. + IMPLICIT_TOLERANCE,
            "cap circle leaves the disk: {point:?}"
        );
    }
    assert_reports_equal(
        &report,
        &intersect_sphere_cylinder(&cap_sphere, &cylinder, Options::default()).unwrap(),
    );

    // Equal radii are a coincident band, a cap-plane touch is a tangency, a
    // near-axial offset is a near coincidence and a small inside sphere is a
    // provable miss — all typed, none guessed.
    let equal = translated(&crate::analytic::sphere(2.).unwrap(), [0., 0., 4.]);
    assert_typed_unresolved(
        &intersect_sphere_cylinder(&equal, &cylinder, Options::default()).unwrap(),
        UnresolvedReason::CoincidentTrim,
    );
    let cap_touch = translated(&crate::analytic::sphere(1.5).unwrap(), [0., 0., 6.5]);
    let r=intersect_sphere_cylinder(&cap_touch,&cylinder,Options::default()).unwrap();
    assert_resolved(&r,1);
    assert!(matches!(&r.components[..],[SphereCylinderComponent::Point(hit)] if hit.internal && hit.cap));
    let near_axis = translated(&crate::analytic::sphere(3.).unwrap(), [1e-10, 0., 4.]);
    assert_typed_unresolved(
        &intersect_sphere_cylinder(&near_axis, &cylinder, Options::default()).unwrap(),
        UnresolvedReason::NearCoincidence,
    );
    let inside = translated(&crate::analytic::sphere(1.).unwrap(), [0., 0., 4.]);
    assert_empty_resolved(
        &intersect_sphere_cylinder(&inside, &cylinder, Options::default()).unwrap(),
    );
}

#[test]
fn sphere_sphere_components_and_degeneracies_are_redundantly_verified() {
    // Two radius-2 spheres whose centers are 2.5 apart: the exact circle at
    // axial position a = (r1^2 - r2^2 + d^2) / (2d) = 1.25 with radius
    // sqrt(r1^2 - a^2) = sqrt(2.4375).
    let first = crate::analytic::sphere(2.).unwrap();
    let second = translated(&crate::analytic::sphere(2.).unwrap(), [2.5, 0., 0.]);
    let report = intersect_sphere_sphere(&first, &second, Options::default()).unwrap();
    assert_resolved(&report, 1);
    let SphereSphereComponent::Circle {
        curve,
        center,
        radius,
        normal,
        max_sample_residual,
        ..
    } = &report.components[0] else {panic!("expected a circle")};
    let along = 2.5 / 2.;
    let oracle_radius = (4_f64 - along * along).sqrt();
    assert!(
        (*radius - oracle_radius).abs() <= EXACT_TOLERANCE,
        "{radius}"
    );
    assert!((center[0] - along).abs() <= EXACT_TOLERANCE, "{center:?}");
    assert!(
        center[1].abs() <= EXACT_TOLERANCE && center[2].abs() <= EXACT_TOLERANCE,
        "{center:?}"
    );
    assert!((normal[0] - 1.).abs() <= EXACT_TOLERANCE, "{normal:?}");
    assert!(
        *max_sample_residual <= IMPLICIT_TOLERANCE,
        "{max_sample_residual}"
    );
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        sphere_center_residual(point, [0., 0., 0.], 2.)
    });
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        sphere_center_residual(point, [2.5, 0., 0.], 2.)
    });
    assert_reports_equal(
        &report,
        &intersect_sphere_sphere(&first, &second, Options::default()).unwrap(),
    );

    // External tangency and clean separation are typed; identical spheres are
    // a coincident region; strict containment resolves empty.
    let tangent = translated(&crate::analytic::sphere(2.).unwrap(), [4., 0., 0.]);
    let support=intersect_sphere_sphere(&first,&tangent,Options::default()).unwrap();
    assert_resolved(&support,1);
    assert!(matches!(&support.components[..],[SphereSphereComponent::Point{multiplicity:2,..}]));
    let separate = translated(&crate::analytic::sphere(2.).unwrap(), [5., 0., 0.]);
    assert_empty_resolved(&intersect_sphere_sphere(&first, &separate, Options::default()).unwrap());
    assert_typed_unresolved(
        &intersect_sphere_sphere(&first, &first, Options::default()).unwrap(),
        UnresolvedReason::CoincidentTrim,
    );
    let inner = crate::analytic::sphere(1.).unwrap();
    let outer = crate::analytic::sphere(3.).unwrap();
    assert_empty_resolved(&intersect_sphere_sphere(&inner, &outer, Options::default()).unwrap());
}

#[test]
fn cylinder_cylinder_components_and_degeneracies_are_redundantly_verified() {
    // Two parallel cylinders r = 2 and r = 3 with axes 3.5 apart: the two
    // exact ruling segments at x = (d^2 + r1^2 - r2^2) / (2d), y = +-sqrt(...).
    let first = crate::analytic::cylinder(2., 8.).unwrap();
    let second = translated(
        &crate::analytic::cylinder(3., 8.).unwrap(),
        [3.5, 0., 0.],
    );
    let report = intersect_cylinder_cylinder(&first, &second, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let d = 3.5_f64;
    let x = (d * d + 4. - 9.) / (2. * d);
    let mut signs = Vec::new();
    for component in &report.components {
        let CylinderCylinderComponent::Line {
            curve,
            start,
            end,
            direction,
            contact,
            max_sample_residual,
            ..
        } = component;
        assert_eq!(*contact, Contact::Boundary);
        assert!((start[0] - x).abs() <= EXACT_TOLERANCE, "{start:?}");
        assert!((start[2]).abs() <= EXACT_TOLERANCE, "{start:?}");
        assert!((end[2] - 8.).abs() <= EXACT_TOLERANCE, "{end:?}");
        assert!(
            (direction[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
            "{direction:?}"
        );
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        signs.push(start[1].signum());
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            cylinder_axis_side_residual(point, [0., 0., 0.], [0., 0., 1.], 2.)
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            cylinder_axis_side_residual(point, [3.5, 0., 0.], [0., 0., 1.], 3.)
        });
        for point in curve_samples(curve, 17) {
            let first_height = axial3(point, [0., 0., 0.], [0., 0., 1.]);
            let second_height = axial3(point, [3.5, 0., 0.], [0., 0., 1.]);
            assert!(
                (-EXACT_TOLERANCE..=8. + EXACT_TOLERANCE).contains(&first_height),
                "{point:?}"
            );
            assert!(
                (-EXACT_TOLERANCE..=8. + EXACT_TOLERANCE).contains(&second_height),
                "{point:?}"
            );
        }
    }
    signs.sort_by(f64::total_cmp);
    assert_eq!(signs, vec![-1., 1.]);
    assert_reports_equal(
        &report,
        &intersect_cylinder_cylinder(&first, &second, Options::default()).unwrap(),
    );

    // External tangency (d = r1 + r2) and separation are typed; coaxial equal
    // radii are a coincident side band.
    let tangent = translated(
        &crate::analytic::cylinder(3., 8.).unwrap(),
        [5., 0., 0.],
    );
    assert_typed_unresolved(
        &intersect_cylinder_cylinder(&first, &tangent, Options::default()).unwrap(),
        UnresolvedReason::TangencyOrMultipleRoot,
    );
    let separate = translated(
        &crate::analytic::cylinder(3., 8.).unwrap(),
        [5.5, 0., 0.],
    );
    assert_empty_resolved(
        &intersect_cylinder_cylinder(&first, &separate, Options::default()).unwrap(),
    );
    let coaxial = crate::analytic::cylinder(2., 8.).unwrap();
    assert_typed_unresolved(
        &intersect_cylinder_cylinder(&first, &coaxial, Options::default()).unwrap(),
        UnresolvedReason::CoincidentTrim,
    );
}

#[test]
fn cone_cone_components_and_degeneracies_are_redundantly_verified() {
    // Cone 1: rho = 1 + s/3 over s in 0..6. Cone 2 translated to z = 1:
    // rho = 4 - (s - 1)/2 over s in 1..5. The linear profiles cross at
    // s = 4.2 with radius 2.4: one exact circle.
    let first = crate::analytic::frustum(1., 3., 6.).unwrap();
    let second = translated(
        &crate::analytic::frustum(4., 2., 4.).unwrap(),
        [0., 0., 1.],
    );
    let report = intersect_cone_cone(&first, &second, Options::default()).unwrap();
    assert_resolved(&report, 1);
    let ConeConeComponent::Circle {
        curve,
        center,
        radius,
        normal,
        max_sample_residual,
        ..
    } = &report.components[0];
    assert!((*radius - 2.4).abs() <= EXACT_TOLERANCE, "{radius}");
    assert!((center[2] - 4.2).abs() <= EXACT_TOLERANCE, "{center:?}");
    assert!(
        (normal[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
        "{normal:?}"
    );
    assert!(
        *max_sample_residual <= IMPLICIT_TOLERANCE,
        "{max_sample_residual}"
    );
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        cone_side_residual(point, [0., 0., 0.], [0., 0., 1.], 1., 1. / 3.)
    });
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        cone_side_residual(point, [0., 0., 1.], [0., 0., 1.], 4., -0.5)
    });
    for point in curve_samples(curve, 17) {
        let first_height = axial3(point, [0., 0., 0.], [0., 0., 1.]);
        let second_height = axial3(point, [0., 0., 1.], [0., 0., 1.]);
        assert!(
            (-EXACT_TOLERANCE..=6. + EXACT_TOLERANCE).contains(&first_height),
            "{point:?}"
        );
        assert!(
            (-EXACT_TOLERANCE..=4. + EXACT_TOLERANCE).contains(&second_height),
            "{point:?}"
        );
    }
    assert_reports_equal(
        &report,
        &intersect_cone_cone(&first, &second, Options::default()).unwrap(),
    );

    // Equal taper with a coincident profile over the overlap is a coincident
    // trim; a root clipped beyond the second finite height is a provable miss.
    let coincident = translated(
        &crate::analytic::frustum(5. / 3., 11. / 3., 6.).unwrap(),
        [0., 0., 2.],
    );
    assert_typed_unresolved(
        &intersect_cone_cone(&first, &coincident, Options::default()).unwrap(),
        UnresolvedReason::CoincidentTrim,
    );
    let miss = translated(
        &crate::analytic::frustum(1., 2., 3.).unwrap(),
        [0., 0., 6.5],
    );
    assert_empty_resolved(&intersect_cone_cone(&first, &miss, Options::default()).unwrap());
}

#[test]
fn torus_torus_components_and_tangency_are_redundantly_verified() {
    // Torus R = 3, r = 1 against torus R = 3, r = sqrt(5.2) lifted to z = 3:
    // the meridian circle/circle roots give the exact circles of radii 2.4 and
    // 3.6, both at z = 0.8. Both tube implicits are re-checked per sample.
    let first = crate::analytic::torus(3., 1.).unwrap();
    let second = translated(
        &crate::analytic::torus(3., 5.2_f64.sqrt()).unwrap(),
        [0., 0., 3.],
    );
    let report = intersect_torus_torus(&first, &second, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let mut radii = Vec::new();
    for component in &report.components {
        let TorusTorusComponent::Circle {
            curve,
            center,
            radius,
            normal,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected an exact circle: {report:?}");
        };
        assert!(
            (normal[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
            "{normal:?}"
        );
        assert!((center[2] - 0.8).abs() <= EXACT_TOLERANCE, "{center:?}");
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        radii.push(*radius);
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            torus_implicit_residual(point, [0., 0., 0.], [0., 0., 1.], 3., 1.)
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            torus_implicit_residual(point, [0., 0., 3.], [0., 0., 1.], 3., 5.2_f64.sqrt())
        });
    }
    radii.sort_by(f64::total_cmp);
    assert!((radii[0] - 2.4).abs() <= EXACT_TOLERANCE, "{radii:?}");
    assert!((radii[1] - 3.6).abs() <= EXACT_TOLERANCE, "{radii:?}");
    assert_reports_equal(
        &report,
        &intersect_torus_torus(&first, &second, Options::default()).unwrap(),
    );

    // External meridian tangency (d = r1 + r2) stays a typed tangency region;
    // a clear separation is a provable miss.
    let tangent = translated(&crate::analytic::torus(3., 1.).unwrap(), [0., 0., 2.]);
    assert_typed_unresolved(
        &intersect_torus_torus(&first, &tangent, Options::default()).unwrap(),
        UnresolvedReason::TangencyOrMultipleRoot,
    );
    let miss = translated(
        &crate::analytic::torus(3., 1.).unwrap(),
        [0., 0., 2. + 1e-9],
    );
    assert_empty_resolved(&intersect_torus_torus(&first, &miss, Options::default()).unwrap());
}

#[test]
fn sphere_torus_components_and_degeneracies_are_redundantly_verified() {
    // Torus R = 3, r = 1 and a sphere of radius sqrt(5.2) about the torus
    // center: the meridian roots give the exact circles of radius 2.2 at
    // z = +-0.6. The sphere radius and the tube implicit are both re-checked.
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let sphere = crate::analytic::sphere(5.2_f64.sqrt()).unwrap();
    let report = intersect_sphere_torus(&sphere, &torus, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let mut heights = Vec::new();
    for component in &report.components {
        let SphereTorusComponent::Circle {
            curve,
            center,
            radius,
            normal,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected an exact circle: {report:?}");
        };
        assert!((*radius - 2.2).abs() <= EXACT_TOLERANCE, "{radius}");
        assert!(
            (normal[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
            "{normal:?}"
        );
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        heights.push(center[2]);
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            sphere_center_residual(point, [0., 0., 0.], 5.2_f64.sqrt())
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            torus_implicit_residual(point, [0., 0., 0.], [0., 0., 1.], 3., 1.)
        });
    }
    heights.sort_by(f64::total_cmp);
    assert!((heights[0] + 0.6).abs() <= EXACT_TOLERANCE, "{heights:?}");
    assert!((heights[1] - 0.6).abs() <= EXACT_TOLERANCE, "{heights:?}");
    assert_reports_equal(
        &report,
        &intersect_sphere_torus(&sphere, &torus, Options::default()).unwrap(),
    );

    // Inner equator tangency (r = R - r_t) is a typed tangency region; just
    // clear of the band on the inside is a provable miss.
    let tangent = crate::analytic::sphere(2.).unwrap();
    assert_typed_unresolved(
        &intersect_sphere_torus(&tangent, &torus, Options::default()).unwrap(),
        UnresolvedReason::TangencyOrMultipleRoot,
    );
    let miss = crate::analytic::sphere(2. - 1e-9).unwrap();
    assert_empty_resolved(&intersect_sphere_torus(&miss, &torus, Options::default()).unwrap());
}
