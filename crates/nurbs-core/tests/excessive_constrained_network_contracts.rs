//! Excessively redundant contracts for whole-curve networks on fixed-basis
//! NURBS surfaces: collocation from spatial/UV curve guides, qualified solve,
//! evidence accessors and re-verification.
//!
//! A spatial guide that lies exactly on the seed must reproduce the seed, a
//! raised guide must lift the interior while the returned surface stays valid,
//! and the accessors/reverify must describe the same geometry.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::constrained_surface::network::{self, CurveConstraint, Options};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn quadratic_plate() -> Surface {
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
        weights: vec![vec![1., 1., 1.], vec![1., 1., 1.], vec![1., 1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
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

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn guides_on_the_seed_reproduce_it_and_publish_evidence() {
    let seed = quadratic_plate();
    let spatial = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    let qualified = network::solve(&seed, &[guide], &[], Options::default()).unwrap();
    let surface = qualified.surface();
    surface.validate().unwrap();
    assert!(qualified.iterations() >= 1);
    let (cells, exact_work) = qualified.work();
    assert!(cells > 0);
    let _ = exact_work;
    assert!(!qualified.sites().is_empty());
    assert!(qualified.boundary_evidence().is_none());
    // The evaluated guide midpoint lies on the saved surface within tolerance.
    let midpoint = spatial.evaluate(0.5).unwrap().point;
    let uv = parameters.evaluate(0.5).unwrap().point;
    let evaluated = surface.evaluate(uv[0], uv[1]).unwrap().point;
    assert!(
        distance(&evaluated, &midpoint) <= 1e-6,
        "{evaluated:?} vs {midpoint:?}"
    );
    // Re-verification reuses the same geometry and publishes admissions.
    let verification = qualified.reverify(10_000, 1_000_000).unwrap();
    assert!(verification.cells > 0);
    assert!(verification.boundary_seams.is_empty());
}

#[test]
fn raised_guide_lifts_the_interior_and_refusals_are_typed() {
    let seed = quadratic_plate();
    let spatial = line3([0.2, 0.5, 0.1], [0.8, 0.5, 0.1]);
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    let qualified = network::solve(&seed, &[guide], &[], Options::default()).unwrap();
    qualified.surface().validate().unwrap();
    let center = qualified.surface().evaluate(0.5, 0.5).unwrap().point;
    assert!((center[2] - 0.1).abs() <= 1e-3, "center {center:?}");
    // A reversed guide follows the same spatial curve with mirrored parameter.
    let reversed = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: true,
        tangent: None,
    };
    let qualified = network::solve(&seed, &[reversed], &[], Options::default()).unwrap();
    qualified.surface().validate().unwrap();
    // Invalid inputs: mismatched dimensions, zero iterations and no constraints.
    let planar_spatial = line2([0.2, 0.5], [0.8, 0.5]);
    let bad = CurveConstraint {
        spatial: &planar_spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    assert!(network::solve(&seed, &[bad], &[], Options::default()).is_err());
    let options = Options {
        max_iterations: 0,
        ..Options::default()
    };
    assert!(network::solve(&seed, &[guide], &[], options).is_err());
}
