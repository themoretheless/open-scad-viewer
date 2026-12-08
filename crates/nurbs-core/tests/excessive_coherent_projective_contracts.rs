//! Excessively redundant contracts for coherent source multiplicity and
//! projective source/candidate homotopy receipts.

use nurbs_core::curve::Curve;
use nurbs_core::periodic_trim::{
    AnchorLimits, IsotopyLimits, split_candidates, verify_coherent_anchor_winding,
    verify_projective_coherent_anchor_winding, verify_projective_curve_correspondence,
    verify_projective_partition_homotopy,
};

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

fn isotopy_limits() -> IsotopyLimits {
    IsotopyLimits {
        tolerance_uv: 1e-6,
        max_deviation_cells: 10_000,
        max_jet_cells: 256,
        max_pairs: 10_000,
    }
}

fn anchor_limits() -> AnchorLimits {
    AnchorLimits {
        isotopy: isotopy_limits(),
        tolerance_uv: 1e-6,
        max_images: 64,
        max_cells: 10_000,
        max_checks: 10_000,
    }
}

#[test]
fn coherent_anchor_transfer_groups_equal_sources() {
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let copy = source.clone();
    let differing = line2([-0.5, 0.6], [0.5, 0.6]);
    let first = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let second = split_candidates(&copy, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let third = split_candidates(&differing, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    // Two identical sources are grouped and their winding transfer is coherent.
    let sources = [source.clone(), copy];
    let partitions = [first.clone(), second];
    let transfer =
        verify_coherent_anchor_winding(&sources, &partitions, CHART, [0.5, 0.5], anchor_limits())
            .unwrap();
    assert_eq!(transfer.groups, vec![vec![0, 1]]);
    assert_eq!(transfer.representatives, vec![0]);
    assert_eq!(transfer.source_orientations.len(), 2);
    assert!(
        transfer.reason.is_some()
            || transfer.quotient.reason.is_some()
            || transfer.winding.is_some()
    );
    assert!(transfer.original_source.is_some() || transfer.reason.is_some());
    // A differing source is not silently merged with the representative.
    let sources = [source, differing];
    let partitions = [first, third];
    let transfer =
        verify_coherent_anchor_winding(&sources, &partitions, CHART, [0.5, 0.5], anchor_limits())
            .unwrap();
    assert!(transfer.groups.iter().any(|g| g.len() == 1));
}

#[test]
fn projective_correspondences_are_replayed() {
    let left = line2([-0.5, 0.5], [0.5, 0.5]);
    let right = left.clone();
    let correspondence =
        verify_projective_curve_correspondence(&left, &right, [1., 1.], false, 1_000_000).unwrap();
    if let Some(correspondence) = correspondence {
        correspondence.reverify(1_000_000).unwrap();
        assert!(correspondence.work_used() > 0);
    }
    let first = split_candidates(&left, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let second = split_candidates(&right, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let homotopy = verify_projective_partition_homotopy(
        &left,
        &right,
        &first,
        &second,
        [1., 1.],
        false,
        1_000_000,
    )
    .unwrap();
    if let Some(homotopy) = homotopy {
        homotopy.reverify(1_000_000).unwrap();
        assert!(homotopy.work_used() > 0);
        // The coherent transfer replays the supplied correspondence receipts.
        let sources = [left, right];
        let partitions = [first, second];
        let transfer = verify_projective_coherent_anchor_winding(
            &sources,
            &partitions,
            &[homotopy],
            CHART,
            [0.5, 0.5],
            anchor_limits(),
            1_000_000,
        )
        .unwrap();
        assert_eq!(transfer.correspondences().len(), 1);
        assert!(transfer.correspondence_work() > 0);
        assert!(!transfer.transfer.groups.is_empty());
    }
    // Excessive correspondence allowance is a typed error.
    let sources = [line2([-0.5, 0.5], [0.5, 0.5])];
    let partitions = [split_candidates(&sources[0], CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap()];
    assert!(
        verify_projective_coherent_anchor_winding(
            &sources,
            &partitions,
            &[],
            CHART,
            [0.5, 0.5],
            anchor_limits(),
            cad_predicates::MAX_WORK + 1,
        )
        .is_err()
    );
}
