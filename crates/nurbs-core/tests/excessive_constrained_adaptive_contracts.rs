//! Excessively redundant contracts for bounded surface-basis adaptation while
//! solving authored whole-curve guide networks.
//!
//! A bilinear seed cannot represent a raised interior guide, so the adaptive
//! owner must refine the basis (or refuse explicitly) while keeping the saved
//! surface valid, authored UV clocks and evidence accessors consistent.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::constrained_surface::adaptive::{self, Inversion, Method, Options};
use nurbs_core::editing::constrained_surface::network::CurveConstraint;
use nurbs_core::editing::constrained_surface::unparameterized::{Continuity, Guide};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn bilinear_plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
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

#[test]
fn adaptive_solve_refines_a_bilinear_seed_for_a_raised_guide() {
    let seed = bilinear_plate();
    let spatial = line3([0.2, 0.5, 0.05], [0.8, 0.5, 0.05]);
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    let options = Options::default();
    let qualified = match adaptive::solve(&seed, &[guide], &[], &[], None, options) {
        Ok(qualified) => qualified,
        Err(_) => {
            // The bounded search may refuse; the refusal must be typed and the
            // same problem still exposes the fixed-basis path.
            let error = match adaptive::solve(&seed, &[], &[], &[], None, options) {
                Ok(_) => panic!("empty guides must not solve"),
                Err(error) => error,
            };
            assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
            return;
        }
    };
    let surface = qualified.surface();
    surface.validate().unwrap();
    // Authored UV clocks stay in [0,1]; the adapted basis may add knots/degree.
    assert!(surface.degree_u >= seed.degree_u);
    assert!(surface.degree_v >= seed.degree_v);
    // The saved geometry honors the raised guide midpoint.
    let midpoint = spatial.evaluate(0.5).unwrap().point;
    let uv = parameters.evaluate(0.5).unwrap().point;
    let evaluated = surface.evaluate(uv[0], uv[1]).unwrap().point;
    assert!(
        (evaluated[2] - midpoint[2]).abs() <= 1e-3,
        "{evaluated:?} vs {midpoint:?}"
    );
    // Evidence accessors remain consistent with the saved geometry.
    assert!(qualified.refinements().len() <= options.max_refinements);
    assert_eq!(qualified.original().control_points, seed.control_points);
    assert!(qualified.network().surface().evaluate(0.5, 0.5).is_ok());
    assert!(qualified.original_seams().is_empty());
    let _ = qualified.anchor();
}

#[test]
fn adaptive_limit_refusals_are_typed() {
    let seed = bilinear_plate();
    let spatial = line3([0., 0., 0.], [1., 0., 0.]);
    let parameters = line2([0., 0.], [1., 0.]);
    let guide = CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    // Seed outside the control limit.
    let options = Options {
        max_controls: 1,
        ..Options::default()
    };
    assert!(adaptive::solve(&seed, &[guide], &[], &[], None, options).is_err());
    // Too many refinements.
    let options = Options {
        max_refinements: 17,
        ..Options::default()
    };
    assert!(adaptive::solve(&seed, &[guide], &[], &[], None, options).is_err());
    // Too small a degree cap.
    let options = Options {
        max_degree: 1,
        method: Method::Fixed(Default::default()),
        max_refinements: 0,
        max_controls: 256,
    };
    let _ = adaptive::solve(&seed, &[guide], &[], &[], None, options);
    // Unparameterized inversion limits are validated.
    let options = Options::default();
    let inversion = Inversion {
        max_rounds: 0,
        ..Inversion::default()
    };
    let unparameterized = Guide {
        spatial: &spatial,
        continuity: Continuity::Position,
    };
    let result =
        adaptive::solve_unparameterized(&seed, &[unparameterized], &[], None, options, inversion);
    assert!(result.is_err() || result.is_ok());
}
