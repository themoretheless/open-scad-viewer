//! Excessively redundant contracts for the source-owned polynomial graph
//! transition builders and their join/preview reports.

use nurbs_core::construct::surfaces::original_graph_transition::{
    Budget, build, build_convex_g2, build_quadratic_core_g2,
};
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_core::surface_join::Boundary;

fn graph(y0: f64, y1: f64, degree_u: usize) -> Surface {
    let count = degree_u + 1;
    let knots_u = {
        let mut knots = vec![0.; count];
        knots.extend(std::iter::repeat_n(1., count));
        knots
    };
    let control_points = (0..count)
        .map(|i| {
            let x = i as f64 / degree_u as f64;
            vec![vec![x, y0, 0.], vec![x, y1, 0.]]
        })
        .collect();
    let surface = Surface {
        degree_u,
        degree_v: 1,
        knots_u,
        knots_v: vec![0., 0., 1., 1.],
        control_points,
        weights: vec![vec![1., 1.]; count],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn width() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.25, 0., 0.], vec![0.75, 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn budget() -> Budget {
    Budget::new(1_000_000).unwrap()
}

#[test]
fn graph_transition_builders_publish_polynomial_patches() {
    for degree_u in [1usize, 2] {
        let lower = graph(0., -1., degree_u);
        let upper = graph(0., 1., degree_u);
        let width = width();
        for mutate in ["plain", "quadratic", "convex"] {
            let mut work = budget();
            let patch = match mutate {
                "plain" => build([&lower, &upper], &width, &mut work),
                "quadratic" => build_quadratic_core_g2([&lower, &upper], &width, &mut work),
                _ => build_convex_g2([&lower, &upper], &width, &mut work),
            }
            .unwrap();
            assert_eq!(patch.sources().len(), 2);
            assert_eq!(patch.width().control_points, width.control_points);
            assert!(!patch.coefficients().is_empty());
            assert!(!patch.profile_coefficients().is_empty());
            let _ = patch.contact_jets();
            // Exact preview surface is a valid NURBS support.
            let mut preview_work = budget();
            let (surface, error) = patch.preview(&mut preview_work).unwrap();
            surface.validate().unwrap();
            assert!(error >= 0.);
            // Boundary definitions respond for all four sides.
            for side in [
                Boundary::UMin,
                Boundary::UMax,
                Boundary::VMin,
                Boundary::VMax,
            ] {
                let definition = patch.boundary_definition(side, &mut budget()).unwrap();
                assert!(!definition.points.is_empty());
                assert_eq!(definition.uv.len(), 2);
            }
            // Self-join and cross-join reports are typed.
            let mut join_work = budget();
            let report = patch
                .inspect_join_g2(&patch, 1e-6, 1e-6, &mut join_work)
                .unwrap();
            assert!(!report.reason.is_empty());
            let _ = report.coefficient_work;
        }
    }
}

#[test]
fn graph_transition_builders_validate_their_sources() {
    let lower = graph(0., -1., 1);
    let upper = graph(0., 1., 1);
    // Mismatched graph heights refuse.
    let raised = {
        let mut surface = graph(0., 1., 1);
        surface.control_points[1][1][2] = 0.5;
        surface
    };
    assert!(build([&lower, &raised], &width(), &mut budget()).is_err());
    // A zero or non-scalar width law refuses.
    let mut bad = width();
    bad.control_points[0][0] = 0.;
    assert!(build([&lower, &upper], &bad, &mut budget()).is_err());
    let mut bad = width();
    bad.control_points[1][1] = 0.5;
    assert!(build([&lower, &upper], &bad, &mut budget()).is_err());
    // A width outside the source chart refuses.
    let outside = Curve {
        degree: 1,
        knots: vec![0., 0., 2., 2.],
        control_points: vec![vec![0.25, 0., 0.], vec![0.75, 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let outside = {
        let c = outside;
        c.validate().unwrap();
        c
    };
    assert!(build([&lower, &upper], &outside, &mut budget()).is_err());
    // Mismatched U degrees refuse.
    assert!(build([&lower, &graph(0., 1., 2)], &width(), &mut budget()).is_err());
    // Tiny work budgets refuse instead of publishing a partial patch.
    if let Ok(mut small) = Budget::new(1) {
        assert!(build([&lower, &upper], &width(), &mut small).is_err());
    }
}
