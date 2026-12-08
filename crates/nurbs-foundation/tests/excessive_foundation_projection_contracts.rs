//! Excessively redundant contracts for the foundation projection and clearance
//! certificates.
//!
//! Curve projection is checked against closed-form geometry (lines, polyline
//! corners, a full rational circle), surface projection against affine planes
//! and a genuinely curved bicubic graph, and clearance against the exact
//! distance of parallel/crossing lines. In every case the reported certificate
//! is re-derived independently: the enclosure must contain a densely sampled
//! true minimizer, the winner/upper bounds must never undercut the true
//! distance, boundary reductions must exist, and every projection status must
//! stay consistent with the candidate list it publishes.
//!
//! Refusal paths cover dimension mismatches, non-finite inputs, invalid
//! geometry, threshold/budget exhaustion and initial-cover budget errors.

use nurbs_foundation::curve::Curve;
use nurbs_foundation::distance::curve_distance::{ClearanceStatus, prove_clearance};
use nurbs_foundation::distance::homogeneous_net::{restrict_net, surface_net};
use nurbs_foundation::foundation::{
    ProjectionStatus, SurfaceCandidateClassification, SurfaceProjectionProof, conics,
    project_curve_report, project_surface_report,
};
use nurbs_foundation::surface::Surface;

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual}"
    );
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn line_curve(start: [f64; 3], end: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![start.to_vec(), end.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn polyline(points: Vec<Vec<f64>>) -> Curve {
    let curve = Curve::from_polyline(points).unwrap();
    curve.validate().unwrap();
    curve
}

fn bezier_patch(controls: Vec<Vec<[f64; 3]>>) -> Surface {
    let degree_u = controls.len() - 1;
    let degree_v = controls[0].len() - 1;
    let knots = |degree: usize| {
        let mut knots = vec![0.; degree + 1];
        knots.extend(std::iter::repeat(1.).take(degree + 1));
        knots
    };
    let surface = Surface {
        degree_u,
        degree_v,
        knots_u: knots(degree_u),
        knots_v: knots(degree_v),
        control_points: controls
            .iter()
            .map(|row| row.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; degree_v + 1]; degree_u + 1],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane_patch() -> Surface {
    bezier_patch(vec![
        vec![[0., 0., 0.], [0., 1., 0.]],
        vec![[1., 0., 0.], [1., 1., 0.]],
    ])
}

/// Bicubic single-span patch with the graph z = x^2 - y^2 over [0, 1]^2.
fn cubic_graph_patch() -> Surface {
    bezier_patch(
        (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| {
                        let x = i as f64 / 3.;
                        let y = j as f64 / 3.;
                        [x, y, x * x - y * y]
                    })
                    .collect()
            })
            .collect(),
    )
}

/// Dense sampled lower bound of the true distance to the surface.
fn sampled_surface_distance(surface: &Surface, point: [f64; 3]) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..=64 {
        for j in 0..=64 {
            let u = i as f64 / 64.;
            let v = j as f64 / 64.;
            let evaluated = surface.evaluate(u, v).unwrap().point;
            best = best.min(distance(&evaluated, &point));
        }
    }
    best
}

#[test]
fn curve_projection_of_a_line_is_unique_and_strictly_separated() {
    let curve = line_curve([0., 0., 0.], [2., 0., 0.]);
    let report = project_curve_report(&curve, &[1., 1., 0.], None).unwrap();
    assert_eq!(report.status, ProjectionStatus::Unique);
    assert!(!report.stationary_continuum);
    assert!(
        !report.candidates.is_empty(),
        "a unique winner must be published"
    );
    let winner = report.winner_index.expect("unique report needs a winner");
    let candidate = &report.candidates[winner];
    assert_close(candidate.point[0], 1., 1e-12, "projection point x");
    assert_close(candidate.point[1], 0., 1e-12, "projection point y");
    assert_close(candidate.distance_upper, 1., 1e-12, "projection distance");
    assert!(candidate.distance_lower <= 1. + 1e-12);
    assert!(
        candidate.parameter_interval[0] <= 0.5 && 0.5 <= candidate.parameter_interval[1],
        "winner interval must contain t=0.5"
    );
    assert!(report.global_distance_upper >= 1. - 1e-12);
    assert!(report.global_distance_upper <= 1. + 1e-12);
    // The unique winner is separated from every other candidate by its upper
    // bound against their lower bounds.
    for (index, other) in report.candidates.iter().enumerate() {
        if index == winner {
            continue;
        }
        assert!(
            candidate.distance_upper < other.distance_lower,
            "winner not separated from candidate {index}"
        );
    }
    // The reported tolerance context is the default one.
    assert_eq!(report.tolerance.entity_error_bounds().maximum_mm, 1e-6);
}

