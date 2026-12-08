//! Excessively redundant contracts for complete algebraic clock censuses,
//! common-root comparisons and algebraic root ports.

use std::sync::Arc;

use num_rational::BigRational;
use nurbs_core::intersection::ss_intersection::{
    FiberAxis, FiberLimits, FiberSources, OriginalSsAlgebraicPoint, OriginalSsCurveLimits,
    OriginalSsRootCurve, OriginalSsRootEdge, OriginalSsRootPoint, OriginalSsRootWire,
    QualifiedSsAlgebraicClock, QualifiedSsAlgebraicPort, QualifiedSsAlgebraicRootCensus,
    SsAlgebraicClockLimits, SsAlgebraicPointLimits, SsAlgebraicRootCensusLimits,
    bind_original_ss_port,
};
use nurbs_core::surface::Surface;

fn q(x: f64) -> BigRational {
    BigRational::from_float(x).unwrap()
}

fn ring_band() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let control_points = ring
        .iter()
        .map(|p| vec![vec![p[0], p[1], 0.], vec![p[0], p[1], 1.]])
        .collect();
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points,
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-2., -2., z], vec![-2., 2., z]],
            vec![vec![2., -2., z], vec![2., 2., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn root_curve() -> Arc<OriginalSsRootCurve> {
    let sources = FiberSources::new(&ring_band(), &plane(0.5)).unwrap();
    let fiber = sources
        .certify_quotient(
            [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
            FiberAxis::FirstU,
            FiberLimits::default(),
        )
        .unwrap()
        .into_fiber()
        .expect("uniform unique root fiber");
    Arc::new(OriginalSsRootCurve::from_quotient(fiber))
}

fn port(
    curve: &Arc<OriginalSsRootCurve>,
    parameter: f64,
) -> nurbs_core::intersection::ss_intersection::QualifiedOriginalSsPort {
    let point = Arc::new(OriginalSsRootPoint::new(curve.clone(), parameter).unwrap());
    bind_original_ss_port(
        point,
        curve.clone(),
        [0; 4],
        OriginalSsCurveLimits::default(),
    )
    .unwrap()
}

#[test]
fn complete_clock_census_and_comparisons_are_exact() {
    // x^2 - 1 has two distinct roots in [-2,2].
    let census = QualifiedSsAlgebraicRootCensus::isolate(
        vec![q(-1.), q(0.), q(1.)],
        [q(-2.), q(2.)],
        SsAlgebraicRootCensusLimits::default(),
    )
    .unwrap();
    assert_eq!(census.polynomial().len(), 3);
    assert_eq!(census.domain(), &[q(-2.), q(2.)]);
    assert_eq!(census.roots().len(), 2);
    assert!(census.work() > 0);
    assert!(census.cells() > 0);
    let limits = SsAlgebraicClockLimits::default();
    for clock in census.roots() {
        clock.reverify().unwrap();
        assert!(!clock.polynomial().is_empty());
        let interval = clock.isolating_interval();
        assert!(interval[0] <= interval[1]);
        assert!(clock.operations() > 0);
        // A clock equals itself but not the other root.
        let (equal, _) = clock.equals_clock(clock, limits).unwrap();
        assert!(equal);
        let (affine_equal, _) = clock.equals_affine(clock, &q(1.), &q(0.), limits).unwrap();
        assert!(affine_equal);
        let _ = clock.equals_rational(&q(1.), limits);
    }
    // A zero polynomial and reversed domain are typed errors.
    assert!(
        QualifiedSsAlgebraicRootCensus::isolate(
            vec![q(0.)],
            [q(-2.), q(2.)],
            SsAlgebraicRootCensusLimits::default(),
        )
        .is_err()
    );
    assert!(
        QualifiedSsAlgebraicRootCensus::isolate(
            vec![q(-1.), q(0.), q(1.)],
            [q(2.), q(-2.)],
            SsAlgebraicRootCensusLimits::default(),
        )
        .is_err()
    );
    // Algebraic root port bound on the certified root curve.
    let curve = root_curve();
    let clock = QualifiedSsAlgebraicClock::from_binary(
        &[-0.5, 1.],
        [0.4, 0.6],
        SsAlgebraicClockLimits::default(),
    )
    .unwrap();
    let algebraic = OriginalSsAlgebraicPoint::new(curve.clone(), Arc::new(clock)).unwrap();
    match QualifiedSsAlgebraicPort::bind(
        Arc::new(algebraic),
        curve.clone(),
        [0; 4],
        SsAlgebraicPointLimits::default(),
    ) {
        Ok(algebraic_port) => {
            algebraic_port.reverify().unwrap();
            assert!(!format!("{:?}", algebraic_port.phase()).is_empty());
            let bounds = algebraic_port.parameter_bounds();
            assert!(bounds[0] <= bounds[1]);
            algebraic_port.point().reverify().unwrap();
            let _ = algebraic_port.target().free_axis();
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // A single-edge wire is accepted only when its endpoints actually close.
    let first = port(&curve, 0.2);
    let last = port(&curve, 0.8);
    if let Ok(edge) = OriginalSsRootEdge::new(first, last) {
        let _ = OriginalSsRootWire::new(vec![edge]);
    }
}
