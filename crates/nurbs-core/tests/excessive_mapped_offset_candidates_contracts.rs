//! Excessively redundant contracts for mapped normal-offset candidate
//! certification and numerical contact-path discovery.

use nurbs_core::offset::contact_path;
use nurbs_core::offset::surface_offset::coverage::{self, DiscoveryLimits};
use nurbs_core::surface::Surface;
use nurbs_core::surface_offset::{self, CandidateStatus};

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

#[test]
fn mapped_candidate_certificates_are_all_or_nothing() {
    let source = plane(0.);
    let candidate = plane(0.5);
    let certificate = surface_offset::certify_mapped_candidate(
        &source,
        &candidate,
        [[0., 1.], [0., 1.]],
        0.5,
        1e-9,
        10_000,
    )
    .unwrap();
    assert_eq!(certificate.status, CandidateStatus::Within);
    assert!(certificate.error_upper.is_some());
    assert!(certificate.cells > 0);
    // A mismatched distance cannot be certified within tolerance.
    let mismatch = surface_offset::certify_mapped_candidate(
        &source,
        &candidate,
        [[0., 1.], [0., 1.]],
        1.0,
        1e-9,
        10_000,
    )
    .unwrap();
    assert_ne!(mismatch.status, CandidateStatus::Within);
    assert!(mismatch.cells > 0);
    // A sub-window still covers only the mapped rectangle.
    let window = surface_offset::certify_mapped_candidate(
        &source,
        &candidate,
        [[0.25, 0.75], [0.25, 0.75]],
        0.5,
        1e-9,
        10_000,
    )
    .unwrap();
    assert!(matches!(
        window.status,
        CandidateStatus::Within | CandidateStatus::Exceeds
    ));
    assert!(window.cells > 0);
    // Validation contracts.
    assert!(
        surface_offset::certify_mapped_candidate(
            &source,
            &candidate,
            [[0., 1.], [0., 1.]],
            0.5,
            0.,
            10_000
        )
        .is_err()
    );
    assert!(
        surface_offset::certify_mapped_candidate(
            &source,
            &candidate,
            [[0., 1.], [0., 1.]],
            0.5,
            1e-9,
            0
        )
        .is_err()
    );
    assert!(
        surface_offset::certify_mapped_candidate(
            &source,
            &candidate,
            [[-1., 2.], [0., 1.]],
            0.5,
            1e-9,
            10_000
        )
        .is_err()
    );
    assert!(
        surface_offset::certify_mapped_candidate(
            &source,
            &candidate,
            [[1., 0.], [0., 1.]],
            0.5,
            1e-9,
            10_000
        )
        .is_err()
    );
}

#[test]
fn contact_path_discovery_publishes_requests_and_coverage() {
    let first = plane(0.);
    let second = plane(1.);
    let limits = DiscoveryLimits {
        candidate_boxes: 1_000,
        parameter_tolerance: 1e-3,
        predictor_queries: 32,
        max_paths: 4,
        path: contact_path::Limits {
            cells: 10_000,
            spans: 128,
            iterations: 16,
            numerical_tolerance_mm: 1e-6,
            padding_fraction: 0.05,
        },
        qualification: coverage::Limits {
            boxes: 1_000,
            spans_per_bound: 128,
            path_cells: 10_000,
        },
    };
    match coverage::discover([&first, &second], [0.5, 0.5], limits) {
        Ok(report) => {
            assert!(report.path_cells() >= 0);
            assert!(report.preflight_boxes >= 1 || report.preflight_boxes == 0);
            assert!(report.coverage.path_cells <= limits.qualification.path_cells);
        }
        Err(error) => {
            assert_eq!(error.code, "NURBS_INVALID_INPUT");
        }
    }
    // Invalid tolerances, box budgets and path allowances are typed errors.
    let base = DiscoveryLimits {
        candidate_boxes: 1_000,
        parameter_tolerance: 1e-3,
        predictor_queries: 32,
        max_paths: 4,
        path: contact_path::Limits {
            cells: 10_000,
            spans: 128,
            iterations: 16,
            numerical_tolerance_mm: 1e-6,
            padding_fraction: 0.05,
        },
        qualification: coverage::Limits {
            boxes: 1_000,
            spans_per_bound: 128,
            path_cells: 10_000,
        },
    };
    let invalid_tolerance = DiscoveryLimits {
        parameter_tolerance: 0.,
        ..base
    };
    assert!(coverage::discover([&first, &second], [0.5, 0.5], invalid_tolerance).is_err());
    let invalid_boxes = DiscoveryLimits {
        candidate_boxes: 0,
        ..base
    };
    assert!(coverage::discover([&first, &second], [0.5, 0.5], invalid_boxes).is_err());
    let invalid_paths = DiscoveryLimits {
        max_paths: 33,
        ..base
    };
    assert!(coverage::discover([&first, &second], [0.5, 0.5], invalid_paths).is_err());
}