#[test]
fn curve_projection_of_a_curve_point_and_polyline_corner_behaviour() {
    // A point already on the curve projects to distance zero at its own end.
    let curve = line_curve([0., 0., 0.], [2., 0., 0.]);
    let report = project_curve_report(&curve, &[0., 0., 0.], None).unwrap();
    assert_eq!(report.status, ProjectionStatus::Unique);
    let best = report
        .candidates
        .iter()
        .map(|candidate| candidate.distance_upper)
        .fold(f64::INFINITY, f64::min);
    assert!(best <= 1e-15);
    assert!(report.global_distance_upper <= 1e-15);

    // A symmetric V-corner has two equally close projections: the certificate
    // must publish both and refuse to name a single winner.
    let corner = polyline(vec![vec![0., 0., 0.], vec![1., 1., 0.], vec![2., 0., 0.]]);
    let report = project_curve_report(&corner, &[1., 2., 0.], None).unwrap();
    assert!(!report.stationary_continuum);
    assert_ne!(report.status, ProjectionStatus::Unique);
    assert!(report.candidates.len() >= 2);
    assert!(report.winner_index.is_none());
    let minimum = report
        .candidates
        .iter()
        .map(|candidate| candidate.distance_upper)
        .fold(f64::INFINITY, f64::min);
    assert_close(minimum, 1., 1e-12, "corner projection distance");
    // Symmetric candidates stay within the same distance band.
    for candidate in &report.candidates {
        assert!(candidate.distance_upper >= minimum - 1e-12);
    }
}

#[test]
fn curve_projection_of_a_circle_above_its_centre_is_a_continuum() {
    let circle = conics::circle([0., 0., 0.], [0., 0., 1.], 2.).unwrap();
    circle.validate().unwrap();
    let report = project_curve_report(&circle, &[0., 0., 0.], None).unwrap();
    // Every circle point is at the same distance from the centre: either the
    // stationary continuum flag or a non-unique status must communicate it.
    assert!(report.stationary_continuum || report.status != ProjectionStatus::Unique);
    for candidate in &report.candidates {
        assert!(candidate.distance_lower <= 2. + 1e-12);
        assert!(candidate.distance_upper >= 2. - 1e-12);
    }
    // A point on the circle projects to zero distance.
    let report = project_curve_report(&circle, &[2., 0., 0.], None).unwrap();
    let best = report
        .candidates
        .iter()
        .map(|candidate| candidate.distance_upper)
        .fold(f64::INFINITY, f64::min);
    assert!(best <= 1e-12);
}

#[test]
fn curve_projection_refuses_mismatched_and_invalid_inputs() {
    let curve = line_curve([0., 0., 0.], [2., 0., 0.]);
    assert!(project_curve_report(&curve, &[1., 1.], None).is_err());
    assert!(project_curve_report(&curve, &[1., 1., 0., 0.], None).is_err());
    assert!(project_curve_report(&curve, &[f64::NAN, 0., 0.], None).is_err());
    assert!(project_curve_report(&curve, &[0., 0., f64::INFINITY], None).is_err());
    let planar = polyline(vec![vec![0., 0.], vec![1., 1.]]);
    assert!(project_curve_report(&planar, &[0.5, 0.5, 0.], None).is_err());
    assert!(project_curve_report(&planar, &[0.5, 0.5], None).is_ok());
    let mut invalid = curve.clone();
    invalid.weights[0] = -1.;
    assert!(project_curve_report(&invalid, &[1., 1., 0.], None).is_err());
    // A custom tolerance context is retained for boundary reductions.
    let custom = cad_predicates::ToleranceContext::from_brep_tolerance_mm(0.01).unwrap();
    let report = project_curve_report(&curve, &[1., 1., 0.], Some(custom)).unwrap();
    assert!((report.tolerance.entity_error_bounds().maximum_mm - 0.1).abs() <= 1e-15);
}

