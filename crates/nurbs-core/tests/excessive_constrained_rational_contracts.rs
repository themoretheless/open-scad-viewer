//! Excessively redundant contracts for joint homogeneous/positive-weight
//! fitting on authored NURBS bases, with the final geometry still admitted by
//! the original whole-curve network owner.
//!
//! A single raised guide must lift the interior while all weights stay within
//! the authored bounds and the gauge control remains exact; incomplete or
//! inadmissible problems are typed refusals.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::constrained_surface::network::{CurvatureOptions, CurveConstraint};
use nurbs_core::editing::constrained_surface::rational::{self, Options};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn quadratic_plate(weights: [[f64; 3]; 3]) -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| p([i as f64 * 0.5, j as f64 * 0.5, 0.]))
                    .collect()
            })
            .collect(),
        weights: weights.iter().map(|row| row.to_vec()).collect(),
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uniform_plate() -> Surface {
    quadratic_plate([[1., 1., 1.], [1., 1., 1.], [1., 1., 1.]])
}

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

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn positive_weight_fit_lifts_the_guide_within_bounds() {
    let seed = uniform_plate();
    let spatial = line3([0.2, 0.5, 0.1], [0.8, 0.5, 0.1]);
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    let options = Options::default();
    let qualified = rational::solve(&seed, &[guide], &[], &[], None, options).unwrap();
    let surface = qualified.surface();
    surface.validate().unwrap();
    assert_eq!(qualified.original().control_points, seed.control_points);
    assert_eq!(qualified.weight_bounds(), options.weight_bounds);
    assert_eq!(qualified.gauge(), options.gauge);
    assert!(qualified.iterations() >= 1);
    assert!(qualified.active_weight_bounds() <= 9);
    assert!(qualified.homogeneous_rank() >= 1);
    let (cells, exact_work) = qualified.work();
    assert!(cells > 0);
    let _ = exact_work;
    assert!(qualified.physical_reference().is_none());
    // Every saved weight stays positive and inside the authored window.
    for row in &surface.weights {
        for weight in row {
            assert!(*weight > 0.);
            assert!(*weight >= options.weight_bounds[0] && *weight <= options.weight_bounds[1]);
        }
    }
    // The guide midpoint is honored by the saved geometry.
    let midpoint = spatial.evaluate(0.5).unwrap().point;
    let uv = parameters.evaluate(0.5).unwrap().point;
    let evaluated = surface.evaluate(uv[0], uv[1]).unwrap().point;
    assert!((evaluated[2] - midpoint[2]).abs() <= 1e-3, "{evaluated:?}");
    // The network evidence is reachable from the rational solve.
    qualified.network().surface().validate().unwrap();
}

#[test]
fn rational_refusals_are_typed() {
    let seed = uniform_plate();
    let spatial = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    // No guides/curvatures: nothing to fit.
    let error = match rational::solve(&seed, &[], &[], &[], None, Options::default()) {
        Ok(_) => panic!("no guides must be refused"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
    // Invalid weight window and iteration bounds are refused.
    let options = Options {
        weight_bounds: [0., 1.],
        ..Options::default()
    };
    assert!(rational::solve(&seed, &[guide], &[], &[], None, options).is_err());
    let options = Options {
        max_iterations: 0,
        ..Options::default()
    };
    assert!(rational::solve(&seed, &[guide], &[], &[], None, options).is_err());
    let _ = CurvatureOptions::default();
}
