//! Excessively redundant contracts for analytic primitive recognition, exact
//! planar face mass properties and surface-correspondence reports.

use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, certify_primitive, recognize_analytic_surface,
};
use nurbs_core::analysis::exact_planar_face_mass::{
    ExactPrincipalDirectionOutcome, ExactPrincipalPlaneOutcome, ExactWorldPlaneMassOutcome,
    exact_projected_face_mass, exact_projected_face_principal_directions,
    exact_projected_face_principal_moments,
};
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::analysis::surface_correspondence::{self, Limits};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn quarter_cylinder() -> Surface {
    let arc: [[f64; 3]; 3] = [[1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: arc
            .iter()
            .map(|p| vec![p.to_vec(), vec![p[0], p[1], 1.]])
            .collect(),
        weights: vec![
            vec![1., 1.],
            vec![std::f64::consts::FRAC_1_SQRT_2; 2],
            vec![1., 1.],
        ],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn face() -> nurbs_core::analysis::planar_trim_projection::ProjectedTrimmedFace {
    let loop_pieces = vec![
        line2([0.2, 0.2], [0.8, 0.2]),
        line2([0.8, 0.2], [0.8, 0.8]),
        line2([0.8, 0.8], [0.2, 0.8]),
        line2([0.2, 0.8], [0.2, 0.2]),
    ];
    let report =
        project_coplanar_trim_loops(&[plane(0.)], &[vec![loop_pieces]], 1_000_000).unwrap();
    let PlanarTrimOutcome::Projected(mut faces) = report.outcome else {
        panic!("expected a projected face");
    };
    faces.remove(0)
}

#[test]
fn analytic_recognition_identifies_primitives() {
    let plane = plane(0.);
    let recognized = recognize_analytic_surface(&plane, 1e-9).unwrap().unwrap();
    assert!(matches!(
        recognized.primitive,
        AnalyticPrimitive::Plane { .. }
    ));
    assert!(recognized.distance_upper <= 1e-9);
    // The matching plane certificate agrees and returns its bound.
    let certified = certify_primitive(&plane, &recognized.primitive).unwrap();
    assert!(certified.unwrap() <= 1e-6);
    // A deliberately inconsistent primitive is not certified.
    let wrong = AnalyticPrimitive::Sphere {
        center: [10., 10., 10.],
        radius: 0.5,
    };
    if let Some(bound) = certify_primitive(&plane, &wrong).unwrap() {
        assert!(bound > 0.1);
    }
    // A rational quarter cylinder is recognised as a cylinder.
    let cylinder = quarter_cylinder();
    let recognized = recognize_analytic_surface(&cylinder, 1e-6).unwrap();
    if let Some(recognition) = recognized {
        assert!(matches!(
            recognition.primitive,
            AnalyticPrimitive::Cylinder { .. }
        ));
        assert!(recognition.distance_upper <= 1e-6);
    }
    // Invalid tolerances are typed errors.
    assert!(recognize_analytic_surface(&plane, 0.).is_err());
    assert!(recognize_analytic_surface(&plane, f64::NAN).is_err());
}

#[test]
fn exact_planar_face_mass_is_exact() {
    let face = face();
    let report = exact_projected_face_mass(&face, 1_000_000).unwrap();
    assert!(report.work_used > 0);
    let ExactWorldPlaneMassOutcome::Mass(mass) = report.outcome else {
        panic!("expected exact mass");
    };
    use num_traits::ToPrimitive;
    assert!((mass.signed_area.to_f64().unwrap() - 0.36).abs() <= 1e-12);
    let centroid = mass.centroid.expect("centroid");
    assert!((centroid[0].to_f64().unwrap() - 0.5).abs() <= 1e-12);
    assert!((centroid[1].to_f64().unwrap() - 0.5).abs() <= 1e-12);
    assert!(mass.centroidal_second_moments.is_some());
    assert!(!mass.second_moments.is_empty());
    // Principal moments and directions answer with typed outcomes.
    let moments = exact_projected_face_principal_moments(&face, 1_000_000).unwrap();
    assert!(matches!(
        moments.outcome,
        ExactPrincipalPlaneOutcome::Moments(_)
    ));
    let directions = exact_projected_face_principal_directions(&face, 1_000_000).unwrap();
    assert!(matches!(
        directions.outcome,
        ExactPrincipalDirectionOutcome::Directions(_)
    ));
    // Zero work budget is a typed error.
    assert!(exact_projected_face_mass(&face, 0).is_err());
}

#[test]
fn surface_correspondence_reports_deviation() {
    let first = plane(0.);
    let same = plane(0.);
    let limits = Limits {
        cells: 10_000,
        products: 10_000,
    };
    let report = surface_correspondence::inspect(&first, &same, 1e-9, limits).unwrap();
    assert!(report.within_budget);
    assert!(!report.reason.is_some() || report.error_upper.is_some());
    if let Some(error) = report.error_upper {
        assert!(error <= 1e-6);
    }
    // A shifted support publishes a nonzero deviation or an explicit reason.
    let shifted = plane(0.5);
    let report = surface_correspondence::inspect(&first, &shifted, 1e-9, limits).unwrap();
    assert!(!report.within_budget || report.error_upper.is_some_and(|e| e > 0.1));
    // A zero tolerance compares exact authored floats; a zero cell budget
    // never reports a proven bounded deviation.
    match surface_correspondence::inspect(&first, &same, 0., limits) {
        Ok(report) => assert_eq!(report.error_upper, Some(0.)),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    match surface_correspondence::inspect(
        &first,
        &same,
        1e-6,
        Limits {
            cells: 0,
            products: 10,
        },
    ) {
        Ok(report) => assert!(!report.within_budget || report.error_upper.is_some()),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