#[test]
fn surface_projection_of_an_affine_plate_publishes_the_gram_proof() {
    let surface = plane_patch();
    let report = project_surface_report(&surface, [0.25, 0.75, 2.], None).unwrap();
    assert_eq!(report.status, ProjectionStatus::Unique);
    assert!(matches!(
        report.candidates[0].classification,
        SurfaceCandidateClassification::Affine
    ));
    match report.uniqueness_proof {
        Some(SurfaceProjectionProof::Affine {
            gram_determinant_lower,
        }) => assert!(gram_determinant_lower > 0.),
        other => panic!("expected the affine Gram proof, got {other:?}"),
    }
    assert_eq!(report.candidates.len(), 1);
    let candidate = &report.candidates[0];
    assert_close(candidate.point[0], 0.25, 1e-12, "surface projection x");
    assert_close(candidate.point[1], 0.75, 1e-12, "surface projection y");
    assert_close(candidate.point[2], 0., 1e-12, "surface projection z");
    assert_close(
        candidate.distance_upper,
        2.,
        1e-12,
        "surface projection distance",
    );
    assert!(candidate.distance_lower <= 2. + 1e-12);
    assert_close(
        report.global_distance_upper,
        2.,
        1e-12,
        "global distance upper",
    );
    // Every patch boundary is reduced to its certified curve projection.
    assert_eq!(report.boundary_reductions.len(), 4);
    for reduction in &report.boundary_reductions {
        assert!(!reduction.edge.is_empty());
        assert!(!reduction.certificate.candidates.is_empty());
        assert!(reduction.certificate.global_distance_upper.is_finite());
    }
    assert_eq!(report.tolerance.entity_error_bounds().maximum_mm, 1e-6);
}

#[test]
fn surface_projection_outside_the_affine_patch_stays_enclosed() {
    let surface = plane_patch();
    let point = [2., 2., 0.];
    let report = project_surface_report(&surface, point, None).unwrap();
    assert!(!report.candidates.is_empty());
    // The closest point of the unit square to (2, 2) is (1, 1) at sqrt(2).
    let truth = 2f64.sqrt();
    assert!(report.global_distance_upper >= truth - 1e-12);
    let best_lower = report
        .candidates
        .iter()
        .map(|candidate| candidate.distance_lower)
        .fold(f64::INFINITY, f64::min);
    assert!(best_lower <= truth + 1e-12);
    for candidate in &report.candidates {
        for coordinate in candidate.parameter_box {
            assert!(coordinate.is_finite());
        }
        assert!(candidate.distance_lower <= candidate.distance_upper);
        assert!(candidate.distance_lower >= 0.);
    }
    // Status is consistent with the published proof.
    match report.status {
        ProjectionStatus::Unique => assert!(report.uniqueness_proof.is_some()),
        ProjectionStatus::IsolatedCandidate => assert_eq!(report.candidates.len(), 1),
        _ => assert!(report.candidates.len() >= 1),
    }
    assert_eq!(report.boundary_reductions.len(), 4);

    // A far-away point is still enclosed without panicking.
    let report = project_surface_report(&surface, [1000., -1000., 1000.], None).unwrap();
    assert!(!report.candidates.is_empty());
    assert!(report.global_distance_upper.is_finite());
}

