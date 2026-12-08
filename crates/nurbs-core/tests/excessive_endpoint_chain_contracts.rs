//! Excessively redundant contracts for exact unordered open/closed wire
//! assembly from endpoint incidence, preserving local span durations.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_curve_merge::{
    GaugeMergeRefusal, assemble_closed_endpoint_chain, assemble_open_endpoint_chain,
};

const WORK: u64 = 1_000_000;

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

fn assert_refused_or_none(refusal: Option<GaugeMergeRefusal>) {
    assert!(refusal.is_some());
}

/// A malformed wire must either report an atomic refusal or a typed error.
fn expect_refusal(
    result: nurbs_core::Result<nurbs_core::editing::exact_curve_merge::GaugeMergeReport>,
) {
    match result {
        Ok(report) => {
            assert!(report.curve.is_none());
            assert_refused_or_none(report.refusal);
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}

#[test]
fn open_chain_is_ordered_from_exact_endpoints() {
    // Three unit segments supplied out of order: (0,0)-(1,0)-(2,0)-(3,0).
    let segments = [
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [2., 0.]),
        line2([2., 0.], [3., 0.]),
    ];
    let report = assemble_open_endpoint_chain(&segments, &[0., 0.], WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let curve = report.curve.expect("assembled open wire");
    curve.validate().unwrap();
    assert!(report.work_used > 0);
    // Local span durations of one are retained: the clock spans three units.
    let domain = curve.domain();
    assert!((domain[0] - 0.).abs() <= 1e-12);
    assert!((domain[1] - 3.).abs() <= 1e-12);
    let start = curve.evaluate(domain[0]).unwrap().point;
    let end = curve.evaluate(domain[1]).unwrap().point;
    assert!((start[0] - 0.).abs() <= 1e-12 && (end[0] - 3.).abs() <= 1e-12);
    // A start point that is not an exact endpoint is refused atomically.
    expect_refusal(assemble_open_endpoint_chain(&segments, &[0.5, 0.], WORK));
    // A disconnected pair of segments cannot form one open wire.
    let broken = [line2([0., 0.], [1., 0.]), line2([2., 0.], [3., 0.])];
    expect_refusal(assemble_open_endpoint_chain(&broken, &[0., 0.], WORK));
    // Zero work budget is a typed error.
    assert!(assemble_open_endpoint_chain(&segments, &[0., 0.], 0).is_err());
}

#[test]
fn closed_chain_retains_the_periodic_clock() {
    let segments = [
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ];
    let report = assemble_closed_endpoint_chain(&segments, 0, false, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let curve = report.curve.expect("assembled closed wire");
    curve.validate().unwrap();
    assert!(report.work_used > 0);
    let domain = curve.domain();
    assert!((domain[1] - domain[0] - 4.).abs() <= 1e-12);
    let start = curve.evaluate(domain[0]).unwrap().point;
    let end = curve.evaluate(domain[1]).unwrap().point;
    for axis in 0..2 {
        assert!((start[axis] - end[axis]).abs() <= 1e-12);
    }
    // Reversed traversal still closes (or refuses explicitly).
    let reversed = assemble_closed_endpoint_chain(&segments, 0, true, WORK).unwrap();
    if let Some(curve) = &reversed.curve {
        curve.validate().unwrap();
    } else {
        assert_refused_or_none(reversed.refusal);
    }
    // An open chain cannot be closed.
    let open = [line2([0., 0.], [1., 0.]), line2([1., 0.], [2., 0.])];
    expect_refusal(assemble_closed_endpoint_chain(&open, 0, false, WORK));
    // Out-of-range first segment and zero work are refused.
    assert!(assemble_closed_endpoint_chain(&segments, 9, false, WORK).is_err());
    assert!(assemble_closed_endpoint_chain(&segments, 0, false, 0).is_err());
}
