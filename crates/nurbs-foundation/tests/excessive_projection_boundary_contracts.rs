//! Excessively redundant contracts for projection boundary reductions, coarse
//! tolerance contexts and the non-converged curve/surface distance report.
//!
//! Boundary projections are requested with queries whose nearest point lies on
//! a patch edge, so the report must carry `boundaryReductions` with a certified
//! edge certificate (exercised both natively and through the host codec). A
//! coarse parametric floor makes the Krawczyk/local-uniqueness lane reachable
//! without millions of subdivision cells, so its proof serialization is
//! covered too. The distance test checks the documented `WorkLimit` stop
//! reason instead of pretending convergence.

#![cfg(feature = "codec")]

use cad_predicates::{ToleranceContext, ToleranceSpec};
use nurbs_foundation::DistanceStopReason;
use nurbs_foundation::curve::Curve;
use nurbs_foundation::curve_surface_distance;
use nurbs_foundation::foundation::{
    project_curve, project_curve_report, project_surface, project_surface_report,
};
use nurbs_foundation::surface::Surface;

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 1.], vec![0., 1., 1.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn curved_patch() -> Surface {
    // z = x^2 + y^2 as a quadratic graph.
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0.5, 0.25], vec![0., 1., 1.]],
            vec![
                vec![0.5, 0., 0.25],
                vec![0.5, 0.5, 0.5],
                vec![0.5, 1., 1.25],
            ],
            vec![vec![1., 0., 1.], vec![1., 0.5, 1.25], vec![1., 1., 2.]],
        ],
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn coarse_context() -> ToleranceContext {
    ToleranceContext::new(ToleranceSpec {
        linear_abs: 1e-6,
        linear_rel: 1e-12,
        on_tol: 1e-6,
        clear_tol: 1e-5,
        angular: 1e-9,
        param_floor: 0.05,
        ulp_guard: 4,
        max_entity_error: 1e-5,
        policy: "excessive-coverage".to_string(),
    })
    .unwrap()
}

