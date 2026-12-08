//! Excessively redundant contracts for unknown-UV guide solving on an
//! original planar support: inferred pcurves, hard point constraints, proof
//! refusals and option validation.

use nurbs_core::constrained_surface::Constraint;
use nurbs_core::constrained_surface::unparameterized::{self, Continuity, Guide, Options};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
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

#[test]
fn on_surface_guides_are_admitted_with_hard_points() {
    let seed = plane();
    let on_surface = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let guides = [Guide {
        spatial: &on_surface,
        continuity: Continuity::Position,
    }];
    let hard = [Constraint::Point {
        uv: [0.5, 0.5],
        point: [0.5, 0.5, 0.],
    }];
    let qualified =
        unparameterized::solve(&seed, &guides, &hard, None, Options::default()).unwrap();
    qualified.surface().validate().unwrap();
    qualified.original().validate().unwrap();
    assert!(qualified.rounds() >= 1);
    assert!(qualified.inversions() > 0);
    let (rounds, constraints) = qualified.work();
    assert!(rounds > 0);
    assert!(constraints > 0 || rounds > 0);
    let network = qualified.network();
    assert!(!network.surface().control_points.is_empty());
    // An empty scene is refused with a typed constraint error.
    let error = match unparameterized::solve(&seed, &[], &[], None, Options::default()) {
        Ok(_) => panic!("empty guide scene must be refused"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
    // An off-surface (crossing) guide cannot be admitted.
    let crossing = line3([0.5, 0.5, 1.], [0.5, 0.5, 2.]);
    let guides = [Guide {
        spatial: &crossing,
        continuity: Continuity::Position,
    }];
    let error = match unparameterized::solve(&seed, &guides, &[], None, Options::default()) {
        Ok(_) => panic!("off-surface guide must be refused"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
    // Invalid options are refused before any work.
    let guides = [Guide {
        spatial: &on_surface,
        continuity: Continuity::Position,
    }];
    for options in [
        Options {
            max_rounds: 0,
            ..Options::default()
        },
        Options {
            max_segments: 0,
            ..Options::default()
        },
        Options {
            inversion_iterations: 0,
            ..Options::default()
        },
    ] {
        assert!(unparameterized::solve(&seed, &guides, &hard, None, options).is_err());
    }
    // A periodic seed is refused.
    let mut periodic = plane();
    periodic.periodic_u = true;
    assert!(unparameterized::solve(&periodic, &guides, &hard, None, Options::default()).is_err());
}
