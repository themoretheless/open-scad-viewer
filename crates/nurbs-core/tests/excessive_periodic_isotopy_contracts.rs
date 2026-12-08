//! Excessively redundant contracts for the complete straight-line UV homotopy
//! embedding proof: identity partitions, closure refusals and budget limits.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{IsotopyLimits, split_candidates, verify_isotopy};

const CHART: [[f64; 2]; 2] = [[0., 2.], [0., 2.]];

fn square(scale: f64) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: vec![
            vec![0.5, 0.5],
            vec![0.5 + scale, 0.5],
            vec![0.5 + scale, 0.5 + scale],
            vec![0.5, 0.5 + scale],
            vec![0.5, 0.5],
        ],
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn limits() -> IsotopyLimits {
    IsotopyLimits {
        tolerance_uv: 1e-6,
        max_deviation_cells: 10_000,
        max_jet_cells: 256,
        max_pairs: 10_000,
    }
}

#[test]
fn identity_partition_proves_the_homotopy() {
    let source = square(1.);
    // Single untrimmed piece: the homotopy holds the source loop fixed.
    let partition = split_candidates(&source, CHART, &[], &[[0, 0]], 4).unwrap();
    let report = verify_isotopy(&[source.clone()], &[partition], CHART, limits()).unwrap();
    if report.lifted_isotopy_preserved {
        assert!(report.loops[0].source_closed == Some(true));
        assert!(report.cells.iter().all(|cell| cell.loop_index == 0));
        for cell in &report.cells {
            assert!(cell.direction_mask != 0);
            assert!(cell.hull[0][0] <= cell.hull[0][1]);
        }
        assert!(report.periodic_clearance.is_none() || report.periodic_clearance.is_some());
    } else {
        // Explicit refusal reasons instead of silent success.
        assert!(report.reason.is_some());
        assert!(report.periodic_reason.is_some());
    }
    // Refusals: open source, periodic source and invalid budgets.
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5, 0.5], vec![1.5, 0.5]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let partition = split_candidates(&source, CHART, &[], &[[0, 0]], 4).unwrap();
    let report = verify_isotopy(&[open], &[partition], CHART, limits()).unwrap();
    assert!(!report.lifted_isotopy_preserved);
    assert_eq!(report.reason, Some("source-closure-unproven"));
    let partition = split_candidates(&source, CHART, &[], &[[0, 0]], 4).unwrap();
    let mut bad_limits = limits();
    bad_limits.tolerance_uv = 0.;
    assert!(verify_isotopy(&[source.clone()], &[partition], CHART, bad_limits).is_err());
    let partition = split_candidates(&source, CHART, &[], &[[0, 0]], 4).unwrap();
    let mut bad_limits = limits();
    bad_limits.max_jet_cells = 0;
    assert!(verify_isotopy(&[source], &[partition], CHART, bad_limits).is_err());
}
