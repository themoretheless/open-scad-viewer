//! Excessively redundant contracts for verified and approximated periodic seam
//! partitioning under the original arithmetic and proof budgets.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{SeamSplitLimits, SplitStatus, split_approximated, split_verified};

fn seam_crossing_chain() -> Curve {
    // A nonperiodic lifted UV chain crossing the chart seams in both axes.
    let points = [[0.1, 0.3], [0.9, 0.3], [0.9, 0.7], [0.1, 0.7], [0.5, 0.5]];
    let mut knots = vec![0., 0.];
    knots.extend((1..points.len()).map(|i| i as f64));
    knots.push((points.len() - 1) as f64);
    let curve = Curve {
        degree: 1,
        knots,
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; points.len()],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn limits() -> SeamSplitLimits {
    SeamSplitLimits {
        parameter_tolerance: 1e-9,
        uv_tolerance: 1e-9,
        max_pieces: 16,
        max_seams: 16,
        search_work: 100_000,
        admission_work: 100_000,
    }
}

#[test]
fn verified_split_is_all_or_nothing() {
    let ring = seam_crossing_chain();
    let chart = [[0.2, 0.8], [0.2, 0.8]];
    let report = split_verified(&ring, chart, limits()).unwrap();
    if report.status == SplitStatus::VerifiedUvPartition {
        assert!(report.partition.is_some());
        assert!(report.admission.is_some());
        assert!(report.connectivity.is_some());
        assert!(!report.resolved_events.is_empty());
        let partition = report.partition.unwrap();
        assert!(partition.pieces.len() >= 2);
        assert!(partition.pieces.len() <= limits().max_pieces);
    } else {
        // Incomplete or unresolved seams never publish a partition.
        assert!(report.partition.is_none());
    }
    // A wider chart with the same contour keeps the all-or-nothing contract.
    let wide = split_verified(&ring, [[0.0, 1.0], [0.0, 1.0]], limits()).unwrap();
    assert!(wide.partition.is_none() == (wide.status != SplitStatus::VerifiedUvPartition));
    // Invalid tolerances and piece/seam budgets are typed errors.
    let mut invalid = limits();
    invalid.uv_tolerance = 0.;
    assert!(split_verified(&ring, chart, invalid).is_err());
    let mut invalid = limits();
    invalid.max_pieces = 0;
    assert!(split_verified(&ring, chart, invalid).is_err());
    let mut invalid = limits();
    invalid.admission_work = 0;
    assert!(split_verified(&ring, chart, invalid).is_err());
    // An inverted chart is refused.
    assert!(split_verified(&ring, [[0.8, 0.2], [0.2, 0.8]], limits()).is_err());
}

#[test]
fn approximated_split_extends_the_verified_pipeline() {
    let ring = seam_crossing_chain();
    let chart = [[0.2, 0.8], [0.2, 0.8]];
    let report = split_approximated(&ring, chart, limits()).unwrap();
    match report.status {
        SplitStatus::VerifiedUvPartition => {
            assert!(report.partition.is_some());
        }
        SplitStatus::IntervalRootNeedsConstruction => {
            assert!(report.partition.is_none());
            assert!(
                report.search.status != nurbs_core::periodic_trim::SearchStatus::Complete
                    || !report.approximated_events.is_empty()
                    || !report.resolved_events.is_empty()
            );
        }
        _ => assert!(report.partition.is_none()),
    }
    // The approximated pass propagates invalid limits as typed errors.
    let mut invalid = limits();
    invalid.parameter_tolerance = f64::NAN;
    assert!(split_approximated(&ring, chart, invalid).is_err());
}
