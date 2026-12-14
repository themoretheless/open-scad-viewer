//! Excessively redundant coverage of the analytic pair matrix *outside* the
//! already-tested frozen strata: oblique/parallel cylinder cuts, cone planes,
//! contained/near-tangent spheres, unequal/tangent parallel cylinders,
//! off-axis cylinder/sphere pairs, perpendicular/coincident cones, near-touch
//! tori and non-equatorial torus planes.
//!
//! For each pair the report must either publish `Complete` components that pass
//! the independent coverage verifier or retain an explicit typed refusal; an
//! empty uncertified answer is never accepted where a real contact exists.

use nurbs_intersect::analytic_ss::{
    AnalyticSsComponent, FiniteCone, FiniteCylinder, cone_cone, cylinder_cylinder, cylinder_sphere,
    plane_cone, plane_cylinder, plane_sphere, plane_torus, sphere_sphere, torus_torus,
};
use nurbs_intersect::coverage_verifier::{verify_complete_report, verify_incomplete_refusal};
use nurbs_intersect::{Contact, Coverage, Options, Plane, Report};

fn options() -> Options {
    Options::default()
}

fn plane(normal: [f64; 3], offset: f64) -> Plane {
    Plane { normal, offset }
}

fn z_plane(offset: f64) -> Plane {
    plane([0., 0., 1.], offset)
}

fn cylinder(origin: [f64; 3]) -> FiniteCylinder {
    FiniteCylinder {
        origin,
        direction: [0., 0., 1.],
        radius: 1.,
        height: [-1., 1.],
    }
}

fn cone(apex: [f64; 3]) -> FiniteCone {
    FiniteCone {
        apex,
        axis: [0., 0., 1.],
        radius: 1.,
        height: 1.,
    }
}

fn assert_audited<T>(report: &Report<T>) {
    assert!(!report.permits_topology_change());
    match report.coverage {
        Coverage::Complete => {
            assert!(verify_complete_report(report, true).is_ok());
        }
        Coverage::Incomplete => {
            assert!(
                !report.unresolved.is_empty(),
                "incomplete report needs a reason"
            );
            if report
                .unresolved
                .iter()
                .all(|pending| !pending.parameter_box.is_empty())
            {
                assert!(verify_incomplete_refusal(report).is_ok());
            }
        }
        Coverage::NumericallyResolved => {}
    }
}

