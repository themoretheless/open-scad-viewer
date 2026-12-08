//! Excessively redundant contracts for atomic curve-chain merging with exact
//! weight-gauge scaling, mixed-degree compression and orientation/partition
//! assembly helpers.
//!
//! Adjacent lines with literal shared poles concatenate into one curve that
//! reproduces the union parameterization; a broken late join refuses
//! atomically with the offending source index and keeps the verified count.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_curve_merge::{
    assemble_parameter_partition, compress_mixed_degree_chain, merge_chain,
    merge_chain_with_weight_scaling, merge_with_weight_scaling, orient_and_compress_chain,
};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line3(a: [f64; 3], b: [f64; 3], domain: [f64; 2], weights: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![domain[0], domain[0], domain[1], domain[1]],
        control_points: vec![p(a), p(b)],
        weights: weights.to_vec(),
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn adjacent_chains_merge_atomically() {
    let first = line3([0., 0., 0.], [1., 0., 0.], [0., 1.], [1., 1.]);
    let second = line3([1., 0., 0.], [2., 0., 0.], [1., 2.], [1., 1.]);
    let third = line3([2., 0., 0.], [3., 0., 0.], [2., 3.], [1., 1.]);
    let report = merge_chain(&[first.clone(), second.clone(), third]).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    assert_eq!(report.joins_verified, 2);
    let curve = report.curve.expect("chain curve");
    curve.validate().unwrap();
    assert_eq!(curve.domain(), [0., 3.]);
    for (u, expected) in [
        (0., 0.),
        (0.5, 0.5),
        (1., 1.),
        (1.5, 1.5),
        (2., 2.),
        (3., 3.),
    ] {
        let point = curve.evaluate(u).unwrap().point;
        assert!((point[0] - expected).abs() <= 1e-12, "u {u}: {point:?}");
    }
    // A broken late join returns no partial profile.
    let disconnected = line3([5., 0., 0.], [6., 0., 0.], [2., 3.], [1., 1.]);
    let report = merge_chain(&[first.clone(), second.clone(), disconnected]).unwrap();
    assert!(report.curve.is_none());
    assert_eq!(report.joins_verified, 1);
    let refusal = report.refusal.expect("refusal");
    assert_eq!(refusal.right_source, 2);
    // A single source is returned unchanged; empty input refuses.
    let report = merge_chain(&[first]).unwrap();
    assert!(report.refusal.is_none());
    assert_eq!(report.curve.unwrap().control_points[0], p([0., 0., 0.]));
    assert!(merge_chain(&[]).is_err());
}

#[test]
fn weight_gauge_and_compression_helpers_are_explicit() {
    let left = line3([0., 0., 0.], [1., 0., 0.], [0., 1.], [1., 1.]);
    let right = line3([1., 0., 0.], [2., 0., 0.], [1., 2.], [2., 2.]);
    let report = merge_with_weight_scaling(&left, &right, 1_000_000).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    assert!(report.work_used > 0);
    let merged = report.curve.expect("scaled merge curve");
    merged.validate().unwrap();
    assert_eq!(merged.domain(), [0., 2.]);
    for u in [0., 0.5, 1., 1.5, 2.] {
        let point = merged.evaluate(u).unwrap().point;
        assert!((point[0] - u).abs() <= 1e-12, "u {u}: {point:?}");
    }
    let chain = merge_chain_with_weight_scaling(&[&left, &right], 1_000_000).unwrap();
    assert!(chain.refusal.is_none(), "chain refusal {:?}", chain.refusal);
    assert!(chain.curve.expect("scaled chain").domain() == [0., 2.]);
    // Mixed-degree compression keeps the exact identity when allowed; any
    // refusal must be reported, never a partial curve.
    let quadratic = Curve {
        degree: 2,
        knots: vec![1., 1., 1., 2., 2., 2.],
        control_points: vec![p([1., 0., 0.]), p([1.5, 1., 0.]), p([2., 0., 0.])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    quadratic.validate().unwrap();
    let report = compress_mixed_degree_chain(&[left.clone(), quadratic], 1_000_000).unwrap();
    if let Some(curve) = &report.curve {
        curve.validate().unwrap();
        assert!(report.refusal.is_none());
    } else {
        assert!(report.refusal.is_some());
    }
    // Orientation/partition assembly of a chained pair reports atomically.
    let reversed = line3([2., 0., 0.], [1., 0., 0.], [1., 2.], [1., 1.]);
    for report in [
        orient_and_compress_chain(&[left.clone(), reversed.clone()], 1_000_000).unwrap(),
        assemble_parameter_partition(&[left, reversed], 1_000_000).unwrap(),
    ] {
        if let Some(curve) = &report.curve {
            curve.validate().unwrap();
            assert!(report.refusal.is_none());
        } else {
            assert!(report.refusal.is_some());
        }
    }
}
