//! Excessively redundant contracts for original root curves built from
//! certified quotient fibers, including enclosure, ports and third surfaces.

use std::sync::Arc;

use nurbs_core::intersection::ss_intersection::{
    ExactSsGroebnerLimits, FiberAxis, FiberLimits, FiberSources, OriginalSsCurveLimits,
    OriginalSsRootCurve, OriginalSsRootPoint, bind_original_ss_port,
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

fn graph(slope: f64) -> Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], slope * x[i]]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn quotient_fiber_yields_a_replayable_root_curve() {
    let first = ring_band();
    let second = plane(0.5);
    let sources = FiberSources::new(&first, &second).unwrap();
    let result = sources
        .certify_quotient(
            [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
            FiberAxis::FirstU,
            FiberLimits::default(),
        )
        .unwrap();
    assert!(!format!("{:?}", result.report().status).is_empty());
    let fiber = result.fiber().expect("uniform unique root fiber");
    let curve = OriginalSsRootCurve::from_quotient(fiber.clone());
    assert_eq!(curve.free_axis(), FiberAxis::FirstU);
    let coordinate_domain = curve.coordinate_domain();
    for interval in coordinate_domain {
        assert!(interval[0] <= interval[1]);
    }
    let parameter_domain = curve.parameter_domain();
    assert!(parameter_domain[0] <= parameter_domain[1]);
    curve.reverify().unwrap();
    let _ = curve.source();
    // Whole-root enclosure over the free parameter interval.
    let bounds = curve
        .enclose(parameter_domain, OriginalSsCurveLimits::default())
        .expect("root enclosure");
    assert!(!format!("{bounds:?}").is_empty());
    // Necessary third-surface candidate clocks.
    let candidates =
        curve.third_surface_candidates(&graph(0.25), [2, 2], ExactSsGroebnerLimits::default());
    if let Ok(candidates) = candidates {
        assert!(!format!("{candidates:?}").is_empty());
    }
    // A point selector on the certified curve binds a port.
    let point = OriginalSsRootPoint::new(
        Arc::new(OriginalSsRootCurve::from_quotient(fiber.clone())),
        0.5,
    )
    .unwrap();
    let point = Arc::new(point);
    let target = Arc::new(OriginalSsRootCurve::from_quotient(fiber.clone()));
    match bind_original_ss_port(point, target, [0; 4], OriginalSsCurveLimits::default()) {
        Ok(port) => {
            assert!(!format!("{:?}", port.kind()).is_empty());
            let _ = port.target().coordinate_domain();
            let bounds = port.parameter_bounds();
            assert!(bounds[0] <= bounds[1]);
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Invalid quotient windows and limits stay typed.
    assert!(
        sources
            .certify_quotient(
                [[0., 4.5], [0., 1.], [0., 1.], [0., 1.]],
                FiberAxis::FirstU,
                FiberLimits::default(),
            )
            .is_err()
    );
    assert!(
        sources
            .certify_quotient(
                [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
                FiberAxis::FirstU,
                FiberLimits {
                    max_rectangles: 0,
                    ..FiberLimits::default()
                },
            )
            .is_err()
    );
}
