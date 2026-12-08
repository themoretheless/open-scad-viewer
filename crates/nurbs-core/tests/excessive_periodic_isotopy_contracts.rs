//! Excessively redundant contracts for copied-source periodic isotopy proofs.

use nurbs_core::curve::Curve;
use nurbs_core::periodic_trim::{IsotopyLimits, split_candidates, verify_isotopy};

const CHART: [[f64; 2]; 2] = [[0., 3.], [0., 1.]];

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

fn limits() -> IsotopyLimits {
    IsotopyLimits {
        tolerance_uv: 1e-6,
        max_deviation_cells: 10_000,
        max_jet_cells: 256,
        max_pairs: 10_000,
    }
}

#[test]
fn copies_share_a_periodic_isotopy_proof() {
    let first = line2([-0.5, 0.5], [0.5, 0.5]);
    let second = first.clone();
    let first_partition = split_candidates(&first, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let second_partition = split_candidates(&second, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let report = verify_isotopy(
        &[first.clone(), second.clone()],
        &[first_partition.clone(), second_partition.clone()],
        CHART,
        limits(),
    )
    .unwrap();
    assert!(report.pair_requests <= limits().max_pairs);
    if report.leaf_cells + report.jet_cells + report.deviation_cells == 0 {
        assert!(report.reason.is_some() || report.periodic_reason.is_some());
    }
    if report.lifted_isotopy_preserved {
        assert!(!report.cells.is_empty());
        for cell in &report.cells {
            assert!(cell.loop_index < 2);
            assert!(cell.domain[0] <= cell.domain[1]);
            assert!(cell.hull[0][0] <= cell.hull[0][1]);
            assert!(cell.hull[1][0] <= cell.hull[1][1]);
        }
    } else {
        assert!(report.reason.is_some());
        assert!(report.cells.is_empty());
    }
    if report.periodic_isotopy_preserved {
        if let Some(clearance) = report.periodic_clearance {
            assert!(clearance[0] <= clearance[1]);
            assert!(clearance[0] >= 0.);
        }
    } else {
        assert!(report.periodic_reason.is_some());
    }
    for loop_proof in &report.loops {
        if let Some(connectivity) = &loop_proof.connectivity {
            assert_eq!(connectivity.links.len(), connectivity.expected_links);
        }
    }
    // A single source also receives a typed public proof.
    let single = verify_isotopy(&[first], &[first_partition], CHART, limits()).unwrap();
    assert!(single.loops.len() <= 1);
    // Validation contracts.
    assert!(verify_isotopy(&[], &[], CHART, limits()).is_err());
    let partition = split_candidates(&second, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    assert!(verify_isotopy(&[second], &[], CHART, limits()).is_err());
    let mut broken = limits();
    broken.max_pairs = 0;
    assert!(
        verify_isotopy(
            &[line2([-0.5, 0.5], [0.5, 0.5])],
            &[partition],
            CHART,
            broken
        )
        .is_err()
    );
}
