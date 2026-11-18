use brep_core::face_domain::{
    ExactPcurveSpan, active_pcurve_spans, exact_pcurve_span_projection_order,
    exact_pcurve_spans_share_only_join, separate_exact_pcurve_spans,
};
use brep_topology::{Coedge, CoedgeTrim};
use num_rational::BigRational as Q;
use nurbs_core::curve::Curve;
use std::cmp::Ordering;

fn trim(curve: Curve, range: [f64; 2]) -> Coedge<Curve> {
    Coedge::new(0, false, curve)
        .with_edge_interval(CoedgeTrim {
            curve_parameter: [0.2, 0.7],
            pcurve_parameter: range,
            periodic_lift: [[0; 2]; 2],
        })
        .unwrap()
}

#[test]
fn periodic_active_spans_preserve_exact_intervals_and_reverse_order() {
    let curve = Curve {
        degree: 1,
        periodic: true,
        knots: vec![-0.25, 0., 0.25, 0.5, 0.75, 1., 1.25],
        control_points: [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]]
            .map(Vec::from)
            .to_vec(),
        weights: vec![1.; 5],
    };
    let forward = active_pcurve_spans(&trim(curve.clone(), [0.125, 1.])).unwrap();
    let backward = active_pcurve_spans(&trim(curve.clone(), [1., 0.125])).unwrap();
    assert_eq!(forward.len(), 4);
    assert_eq!(backward.len(), forward.len());
    assert_eq!(forward[0].poles[0][0], Q::new(1.into(), 2.into()));
    for (a, b) in forward.iter().zip(backward.iter().rev()) {
        assert_eq!(a.interval, [b.interval[1].clone(), b.interval[0].clone()]);
        assert!(a.poles.iter().eq(b.poles.iter().rev()));
    }
    assert!(
        forward
            .windows(2)
            .all(|p| exact_pcurve_spans_share_only_join(&p[0], &p[1]))
    );
    assert!(active_pcurve_spans(&trim(curve.clone(), [0.5, 1.125])).is_err());
    let mut open_period = curve;
    open_period.control_points[4][1] = 0.25;
    assert!(active_pcurve_spans(&trim(open_period, [0.125, 1.])).is_err());
}

fn line(a: [i64; 2], b: [i64; 2]) -> ExactPcurveSpan {
    let q = |x: i64| Q::from_integer(x.into());
    ExactPcurveSpan {
        interval: [q(0), q(1)],
        poles: vec![[q(a[0]), q(a[1]), q(1)], [q(2 * b[0]), q(2 * b[1]), q(2)]],
    }
}

#[test]
fn exact_span_proofs_distinguish_one_join_separation_and_overlap() {
    let a = line([0, 0], [1, 0]);
    let b = line([1, 0], [1, 1]);
    let overlapping = line([1, 0], [0, 0]);
    let disjoint = line([2, 0], [2, 1]);
    let x = Q::from_integer(1.into());
    let y = Q::from_integer(0.into());
    assert_eq!(
        exact_pcurve_span_projection_order(&a, [&x, &y]),
        Some(Ordering::Greater)
    );
    assert!(exact_pcurve_spans_share_only_join(&a, &b));
    assert!(!exact_pcurve_spans_share_only_join(&a, &overlapping));
    assert!(!separate_exact_pcurve_spans(&a, &b, 16).unwrap().separated);
    assert!(
        !separate_exact_pcurve_spans(&a, &overlapping, 16)
            .unwrap()
            .separated
    );
    assert!(
        separate_exact_pcurve_spans(&a, &disjoint, 1)
            .unwrap()
            .separated
    );
}
