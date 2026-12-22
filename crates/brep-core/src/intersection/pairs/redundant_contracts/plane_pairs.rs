use super::*;

#[test]
fn plane_cone_components_and_degeneracies_are_redundantly_verified() {
    // Canonical frustum r 3 -> 1 over z 0..5: the side profile is
    // rho(z) = 3 - 0.4 z on 0 <= z <= 5.
    let cone = crate::analytic::frustum(3., 1., 5.).unwrap();
    let bottom = [0., 0., 0.];
    let axis = [0., 0., 1.];

    // Perpendicular plane at mid-height: the exact circle of the linearly
    // interpolated radius 2. The returned 3D curve is independently sampled
    // against both implicit equations and against the finite height.
    let perpendicular = plane_patch([-4., -4., 2.5], [8., 0., 0.], [0., 8., 0.]);
    let report = intersect_plane_cone(&perpendicular, &cone, Options::default()).unwrap();
    assert_resolved(&report, 1);
    let PlaneConeComponent::Circle {
        curve,
        center,
        radius,
        normal,
        full,
        max_sample_residual,
        ..
    } = &report.components[0]
    else {
        panic!("expected the perpendicular section circle: {report:?}");
    };
    assert!((*radius - 2.).abs() <= EXACT_TOLERANCE, "{radius}");
    assert!((center[2] - 2.5).abs() <= EXACT_TOLERANCE, "{center:?}");
    assert!(*full);
    assert!(
        normal[0].abs() + normal[1].abs() <= EXACT_TOLERANCE,
        "{normal:?}"
    );
    assert!(
        (normal[2].abs() - 1.).abs() <= EXACT_TOLERANCE,
        "{normal:?}"
    );
    assert!(
        *max_sample_residual <= IMPLICIT_TOLERANCE,
        "{max_sample_residual}"
    );
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        plane_residual(point, [-4., -4., 2.5], [0., 0., 1.])
    });
    assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
        cone_side_residual(point, bottom, axis, 3., -0.4)
    });
    for point in curve_samples(curve, 17) {
        let height = axial3(point, bottom, axis);
        assert!(
            (-EXACT_TOLERANCE..=5. + EXACT_TOLERANCE).contains(&height),
            "{point:?} height {height}"
        );
    }
    assert_reports_equal(
        &report,
        &intersect_plane_cone(&perpendicular, &cone, Options::default()).unwrap(),
    );

    // Plane through the axis: two exact straight rulings clipped by the
    // finite height; both are sampled on the plane and the cone profile.
    let through_axis = plane_patch([-5., 0., -2.], [10., 0., 0.], [0., 0., 9.]);
    let report = intersect_plane_cone(&through_axis, &cone, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let mut ruling_signs = Vec::new();
    for component in &report.components {
        let PlaneConeComponent::Line {
            curve,
            direction,
            contact,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected a through-axis ruling: {report:?}");
        };
        assert_eq!(*contact, Contact::Boundary);
        assert!(
            direction[1].abs() <= EXACT_TOLERANCE,
            "ruling leaves the plane: {direction:?}"
        );
        // Ruling slope magnitude equals the profile taper 0.4.
        assert!(
            (direction[0].abs() / direction[2].abs() - 0.4).abs() <= 1e-9,
            "{direction:?}"
        );
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            plane_residual(point, [-5., 0., -2.], [0., -1., 0.])
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            cone_side_residual(point, bottom, axis, 3., -0.4)
        });
        for point in curve_samples(curve, 17) {
            let height = axial3(point, bottom, axis);
            assert!(
                (-EXACT_TOLERANCE..=5. + EXACT_TOLERANCE).contains(&height),
                "{point:?} height {height}"
            );
        }
        ruling_signs.push(curve.control_points[0][0].signum());
    }
    ruling_signs.sort_by(f64::total_cmp);
    assert_eq!(ruling_signs, vec![-1., 1.]);
    assert_reports_equal(
        &report,
        &intersect_plane_cone(&through_axis, &cone, Options::default()).unwrap(),
    );

    // One isolated apex in world space has a complete parameter edge
    // on each side. Each such edge maps to the same model vertex.
    let apex_cone = crate::analytic::frustum(3., 0., 5.).unwrap();
    let apex_plane = plane_patch([-4., -4., 5.], [8., 0., 0.], [0., 8., 0.]);
    let apex_report = intersect_plane_cone(&apex_plane, &apex_cone, Options::default()).unwrap();
    assert!(apex_report.unresolved.is_empty());
    let [PlaneConeComponent::Point { point,cone_uv,multiplicity:2,.. }] = &apex_report.components[..]
    else {panic!("{apex_report:?}")};
    assert_eq!(cone_uv.len(),4);
    for lift in cone_uv {
        let s = &apex_cone.faces[lift.patch].surface;
        for uv in &lift.arcs[0].control_points {
            assert_eq!(s.evaluate(uv[0],uv[1]).unwrap().point,*point);
        }
    }
    let near = plane_patch([-4., -4., 5_f64.next_down()], [8., 0., 0.], [0., 8., 0.]);
    assert_typed_unresolved(
        &intersect_plane_cone(&near, &apex_cone, Options::default()).unwrap(),
        UnresolvedReason::TangencyOrMultipleRoot,
    );
    for height in [0., 5.] {
        let ring_plane = plane_patch([-4., -4., height], [8., 0., 0.], [0., 8., 0.]);
        assert_typed_unresolved(
            &intersect_plane_cone(&ring_plane, &cone, Options::default()).unwrap(),
            UnresolvedReason::CoincidentTrim,
        );
    }
    // A provable miss beyond the top ring is a clean resolved-empty report.
    let miss_plane = plane_patch([-4., -4., 6.], [8., 0., 0.], [0., 8., 0.]);
    assert_empty_resolved(&intersect_plane_cone(&miss_plane, &cone, Options::default()).unwrap());

    // Non-conical operands are typed unsupported regions, never numerical
    // fallbacks; the planar operand slot is fixed as well.
    let sphere = crate::analytic::sphere(2.).unwrap();
    let cylinder = crate::analytic::cylinder(2., 5.).unwrap();
    for wrong in [&sphere, &cylinder] {
        assert_typed_unresolved(
            &intersect_plane_cone(&perpendicular, wrong, Options::default()).unwrap(),
            UnresolvedReason::UnsupportedSurface,
        );
    }
    assert_typed_unresolved(
        &intersect_plane_cone(&cone, &perpendicular, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
}

#[test]
fn plane_torus_components_and_degeneracies_are_redundantly_verified() {
    // Canonical ring torus R = 3, r = 1: the tube implicit is re-evaluated
    // independently on every sampled point below.
    let torus = crate::analytic::torus(3., 1.).unwrap();

    // Perpendicular section at axial height h = 0.4: the exact parallels of
    // radii R +- sqrt(r^2 - h^2) = 3 +- sqrt(0.84).
    let perpendicular = plane_patch([-5., -5., 0.4], [10., 0., 0.], [0., 10., 0.]);
    let report = intersect_plane_torus(&perpendicular, &torus, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let root = (1_f64 - 0.16).sqrt();
    let mut radii = Vec::new();
    for component in &report.components {
        let PlaneTorusComponent::Circle {
            curve,
            center,
            radius,
            full,
            max_sample_residual,
            ..
        } = component else { panic!("expected a circle") };
        assert!(*full);
        assert!((center[2] - 0.4).abs() <= EXACT_TOLERANCE, "{center:?}");
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        radii.push(*radius);
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            plane_residual(point, [-5., -5., 0.4], [0., 0., 1.])
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            torus_implicit_residual(point, [0., 0., 0.], [0., 0., 1.], 3., 1.)
        });
    }
    radii.sort_by(f64::total_cmp);
    assert!(
        (radii[0] - (3. - root)).abs() <= EXACT_TOLERANCE,
        "{radii:?}"
    );
    assert!(
        (radii[1] - (3. + root)).abs() <= EXACT_TOLERANCE,
        "{radii:?}"
    );
    assert_reports_equal(
        &report,
        &intersect_plane_torus(&perpendicular, &torus, Options::default()).unwrap(),
    );

    // Through-axis section: the exact meridian circles of radius r centered
    // at +-R along the in-plane line.
    let through_axis = plane_patch([-5., 0., -5.], [10., 0., 0.], [0., 0., 10.]);
    let report = intersect_plane_torus(&through_axis, &torus, Options::default()).unwrap();
    assert_resolved(&report, 2);
    let mut centers = Vec::new();
    for component in &report.components {
        let PlaneTorusComponent::Circle {
            curve,
            center,
            radius,
            max_sample_residual,
            ..
        } = component else { panic!("expected a circle") };
        assert!((*radius - 1.).abs() <= EXACT_TOLERANCE, "{radius}");
        assert!(
            center[1].abs() <= EXACT_TOLERANCE && center[2].abs() <= EXACT_TOLERANCE,
            "{center:?}"
        );
        assert!(
            *max_sample_residual <= IMPLICIT_TOLERANCE,
            "{max_sample_residual}"
        );
        centers.push(center[0]);
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            plane_residual(point, [-5., 0., -5.], [0., -1., 0.])
        });
        assert_curve_implicit(curve, IMPLICIT_TOLERANCE, |point| {
            torus_implicit_residual(point, [0., 0., 0.], [0., 0., 1.], 3., 1.)
        });
    }
    centers.sort_by(f64::total_cmp);
    assert!((centers[0] + 3.).abs() <= EXACT_TOLERANCE, "{centers:?}");
    assert!((centers[1] - 3.).abs() <= EXACT_TOLERANCE, "{centers:?}");
    assert_reports_equal(
        &report,
        &intersect_plane_torus(&through_axis, &torus, Options::default()).unwrap(),
    );

    // Exact tangency gives one double parallel. A near touch still
    // requires a proof on the actual control nets.
    let at = |height: f64| plane_patch([-5., -5., height], [10., 0., 0.], [0., 10., 0.]);
    let r=intersect_plane_torus(&at(1.),&torus,Options::default()).unwrap();
    let [PlaneTorusComponent::Circle{center,radius,contact,torus_uv,..}]=&r.components[..]else{panic!("{r:?}")};
    assert_eq!(*center,[0.,0.,1.]);
    assert_eq!(*radius,3.);
    assert_eq!(*contact,Contact::Tangent{multiplicity:2});
    assert_eq!(torus_uv.len(),8);
    assert!(r.unresolved.is_empty());
    assert_typed_unresolved(
        &intersect_plane_torus(&at(1. - 3e-14), &torus, Options::default()).unwrap(),
        UnresolvedReason::TangencyOrMultipleRoot,
    );
    assert_empty_resolved(&intersect_plane_torus(&at(2.), &torus, Options::default()).unwrap());
    let diagonal = std::f64::consts::FRAC_1_SQRT_2;
    let oblique = plane_patch(
        [-5., -5. * diagonal, -5. * diagonal],
        [10., 0., 0.],
        [0., 10. * diagonal, 10. * diagonal],
    );
    // Through the center at 45 degrees R s > r, so the section is two closed
    // quartics; every piece is checked against the independent implicits.
    let report = intersect_plane_torus(&oblique, &torus, Options::default()).unwrap();
    assert_resolved(&report, 2);
    for component in &report.components {
        let PlaneTorusComponent::Traced {
            pieces, complete, ..
        } = component
        else {
            panic!("expected a traced loop")
        };
        assert!(*complete);
        for piece in pieces {
            assert_curve_implicit(piece, 1e-6, |point| {
                plane_residual(point, [0., 0., 0.], [0., -diagonal, diagonal])
            });
            assert_curve_implicit(piece, 1e-6, |point| {
                torus_implicit_residual(point, [0., 0., 0.], [0., 0., 1.], 3., 1.)
            });
        }
    }
    let cylinder = crate::analytic::cylinder(1., 2.).unwrap();
    assert_typed_unresolved(
        &intersect_plane_torus(&cylinder, &torus, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
}
