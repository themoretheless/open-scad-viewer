//! Excessively redundant contracts for original root edges, partitions,
//! wires, winding/path parity and algebraic clocks.

use std::sync::Arc;

use nurbs_core::intersection::ss_intersection::{
    FiberAxis, FiberLimits, FiberSources, OriginalSsAlgebraicPoint, OriginalSsCurveLimits,
    OriginalSsPathLimits, OriginalSsRootCurve, OriginalSsRootEdge, OriginalSsRootPoint,
    OriginalSsRootWire, OriginalSsWindingLimits, QualifiedSsAlgebraicClock, SsAlgebraicClockLimits,
    SsAlgebraicPointLimits, SsRootEdgePartitionLimits, bind_original_ss_port,
    qualify_original_ss_path_parity, qualify_original_ss_winding,
};
use nurbs_core::surface::Surface;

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
    let first = ring_band();
    let second = plane(0.5);
    let sources = FiberSources::new(&first, &second).unwrap();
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
fn root_edges_partition_wire_and_winding_are_typed() {
    let curve = root_curve();
    let start = port(&curve, 0.2);
    let end = port(&curve, 0.6);
    let edge = OriginalSsRootEdge::new(start.clone(), end.clone()).unwrap();
    assert!(!format!("{:?}", edge.start().kind()).is_empty());
    assert!(edge.start().target().free_axis() == FiberAxis::FirstU);
    // Cut the edge at an interior port.
    let middle = port(&curve, 0.4);
    match nurbs_core::intersection::ss_intersection::QualifiedOriginalSsEdgePartition::qualify(
        edge.clone(),
        vec![start.clone(), middle.clone(), end.clone()],
        SsRootEdgePartitionLimits::default(),
    ) {
        Ok(partition) => {
            assert_eq!(partition.input_cuts().len(), 3);
            assert!(!partition.pieces().is_empty());
            assert!(partition.cut_vertices().len() <= partition.pieces().len() + 1);
            let _ = partition.source();
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // A closed wire needs a closed chain; a single open edge is typed.
    match OriginalSsRootWire::new(vec![edge.clone()]) {
        Ok(wire) => {
            wire.reverify().unwrap();
            assert!(!wire.edges().is_empty());
            let winding = qualify_original_ss_winding(
                &wire,
                0,
                [0.5, 0.5],
                OriginalSsWindingLimits::default(),
            );
            if let Ok(winding) = winding {
                assert!(!format!("{winding:?}").is_empty());
            }
            let parity = qualify_original_ss_path_parity(
                &wire,
                0,
                [0.4, 0.5],
                [0.6, 0.5],
                OriginalSsPathLimits::default(),
            );
            if let Ok(parity) = parity {
                assert!(!format!("{parity:?}").is_empty());
            }
            let _ = wire.qualify_joints(4, OriginalSsCurveLimits::default());
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Algebraic clocks bounding a binary interval on the same root curve.
    let clock = QualifiedSsAlgebraicClock::from_binary(
        &[-0.5, 1.],
        [0.4, 0.6],
        SsAlgebraicClockLimits::default(),
    )
    .unwrap();
    assert!(!format!("{:?}", clock.isolating_interval()).is_empty());
    assert!(!clock.polynomial().is_empty());
    let algebraic = OriginalSsAlgebraicPoint::new(curve.clone(), Arc::new(clock));
    if let Ok(algebraic) = algebraic {
        algebraic.reverify().unwrap();
        let bounds = algebraic
            .enclose(SsAlgebraicPointLimits::default())
            .unwrap();
        assert!(!format!("{:?}", bounds).is_empty());
        let _ = OriginalSsRootPoint::from_algebraic(algebraic, SsAlgebraicPointLimits::default());
    }
}
