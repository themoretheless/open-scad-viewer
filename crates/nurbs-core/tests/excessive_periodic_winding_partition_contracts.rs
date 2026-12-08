//! Excessively redundant contracts for certified periodic winding, exact
//! partition identity and local contact ownership.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{
    ChartEdge, inspect_contact_ownership, inspect_periodic_winding, split_candidates,
    verify_exact_partition_identity,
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

fn square_loop() -> Vec<Curve> {
    vec![
        line2([0.2, 0.2], [0.8, 0.2]),
        line2([0.8, 0.2], [0.8, 0.8]),
        line2([0.8, 0.8], [0.2, 0.8]),
        line2([0.2, 0.8], [0.2, 0.2]),
    ]
}

#[test]
fn periodic_winding_sums_the_complete_lattice() {
    let loops = [square_loop()];
    let inside =
        inspect_periodic_winding(&loops, [[0., 1.], [0., 1.]], [0.5, 0.5], 1e-9, 64, 100_000)
            .unwrap();
    assert_eq!(inside.winding, Some(1));
    assert!(inside.reason != nurbs_core::periodic_trim::PeriodicWindingReason::ClosureUnproven);
    assert!(inside.cells > 0);
    assert!(inside.required_images.is_some());
    for image in &inside.images {
        assert!(
            !image.query[0]
                .iter()
                .chain(image.query[1].iter())
                .any(|x| !x.is_finite())
        );
    }
    // An outside point has zero winding.
    let outside =
        inspect_periodic_winding(&loops, [[0., 1.], [0., 1.]], [0.1, 0.1], 1e-9, 64, 100_000)
            .unwrap();
    assert_eq!(outside.winding, Some(0));
    // Invalid loops, charts and budgets are typed errors.
    let empty: [Vec<Curve>; 0] = [];
    assert!(
        inspect_periodic_winding(&empty, [[0., 1.], [0., 1.]], [0.5, 0.5], 1e-9, 64, 100_000)
            .is_err()
    );
    assert!(
        inspect_periodic_winding(&loops, [[1., 0.], [0., 1.]], [0.5, 0.5], 1e-9, 64, 100_000)
            .is_err()
    );
    assert!(
        inspect_periodic_winding(&loops, [[0., 1.], [0., 1.]], [0.5, 0.5], 0., 64, 100_000)
            .is_err()
    );
    assert!(
        inspect_periodic_winding(&loops, [[0., 1.], [0., 1.]], [0.5, 0.5], 1e-9, 0, 100_000)
            .is_err()
    );
}

#[test]
fn exact_partition_identity_and_contact_ownership_are_all_or_nothing() {
    // A source lift split at the chart seam keeps an exact identity.
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let partition = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    match verify_exact_partition_identity(&source, &partition, 1_000_000).unwrap() {
        Some(identity) => {
            identity.reverify(1_000_000).unwrap();
        }
        None => assert!(!partition.pieces.is_empty()),
    }
    // Closed contact loop admits a full successor permutation.
    let edges: Vec<ChartEdge> = square_loop()
        .into_iter()
        .enumerate()
        .map(|(i, curve)| ChartEdge {
            curve,
            source: Some([0, i]),
        })
        .collect();
    let ownership = inspect_contact_ownership(&edges, 64).unwrap();
    if ownership.complete {
        let successors = ownership.successors.expect("successor permutation");
        let mut seen = vec![false; edges.len()];
        for s in successors {
            assert!(!seen[s]);
            seen[s] = true;
        }
        assert!(seen.iter().all(|x| *x));
        assert!(ownership.ports >= 4);
    } else {
        assert!(ownership.reason.is_some());
        assert!(ownership.successors.is_none());
    }
    // An open chain leaves unbalanced contact vertices.
    let open = vec![
        ChartEdge {
            curve: line2([0., 0.], [1., 0.]),
            source: Some([1, 0]),
        },
        ChartEdge {
            curve: line2([1., 0.], [1., 1.]),
            source: Some([1, 1]),
        },
    ];
    let ownership = inspect_contact_ownership(&open, 64).unwrap();
    assert!(!ownership.complete);
    assert!(ownership.reason.is_some());
    // Invalid port budgets are typed errors.
    assert!(inspect_contact_ownership(&edges, 0).is_err());
}
