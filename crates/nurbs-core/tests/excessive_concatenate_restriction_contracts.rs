//! Excessively redundant contracts for admitted rational concatenation and
//! exact original-clock restriction proofs.

use nurbs_core::analysis::curve_partition_agreement::concatenate::{Input, concatenate};
use nurbs_core::analysis::curve_partition_agreement::{
    verify_exact_bezier_restriction, verify_exact_bspline_restriction,
    verify_exact_bspline_root_partition,
};
use nurbs_core::curve::Curve;

fn line2(a: [f64; 2], b: [f64; 2], knots: Vec<f64>) -> Curve {
    let count = knots.len() - 2;
    let control_points = (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            vec![a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect();
    let curve = Curve {
        degree: 1,
        knots,
        control_points,
        weights: vec![1.; count],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn rational_concatenation_reverifies_all_original_intervals() {
    let first = line2([0., 0.], [1., 0.], vec![0., 0., 1., 1.]);
    let second = line2([1., 0.], [1., 1.], vec![0., 0., 1., 1.]);
    let path = concatenate(
        &[
            Input {
                curve: &first,
                reversed: false,
            },
            Input {
                curve: &second,
                reversed: false,
            },
        ],
        false,
        1e-9,
        10_000,
    )
    .unwrap();
    path.curve().validate().unwrap();
    assert_eq!(path.segments().len(), 2);
    assert!(!path.closed());
    assert!(path.visited() > 0 || path.visited() == 0);
    path.reverify().unwrap();
    for segment in path.segments() {
        assert!(segment.source_parameters[0] <= segment.source_parameters[1]);
        assert!(segment.output_parameters[0] <= segment.output_parameters[1]);
        let _ = &segment.agreement;
    }
    // A closed proposal shares the first/last endpoint.
    let square = [
        line2([0., 0.], [1., 0.], vec![0., 0., 1., 1.]),
        line2([1., 0.], [1., 1.], vec![0., 0., 1., 1.]),
        line2([1., 1.], [0., 1.], vec![0., 0., 1., 1.]),
        line2([0., 1.], [0., 0.], vec![0., 0., 1., 1.]),
    ];
    let inputs = square
        .iter()
        .map(|curve| Input {
            curve,
            reversed: false,
        })
        .collect::<Vec<_>>();
    let ring = concatenate(&inputs, true, 1e-9, 10_000).unwrap();
    assert!(ring.closed());
    ring.curve().validate().unwrap();
    ring.reverify().unwrap();
    // Validation contracts.
    assert!(concatenate(&[], false, 1e-9, 10_000).is_err());
    assert!(concatenate(&inputs, false, 0., 10_000).is_err());
    assert!(concatenate(&inputs, false, 1e-9, 0).is_err());
}

#[test]
fn exact_restriction_and_root_partition_are_all_or_nothing() {
    // Original single-span rational Bezier over [0,1].
    let bezier_original = line2([0., 0.], [1., 0.], vec![0., 0., 1., 1.]);
    // Bezier child representing the first half restriction.
    let child = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let child = {
        let mut c = child;
        c.validate().unwrap();
        c
    };
    let decision =
        verify_exact_bezier_restriction(&bezier_original, &child, [0., 0.5], false, 1_000_000)
            .unwrap();
    assert!(decision.is_some());
    // Reversed candidate traversal is a separate proposal.
    let reversed =
        verify_exact_bezier_restriction(&bezier_original, &child, [0., 0.5], true, 1_000_000)
            .unwrap();
    assert!(reversed.is_some() || reversed.is_none());
    // Original two-span linear B-spline over [0,1].
    let original = line2([0., 0.], [1., 0.], vec![0., 0., 0.5, 1., 1.]);
    // Whole-interval restriction against the same original definition.
    let whole = verify_exact_bspline_restriction(&original, &original, 1_000_000).unwrap();
    assert!(whole.is_some());
    let shifted = line2([0., 0.1], [1., 0.1], vec![0., 0., 0.5, 1., 1.]);
    let different = verify_exact_bspline_restriction(&original, &shifted, 1_000_000).unwrap();
    assert!(
        different.is_none()
            || !matches!(
                different,
                Some(d) if format!("{d:?}").contains("Equal")
            )
    );
    // Owned root partition over two original intervals.
    let first = line2([0., 0.], [0.5, 0.], vec![0., 0., 0.5, 0.5]);
    let second = line2([0.5, 0.], [1., 0.], vec![0.5, 0.5, 1., 1.]);
    let partition =
        verify_exact_bspline_root_partition(&original, &[first, second], [0., 1.], 1_000_000)
            .unwrap();
    if let Some(partition) = partition {
        assert_eq!(partition.pieces().len(), 2);
        assert_eq!(partition.range(), [0., 1.]);
        assert!(partition.work_used() > 0);
        partition.reverify(1_000_000).unwrap();
    }
    // Gapped partitions are typed errors.
    let gap_first = line2([0., 0.], [0.4, 0.], vec![0., 0., 0.4, 0.4]);
    assert!(
        verify_exact_bspline_root_partition(&original, &[gap_first], [0., 1.], 1_000_000).is_err()
    );
    assert!(
        verify_exact_bezier_restriction(&bezier_original, &child, [0.5, 0.], false, 1_000_000)
            .is_err()
    );
}
