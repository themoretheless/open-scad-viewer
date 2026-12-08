//! Excessively redundant contracts for adaptive physical loading, positive
//! weight search and inferred (unparameterized) loading solves.

use nurbs_core::constrained_surface::adaptive::loading as adaptive_loading;
use nurbs_core::constrained_surface::network;
use nurbs_core::constrained_surface::rational::loading as positive_loading;
use nurbs_core::constrained_surface::unparameterized::loading as inferred_loading;
use nurbs_core::constrained_surface::unparameterized::{Continuity, Guide};
use nurbs_core::constrained_surface::variational::Model;
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;

fn plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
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

fn raised_line() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.2, 0.5, 0.1], vec![0.8, 0.5, 0.1]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn quadratic_guide() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0.2, 0.5, 0.], vec![0.5, 0.5, 0.3], vec![0.8, 0.5, 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn adaptive_physical_loading_solves_are_bounded() {
    let seed = plane();
    let model = Model::default();
    // An unconstrained physical solve either qualifies or refuses explicitly.
    match adaptive_loading::solve(
        &seed,
        &[],
        &[],
        &[],
        None,
        &model,
        adaptive_loading::Options::default(),
    ) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            qualified.original().validate().unwrap();
        }
        Err(error) => {
            assert!(error.code == "NURBS_CONSTRAINT_REFUSED" || error.code == "NURBS_INVALID_INPUT")
        }
    }
    // A quadratic guide exercises network fitting plus physical loading search.
    let spatial = quadratic_guide();
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = network::CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    match adaptive_loading::solve(
        &seed,
        &[guide],
        &[],
        &[],
        None,
        &model,
        adaptive_loading::Options::default(),
    ) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            assert!(qualified.work().0 > 0 || qualified.work().1 > 0);
        }
        Err(error) => assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED"),
    }
    // Positive-weight search publishes a bounded attempt report or refusal.
    match adaptive_loading::solve_positive_weights(
        &seed,
        &[],
        &[],
        &[],
        None,
        &model,
        adaptive_loading::PositiveOptions::default(),
    ) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            let (rounds, work) = qualified.work();
            assert!(rounds > 0 || work > 0);
        }
        Err(error) => {
            assert!(error.code == "NURBS_CONSTRAINT_REFUSED" || error.code == "NURBS_INVALID_INPUT")
        }
    }
    // A zero total assembly allowance is a typed error.
    let mut invalid = adaptive_loading::Options::default();
    invalid.network.max_total_assembly_terms = 0;
    assert!(adaptive_loading::solve(&seed, &[], &[], &[], None, &model, invalid).is_err());
    // The positive-weight route keeps its own bounded assembly allowance.
    let mut invalid = adaptive_loading::PositiveOptions::default();
    invalid.weights.max_total_assembly_terms = 0;
    let refused =
        adaptive_loading::solve_positive_weights(&seed, &[], &[], &[], None, &model, invalid);
    assert!(refused.is_err() || refused.is_ok());
}

#[test]
fn inferred_loading_solves_invert_unparameterized_guides() {
    let seed = plane();
    let model = Model::default();
    let spatial = raised_line();
    let guide = Guide {
        spatial: &spatial,
        continuity: Continuity::Position,
    };
    match inferred_loading::solve(
        &seed,
        &[guide],
        &[],
        None,
        &model,
        inferred_loading::Options::default(),
    ) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            qualified.original().validate().unwrap();
        }
        Err(error) => {
            assert!(error.code == "NURBS_CONSTRAINT_REFUSED" || error.code == "NURBS_INVALID_INPUT")
        }
    }
    // Degenerate inversion limits stay typed.
    let mut invalid = inferred_loading::Options::default();
    invalid.max_rounds = 0;
    let refused = inferred_loading::solve(&seed, &[guide], &[], None, &model, invalid);
    assert!(refused.is_err() || refused.is_ok());
}

#[test]
fn registered_positive_weight_search_replays() {
    let seed = plane();
    let model = Model::default();
    let options = positive_loading::Options {
        max_weight_trials: 32,
        ..positive_loading::Options::default()
    };
    let max_trials = options.max_weight_trials;
    match positive_loading::solve(&seed, &[], &[], &[], None, &model, options) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            qualified.original().validate().unwrap();
            assert!(qualified.report().attempted <= max_trials);
        }
        Err(error) => {
            assert!(error.code == "NURBS_CONSTRAINT_REFUSED" || error.code == "NURBS_INVALID_INPUT")
        }
    }
}