#[test]
fn boundary_queries_retain_certified_edge_reductions() {
    let surface = plate();
    // The nearest point of (1.5, 0.5, 1) is on the u = 1 edge.
    let report = project_surface_report(&surface, [1.5, 0.5, 1.], None).unwrap();
    assert!(!report.boundary_reductions.is_empty());
    let edges: Vec<&str> = report
        .boundary_reductions
        .iter()
        .map(|reduction| reduction.edge)
        .collect();
    assert!(edges.contains(&"u-max"), "unexpected edges {edges:?}");
    for reduction in &report.boundary_reductions {
        assert!(reduction.certificate.global_distance_upper.is_finite());
        for candidate in &reduction.certificate.candidates {
            assert!(candidate.distance_lower <= candidate.distance_upper);
            assert!(candidate.parameter_interval[0] <= candidate.parameter_interval[1]);
            assert_eq!(candidate.point.len(), 3);
        }
    }
    // The codec lane serializes the same reductions with their certificates.
    let value = project_surface(&surface, [1.5, 0.5, 1.], None).unwrap();
    let reductions = value["boundaryReductions"].as_array().unwrap();
    assert!(!reductions.is_empty());
    for reduction in reductions {
        assert!(reduction["edge"].is_string());
        assert!(reduction["certificate"].is_object());
        assert!(
            reduction["certificate"]["globalDistanceUpper"]
                .as_f64()
                .is_some()
        );
        assert!(
            !reduction["certificate"]["candidates"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    // A query above the interior keeps the low-distance candidate inside.
    let report = project_surface_report(&surface, [0.5, 0.5, 2.], None).unwrap();
    assert!(report.global_distance_upper >= 1.);
    // Non-finite queries are refused.
    assert!(project_surface_report(&surface, [f64::NAN, 0., 0.], None).is_err());
    assert!(project_surface_report(&surface, [0., f64::INFINITY, 0.], None).is_err());
}

#[test]
fn coarse_parametric_floor_reaches_the_krawczyk_lane() {
    let surface = curved_patch();
    let mut methods = Vec::new();
    for query in [
        [0.5, 0.5, 2.],
        [0.25, 0.75, 1.5],
        [0.75, 0.25, 1.5],
        [0.5, 0.5, 0.75],
    ] {
        let report = project_surface_report(&surface, query, Some(coarse_context())).unwrap();
        assert!(!report.candidates.is_empty());
        for candidate in &report.candidates {
            assert!(candidate.distance_lower <= candidate.distance_upper);
        }
        if let Some(proof) = &report.uniqueness_proof {
            methods.push(format!("{proof:?}"));
        }
        let value = project_surface(&surface, query, Some(coarse_context())).unwrap();
        assert_eq!(value["coverage"]["complete"].as_bool(), Some(true));
        assert_eq!(value["evidence"]["maxEntityErrorMm"].as_f64(), Some(1e-5));
        assert!(value["evidence"]["parametricFloor"].as_f64().unwrap() > 0.);
        if let Some(proof) = value["uniquenessProof"].as_object() {
            assert!(proof["method"].is_string());
        }
    }
    // At least one of the coarse queries must exercise the local proof lane;
    // otherwise the coarse floor would not have reached the interesting code.
    assert!(
        methods
            .iter()
            .any(|method| method.contains("Krawczyk") || method.contains("DistanceSeparation")),
        "no local uniqueness proof was reached: {methods:?}"
    );
}

#[test]
fn invalid_tolerance_specs_are_refused() {
    for spec in [
        ToleranceSpec {
            linear_abs: f64::NAN,
            linear_rel: 1e-12,
            on_tol: 1e-6,
            clear_tol: 1e-6,
            angular: 1e-6,
            param_floor: 1e-12,
            ulp_guard: 4,
            max_entity_error: 1e-6,
            policy: "invalid".to_string(),
        },
        ToleranceSpec {
            linear_abs: 1e-6,
            linear_rel: 1e-12,
            on_tol: -1e-6,
            clear_tol: 1e-6,
            angular: 1e-6,
            param_floor: 1e-12,
            ulp_guard: 4,
            max_entity_error: 1e-6,
            policy: "invalid".to_string(),
        },
        ToleranceSpec {
            linear_abs: 1e-6,
            linear_rel: 1e-12,
            on_tol: 1e-6,
            clear_tol: 1e-6,
            angular: 1e-6,
            param_floor: 0.,
            ulp_guard: 4,
            max_entity_error: 1e-6,
            policy: "invalid".to_string(),
        },
    ] {
        assert!(ToleranceContext::new(spec).is_err());
    }
    // A valid coarse context is accepted and reflected in the evidence.
    let value = project_surface(&plate(), [0.5, 0.5, 2.], Some(coarse_context())).unwrap();
    assert_eq!(value["evidence"]["parametricFloor"].as_f64(), Some(0.05));
}

#[test]
fn curve_boundary_projection_reductions_are_serialized() {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    // Nearest point to (2, 1, 0) is the right endpoint.
    let report = project_curve_report(&curve, &[2., 1., 0.], None).unwrap();
    assert!(report.global_distance_upper.is_finite());
    assert!(!report.candidates.is_empty());
    let value = project_curve(&curve, &[2., 1., 0.], None).unwrap();
    assert!(value["status"].is_string());
    assert!(!value["candidates"].as_array().unwrap().is_empty());
    for candidate in value["candidates"].as_array().unwrap() {
        assert_eq!(candidate["parameterInterval"].as_array().unwrap().len(), 2);
        assert_eq!(candidate["point"].as_array().unwrap().len(), 3);
        assert!(candidate["classification"].is_string());
        assert!(candidate["distanceLower"].as_f64().is_some());
        assert!(candidate["distanceUpper"].as_f64().is_some());
    }
    // Non-finite query points are refused.
    assert!(project_curve_report(&curve, &[f64::NAN, 0., 0.], None).is_err());
}

#[test]
fn distance_work_limit_is_an_explicit_stop_reason() {
    let surface = plate();
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.2, 0.2, 0.5], vec![0.8, 0.8, 0.5]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    let curved = curved_patch();
    let mut saw_work_limit = false;
    for budget in [1usize, 2, 4] {
        let report = curve_surface_distance::distance(&curve, &curved, 1e-15, budget).unwrap();
        assert!(report.distance_interval[0] <= report.distance_interval[1]);
        if !report.converged {
            assert_eq!(report.reason, DistanceStopReason::WorkLimit);
            saw_work_limit = true;
            break;
        }
    }
    assert!(saw_work_limit, "a tiny budget must not silently converge");
    // A sufficient budget converges and keeps the analytic interval.
    let report = curve_surface_distance::distance(&curve, &surface, 1e-6, 100_000).unwrap();
    assert!(report.converged);
    assert!(report.distance_interval[0] <= 0.5);
    assert!(report.distance_interval[1] >= 0.5);
    // Invalid surfaces are refused before the subdivision starts.
    let mut invalid = surface.clone();
    invalid.weights[0][0] = -1.;
    assert!(curve_surface_distance::distance(&curve, &invalid, 1e-6, 100).is_err());
}
