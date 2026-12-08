//! Excessively redundant contracts for the intersect crate's curve/plane
//! query: transverse crossings, parallel misses, coplanar boundary contacts,
//! certified tangencies and explicit unresolved bands.
//!
//! The query must freeze the analytic/affine matrix and never turn an
//! uncertified tangency into an empty complete report.

use nurbs_core::curve::Curve;
use nurbs_intersect::{
    Contact, Coverage, CurvePlaneComponent, Options, Plane, UnresolvedReason, curve_plane,
};

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plane_z0() -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset: 0.,
    }
}

fn options() -> Options {
    Options::default()
}

#[test]
fn crossings_misses_and_coplanar_contacts() {
    // Transverse crossing at t = 0.5.
    let crossing = line3([0., 0., -1.], [0., 0., 1.]);
    let report = curve_plane(&crossing, plane_z0(), options()).unwrap();
    assert!(matches!(
        report.coverage,
        Coverage::Complete | Coverage::NumericallyResolved
    ));
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        CurvePlaneComponent::Point(point) => {
            assert!(matches!(
                point.contact,
                Contact::Transverse | Contact::Boundary
            ));
            assert!(point.plane_residual.abs() <= 1e-9);
            assert!(point.parameter >= 0. && point.parameter <= 1.);
        }
        CurvePlaneComponent::Overlap { .. } => panic!("crossing line cannot overlap the plane"),
    }
    assert!(report.unresolved.is_empty());
    // A parallel line misses completely.
    let parallel = line3([0., 0., 1.], [1., 0., 1.]);
    let report = curve_plane(&parallel, plane_z0(), options()).unwrap();
    assert!(matches!(
        report.coverage,
        Coverage::Complete | Coverage::NumericallyResolved
    ));
    assert!(report.components.is_empty());
    // A coplanar line keeps an explicit boundary contact, never a false miss.
    let coplanar = line3([0., 0., 0.], [1., 0., 0.]);
    let report = curve_plane(&coplanar, plane_z0(), options()).unwrap();
    assert!(!report.components.is_empty());
    for component in &report.components {
        let CurvePlaneComponent::Point(point) = component else {
            continue;
        };
        assert!(matches!(
            point.contact,
            Contact::Boundary | Contact::Tangent { .. } | Contact::Transverse
        ));
    }
}

#[test]
fn tangencies_stay_explicit_or_certified() {
    // Quadratic z = t^2 touches z = 0 at t = 0 with multiplicity two.
    let parabola = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![1., 0., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    parabola.validate().unwrap();
    let report = curve_plane(&parabola, plane_z0(), options()).unwrap();
    if report.components.is_empty() {
        assert!(
            report
                .unresolved
                .iter()
                .any(|unresolved| unresolved.reason == UnresolvedReason::TangencyOrMultipleRoot),
            "empty report must retain the tangency band: {report:?}"
        );
        assert_eq!(report.coverage, Coverage::Incomplete);
    } else {
        for component in &report.components {
            let CurvePlaneComponent::Point(point) = component else {
                continue;
            };
            assert!(matches!(
                point.contact,
                Contact::Tangent { multiplicity: 2 } | Contact::Boundary
            ));
            assert!(point.parameter.abs() <= 1e-9);
        }
    }
    // A rational quarter arc from (0,0,0) through (0.5,?,0.5) back to (0,0,1)
    // crosses the plane once away from its endpoint tangency.
    let arc = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 1.], vec![0., 0., 2.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    arc.validate().unwrap();
    let report = curve_plane(&arc, plane_z0(), options()).unwrap();
    assert!(
        report.coverage != Coverage::Complete
            || !report.components.is_empty()
            || !report.unresolved.is_empty()
    );
    // Invalid requests keep typed errors.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_plane(&planar, plane_z0(), options()).is_err());
    let mut invalid = options();
    invalid.max_boxes = 0;
    assert!(
        curve_plane(&crossing_curve(), plane_z0(), invalid).is_err()
            || curve_plane(&crossing_curve(), plane_z0(), invalid)
                .unwrap()
                .unresolved
                .iter()
                .any(|unresolved| unresolved.reason == UnresolvedReason::BudgetExceeded)
    );
}

fn crossing_curve() -> Curve {
    line3([0., 0., -1.], [0., 0., 1.])
}