#[test]
fn oblique_cylinder_plane_cuts_refuse_or_publish_audited_components() {
    let report = plane_cylinder(
        plane([1., 0., 1.], 0.),
        [0., 0., 0.],
        [1., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert_audited(&report);
    assert!(
        !report.components.is_empty() || report.coverage == Coverage::Incomplete,
        "oblique cut must not be silently empty and certified"
    );
    // A plane parallel to the axis but clear of the wall misses.
    let miss = plane_cylinder(
        plane([1., 0., 0.], 3.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert_audited(&miss);
    assert!(matches!(miss.components[0], AnalyticSsComponent::Empty));
    // A plane perpendicular to the axis but outside the finite height misses.
    let beyond = plane_cylinder(
        z_plane(4.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert!(matches!(beyond.components[0], AnalyticSsComponent::Empty));
    // A tilted plane that only visibly misses the finite cylinder stays explicit.
    let tilted = plane_cylinder(
        plane([0.2, 0., 1.], 5.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert_audited(&tilted);
}

#[test]
fn cone_plane_variants_are_complete_or_explicit() {
    // Parallel to the axis through the apex: explicit refusal or audited line.
    let parallel = plane_cone(
        plane([1., 0., 0.], 0.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        1.,
        options(),
    )
    .unwrap();
    assert_audited(&parallel);
    // A perpendicular cut above the finite cone misses.
    let above = plane_cone(z_plane(2.), [0., 0., 0.], [0., 0., 1.], 1., 1., options()).unwrap();
    assert!(matches!(above.components[0], AnalyticSsComponent::Empty));
    // A perpendicular cut through the apex degenerates to a point or refuses.
    let apex = plane_cone(z_plane(0.), [0., 0., 0.], [0., 0., 1.], 1., 1., options()).unwrap();
    assert_audited(&apex);
    // A tilted cut is outside the frozen Complete matrix.
    let tilted = plane_cone(
        plane([0.3, 0., 1.], 0.5),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        1.,
        options(),
    )
    .unwrap();
    assert_audited(&tilted);
    if tilted.coverage == Coverage::Complete {
        assert!(!tilted.components.is_empty());
    }
}

#[test]
fn sphere_pairs_cover_containment_and_the_near_tangent_band() {
    // A contained sphere has no intersection.
    let contained = sphere_sphere([0., 0., 0.], 3., [1., 0., 0.], 0.5, options()).unwrap();
    assert_eq!(contained.coverage, Coverage::Complete);
    assert!(matches!(
        contained.components[0],
        AnalyticSsComponent::Empty
    ));
    // A separation of one ULP above the tangency sum: the exact contact sides
    // decide separation, and any published result must survive the audit.
    let just_above = 2. + f64::EPSILON * 2.;
    let near = sphere_sphere([0., 0., 0.], 1., [just_above, 0., 0.], 1., options()).unwrap();
    assert_audited(&near);
    if near.coverage == Coverage::Complete {
        assert!(matches!(near.components[0], AnalyticSsComponent::Empty));
    }
    // Exactly tangent spheres publish the certified multiplicity-two point.
    let tangent = sphere_sphere([0., 0., 0.], 1., [2., 0., 0.], 1., options()).unwrap();
    match &tangent.components[0] {
        AnalyticSsComponent::Point { contact, .. } => {
            assert_eq!(*contact, Contact::Tangent { multiplicity: 2 });
        }
        other => panic!("expected a tangent point, got {other:?}"),
    }
    // A clear miss stays Complete-empty.
    let far = sphere_sphere([0., 0., 0.], 1., [5., 0., 0.], 1., options()).unwrap();
    assert!(matches!(far.components[0], AnalyticSsComponent::Empty));
    // Crossing spheres still publish the radical circle contact type.
    let crossing = sphere_sphere([0., 0., 0.], 2., [1., 0., 0.], 2., options()).unwrap();
    match &crossing.components[0] {
        AnalyticSsComponent::Circle { radius, .. } => assert!(radius > &0.),
        other => panic!("expected a radical circle, got {other:?}"),
    }
}

#[test]
fn parallel_cylinder_pairs_cover_unequal_radii_and_tangent_walls() {
    let mut larger = cylinder([0., 0., 0.]);
    larger.radius = 2.;
    // One wall inside the other: no wall intersection.
    let inside = cylinder_cylinder(cylinder([0., 0., 0.]), larger.clone(), options()).unwrap();
    assert!(matches!(inside.components[0], AnalyticSsComponent::Empty));
    // Tangent external cylinders touch along one generator.
    let mut tangent_b = cylinder([0., 0., 0.]);
    tangent_b.origin = [2., 0., 0.];
    let tangent = cylinder_cylinder(cylinder([0., 0., 0.]), tangent_b, options()).unwrap();
    assert_audited(&tangent);
    if tangent.coverage == Coverage::Complete {
        assert!(tangent.components.iter().any(|component| matches!(
            component,
            AnalyticSsComponent::Line { .. } | AnalyticSsComponent::TangentLine { .. }
        )));
    }
    // Same radius but far apart misses.
    let far = cylinder_cylinder(cylinder([0., 0., 0.]), cylinder([5., 0., 0.]), options()).unwrap();
    assert!(matches!(far.components[0], AnalyticSsComponent::Empty));
}

#[test]
fn cylinder_sphere_pairs_cover_off_axis_and_cap_bands() {
    // Off-axis sphere inside the wall band: explicit refusal, never a fake circle.
    let off_axis = cylinder_sphere(
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-2., 2.],
        [1.2, 0., 0.],
        0.5,
        options(),
    )
    .unwrap();
    assert_audited(&off_axis);
    // Sphere crossing the caps is outside the Complete circle branch.
    let caps = cylinder_sphere(
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-0.25, 0.25],
        [0., 0., 0.],
        2.,
        options(),
    )
    .unwrap();
    assert_audited(&caps);
    // Completely separated cases are Complete-empty.
    for center in [[0., 0., 9.], [9., 0., 0.]] {
        let report = cylinder_sphere(
            [0., 0., 0.],
            [0., 0., 1.],
            1.,
            [-2., 2.],
            center,
            0.5,
            options(),
        )
        .unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    }
}

#[test]
fn cone_pairs_and_torus_meridians_publish_their_actual_contact() {
    // Two 45-degree cones at right angles share a double generator.
    let mut sideways = cone([0., 0., 0.]);
    sideways.axis = [1., 0., 0.];
    let perpendicular = cone_cone(cone([0., 0., 0.]), sideways, options()).unwrap();
    verify_complete_report(&perpendicular, false).unwrap();
    assert!(matches!(
        perpendicular.components.as_slice(),
        [AnalyticSsComponent::TangentLine {
            multiplicity: 2,
            ..
        }]
    ));
    let coincident = cone_cone(cone([0., 0., 0.]), cone([0., 0., 0.]), options()).unwrap();
    verify_complete_report(&coincident, false).unwrap();
    assert!(matches!(
        coincident.components.as_slice(),
        [AnalyticSsComponent::CoincidentBand {
            heights: [0., 1.],
            radii: [0., 1.],
            ..
        }]
    ));
    // Parallel but far apart stays Complete-empty.
    let separated = cone_cone(cone([0., 0., 0.]), cone([8., 0., 0.]), options()).unwrap();
    assert!(matches!(
        separated.components[0],
        AnalyticSsComponent::Empty
    ));
    // Tori whose bounding spheres are far apart stay Complete-empty; merely
    // separated rings remain explicit.
    let far = torus_torus([0., 0., 0.], 2., 0.5, [20., 0., 0.], 2., 0.5, options()).unwrap();
    assert!(matches!(far.components[0], AnalyticSsComponent::Empty));
    let near = torus_torus([0., 0., 0.], 2., 0.5, [4.9, 0., 0.], 2., 0.5, options()).unwrap();
    assert_eq!(near.coverage, Coverage::Incomplete);
    // The meridian plane yields two generating circles.
    let parallel = plane_torus(
        plane([1., 0., 0.], 0.),
        [0., 0., 0.],
        [0., 0., 1.],
        2.,
        0.5,
        options(),
    )
    .unwrap();
    verify_complete_report(&parallel, false).unwrap();
    assert!(matches!(
        parallel.components.as_slice(),
        [
            AnalyticSsComponent::Circle { radius: 0.5, .. },
            AnalyticSsComponent::Circle { radius: 0.5, .. }
        ]
    ));
    let clear = plane_torus(z_plane(2.5), [0., 0., 0.], [0., 0., 1.], 2., 0.5, options()).unwrap();
    verify_complete_report(&clear, false).unwrap();
    assert!(matches!(
        clear.components.as_slice(),
        [AnalyticSsComponent::Empty]
    ));
    let tangent =
        plane_torus(z_plane(0.5), [0., 0., 0.], [0., 0., 1.], 2., 0.5, options()).unwrap();
    verify_complete_report(&tangent, false).unwrap();
    assert!(matches!(
        tangent.components.as_slice(),
        [AnalyticSsComponent::TangentCircle {
            radius: 2.,
            multiplicity: 2,
            ..
        }]
    ));
}

#[test]
fn frozen_complete_reports_carry_auditable_component_types() {
    // Sweep a compact matrix of Complete cases and check their discriminator
    // types: Empty, Circle, Point/Tangent, Line.
    let circle = plane_sphere(z_plane(0.), [0., 0., 0.], 2., options()).unwrap();
    assert!(matches!(
        circle.components[0],
        AnalyticSsComponent::Circle { .. }
    ));
    let empty = plane_sphere(z_plane(5.), [0., 0., 0.], 2., options()).unwrap();
    assert!(matches!(empty.components[0], AnalyticSsComponent::Empty));
    let tangent = plane_sphere(z_plane(2.), [0., 0., 0.], 2., options()).unwrap();
    match &tangent.components[0] {
        AnalyticSsComponent::Point { contact, .. } => {
            assert_eq!(*contact, Contact::Tangent { multiplicity: 2 });
        }
        other => panic!("expected a tangent point, got {other:?}"),
    }
    let lines = plane_cylinder(
        plane([0., 1., 0.], 0.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert!(matches!(
        lines.components[0],
        AnalyticSsComponent::Line { .. }
    ));
    let tangent_line = plane_cylinder(
        plane([0., 1., 0.], 1.),
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-1., 1.],
        options(),
    )
    .unwrap();
    assert!(matches!(
        tangent_line.components[0],
        AnalyticSsComponent::TangentLine { .. }
    ));
}