#[test]
fn curved_surface_projection_contains_the_dense_sampled_minimum() {
    let surface = cubic_graph_patch();
    for point in [[0.5, 0.5, 1.], [0.5, 0.5, -1.], [-0.25, 1.25, 0.5]] {
        let truth = sampled_surface_distance(&surface, point);
        let report = project_surface_report(&surface, point, None).unwrap();
        assert!(
            !report.candidates.is_empty(),
            "no candidate boxes for {point:?}"
        );
        assert!(report.global_distance_upper >= 0.);
        assert!(report.global_distance_upper.is_finite());
        let best_lower = report
            .candidates
            .iter()
            .map(|candidate| candidate.distance_lower)
            .fold(f64::INFINITY, f64::min);
        assert!(best_lower <= report.global_distance_upper);
        // A valid lower bound cannot exceed the dense sampled minimum (which
        // is itself an upper bound on the true minimum).
        assert!(
            best_lower <= truth + 1e-6,
            "lower bound {best_lower} misses sampled minimum {truth}"
        );
        for candidate in &report.candidates {
            // The published upper bound is exactly the distance to the
            // evaluated candidate point (outward rounded).
            let achieved = distance(&candidate.point, &point);
            assert!(
                (achieved - candidate.distance_upper).abs() <= 1e-9,
                "candidate upper {} is not the achieved distance {achieved}",
                candidate.distance_upper
            );
            assert!(candidate.parameter_box[0] <= candidate.parameter_box[1]);
            assert!(candidate.parameter_box[2] <= candidate.parameter_box[3]);
            assert!(candidate.distance_lower <= candidate.distance_upper);
            assert!(candidate.point.iter().all(|value| value.is_finite()));
        }
        assert_eq!(report.boundary_reductions.len(), 4);
        // The classification always names the strength of the published proof.
        match report.uniqueness_proof {
            Some(SurfaceProjectionProof::Affine { .. }) => {
                assert!(matches!(
                    report.candidates[0].classification,
                    SurfaceCandidateClassification::Affine
                ));
            }
            Some(_) => assert!(report.candidates.iter().all(|candidate| matches!(
                candidate.classification,
                SurfaceCandidateClassification::KrawczykOrSeparated
            ))),
            None => assert!(report.candidates.iter().all(|candidate| matches!(
                candidate.classification,
                SurfaceCandidateClassification::GlobalCandidateBox
            ))),
        }
    }
}

#[test]
fn surface_projection_refuses_invalid_inputs() {
    let surface = cubic_graph_patch();
    assert!(project_surface_report(&surface, [f64::NAN, 0., 0.], None).is_err());
    assert!(project_surface_report(&surface, [0., 0., f64::INFINITY], None).is_err());
    let mut invalid = surface.clone();
    invalid.weights[1][1] = -1.;
    assert!(project_surface_report(&invalid, [0., 0., 0.], None).is_err());
    let custom = cad_predicates::ToleranceContext::from_brep_tolerance_mm(0.05).unwrap();
    let report = project_surface_report(&surface, [0.5, 0.5, 1.], Some(custom)).unwrap();
    assert!((report.tolerance.entity_error_bounds().maximum_mm - 0.5).abs() <= 1e-15);
}

#[test]
fn clearance_proves_at_least_for_separated_parallel_lines() {
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    let report = prove_clearance(&first, &second, 1.5, 10_000).unwrap();
    assert_eq!(report.status, ClearanceStatus::AtLeast);
    assert!(report.unresolved_domain.is_none());
    assert!(report.cells >= 1);
    assert!(report.distance_bounds[0] <= report.distance_bounds[1]);
    assert!(report.distance_bounds[0] >= 1.5 - 1e-12);
    assert!(report.distance_bounds[1] >= 1.5);
    // The same separation is proven from the other side.
    let swapped = prove_clearance(&second, &first, 1.5, 10_000).unwrap();
    assert_eq!(swapped.status, ClearanceStatus::AtLeast);
    assert!(swapped.distance_bounds[0] >= 1.5 - 1e-12);
}

