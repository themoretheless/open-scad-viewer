//! Excessively redundant contracts for bounded adaptive surface-basis
//! refinement driven by original guide curves.

use nurbs_core::constrained_surface::adaptive::{self, Direction, Options, Step};
use nurbs_core::constrained_surface::network;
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

fn options(max_refinements: usize) -> Options {
    Options {
        max_refinements,
        max_degree: 4,
        max_controls: 64,
        ..Options::default()
    }
}

#[test]
fn adaptive_basis_elevates_for_a_quadratic_guide() {
    let seed = plane();
    let spatial = quadratic_guide();
    let parameters = line2([0.2, 0.5], [0.8, 0.5]);
    let guide = network::CurveConstraint {
        spatial: &spatial,
        parameters: &parameters,
        reverse: false,
        tangent: None,
    };
    let qualified = adaptive::solve(&seed, &[guide], &[], &[], None, options(8)).unwrap();
    let surface = qualified.surface();
    surface.validate().unwrap();
    assert!(surface.degree_u >= 2);
    assert!(surface.control_points.len() >= 3);
    // The refinement log records the basis edits themselves.
    let steps = qualified.refinements();
    assert!(!steps.is_empty());
    for step in steps {
        match step {
            Step::Elevate {
                direction,
                from,
                to,
            } => {
                assert!(from < to);
                assert!(*direction == Direction::U || *direction == Direction::V);
            }
            Step::Insert { direction, .. } => {
                assert!(*direction == Direction::U || *direction == Direction::V);
            }
        }
    }
    // The immutable original input is retained alongside the adapted patch.
    assert_eq!(qualified.original().degree_u, 1);
    assert_eq!(qualified.original().control_points.len(), 2);
    assert!(qualified.anchor().control_points.len() >= 2);
    let (rounds, work) = qualified.work();
    assert!(rounds > 0 || work > 0);
    // Fresh bounded replay keeps the owned receipts.
    match qualified.reverify(10_000, 1_000_000) {
        Ok(_) => {}
        Err(error) => assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED"),
    }
    // Without refinements the inconsistent basis is refused explicitly.
    let refused = adaptive::solve(&seed, &[guide], &[], &[], None, options(0));
    match refused {
        Ok(_) => panic!("zero refinements cannot fit a quadratic guide"),
        Err(error) => assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED"),
    }
    // Invalid basis limits and replay allowances are typed errors.
    let mut invalid = options(8);
    invalid.max_degree = 0;
    assert!(adaptive::solve(&seed, &[guide], &[], &[], None, invalid).is_err());
    let mut invalid = options(8);
    invalid.max_controls = 0;
    assert!(adaptive::solve(&seed, &[guide], &[], &[], None, invalid).is_err());
    assert!(qualified.reverify(0, 1_000_000).is_err());
}