#[test]
fn clearance_finds_a_closer_pair_below_the_threshold() {
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    let report = prove_clearance(&first, &second, 2.5, 10_000).unwrap();
    assert_eq!(report.status, ClearanceStatus::Below);
    assert!(report.distance_bounds[1] < 2.5);
    assert!(report.distance_bounds[1] >= 2. - 1e-12);
    // Crossing lines are trivially below any positive threshold.
    let crossing = line_curve([0.5, -1., 0.], [0.5, 1., 0.]);
    let report = prove_clearance(&first, &crossing, 1., 10_000).unwrap();
    assert_eq!(report.status, ClearanceStatus::Below);
    assert!(report.distance_bounds[1] <= 1e-9);
}

#[test]
fn clearance_retains_an_explicit_unresolved_domain_on_budget_exhaustion() {
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    // Exactly the true separation: hull lower bounds stay just below the
    // threshold, so the finite cell budget must end in an explicit refusal.
    let report = prove_clearance(&first, &second, 2., 8).unwrap();
    assert_eq!(report.status, ClearanceStatus::Unresolved);
    let unresolved = report
        .unresolved_domain
        .expect("unresolved clearance keeps the original domain");
    assert_eq!(unresolved[0], first.domain());
    assert_eq!(unresolved[1], second.domain());
    assert!(report.cells >= 1);
    assert!(report.distance_bounds[1] < 2. + 1e-9);
}

#[test]
fn clearance_refuses_invalid_thresholds_dimensions_and_initial_covers() {
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    for required in [-1., f64::NAN, f64::INFINITY] {
        assert!(prove_clearance(&first, &second, required, 100).is_err());
    }
    for cells in [0usize, 100_001] {
        assert!(prove_clearance(&first, &second, 1., cells).is_err());
    }
    let planar = polyline(vec![vec![0., 0.], vec![1., 1.]]);
    assert!(prove_clearance(&planar, &second, 1., 100).is_err());
    // The initial span cover must fit into the cell budget.
    let wide = polyline(vec![
        vec![0., 0., 0.],
        vec![1., 1., 0.],
        vec![2., 0., 0.],
        vec![3., 1., 0.],
        vec![4., 0., 0.],
    ]);
    let error = prove_clearance(&wide, &wide, 1., 1).unwrap_err();
    assert_eq!(error.code, "NURBS_RESOURCE_LIMIT");
    // Across full multi-span covers the proof still terminates.
    let report = prove_clearance(&wide, &wide, 0.5, 10_000).unwrap();
    assert!(matches!(
        report.status,
        ClearanceStatus::AtLeast | ClearanceStatus::Below | ClearanceStatus::Unresolved
    ));
}

#[test]
fn homogeneous_net_restriction_is_an_outward_grid_sampling() {
    // For an affine patch the restricted homogeneous net is just the grid of
    // patch points evaluated at the requested parameter positions.
    let surface = plane_patch();
    let net = surface_net(&surface, [1, 1]).unwrap();
    assert_eq!(net.len(), 2);
    assert_eq!(net[0].len(), 2);
    let restricted = restrict_net(
        &net,
        [1, 1],
        [[0., 1.], [0., 1.]],
        [[0.25, 0.75], [0.25, 0.75]],
    )
    .unwrap();
    assert_eq!(restricted.len(), 2);
    assert_eq!(restricted[0].len(), 2);
    let positions = [[0.25, 0.25], [0.25, 0.75], [0.75, 0.25], [0.75, 0.75]];
    let mut index = 0;
    for row in &restricted {
        for point in row {
            let expected = positions[index];
            index += 1;
            // Homogeneous entries are (w*x, w*y, w*z, w) with unit weights.
            assert!(point[0].lo <= expected[0] + 1e-12);
            assert!(point[0].hi >= expected[0] - 1e-12);
            assert!(point[1].lo <= expected[1] + 1e-12);
            assert!(point[1].hi >= expected[1] - 1e-12);
            assert!(point[2].lo <= 1e-12 && point[2].hi >= -1e-12);
            assert!(point[3].lo <= 1. && point[3].hi >= 1.);
            for interval in point {
                assert!(interval.lo.is_finite() && interval.hi.is_finite());
                assert!(interval.lo <= interval.hi);
            }
        }
    }
}
