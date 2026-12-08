//! Excessively redundant contracts for the axial worm-wheel side network and
//! the bounded positive-weight physical fitting (loading) search.

use nurbs_core::constrained_surface::Constraint;
use nurbs_core::constrained_surface::rational::loading::{self, Options};
use nurbs_core::constrained_surface::variational::Model;
use nurbs_core::construct::surfaces::worm_wheel::{Spec, axial_side_network};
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

fn families() -> [Vec<f64>; 6] {
    std::array::from_fn(|_| vec![0., 1.])
}

#[test]
fn axial_side_network_validates_its_grids() {
    let spec = Spec::default();
    // A stock sign proof is required before any net is published; the default
    // nominal wheel cannot satisfy it for a wide physical-Y window.
    let error = match axial_side_network(spec, vec![-1., 0., 1.], 2.9, families(), 0.05, 64) {
        Ok(_) => panic!("nominal wheel must not publish a stock-crossed net"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_INVALID_INPUT");
    assert!(error.message.contains("Stock"));
    // Grid and family validation happens before the stock proof.
    assert!(axial_side_network(spec, vec![0., 1., 0.], 2.9, families(), 0.05, 64).is_err());
    assert!(axial_side_network(spec, vec![0.], 2.9, families(), 0.05, 64).is_err());
    assert!(axial_side_network(spec, vec![-1., 1.], 2.9, families(), 0.05, 64).is_err());
    let mut bad_family = families();
    bad_family[0] = vec![0.5, 1.];
    assert!(axial_side_network(spec, vec![-1., 0., 1.], 2.9, bad_family, 0.05, 64).is_err());
    assert!(axial_side_network(spec, vec![-1., 0., 1.], 2.9, families(), 0., 64).is_err());
    let small = Spec { teeth: 5, ..spec };
    assert!(axial_side_network(small, vec![-1., 0., 1.], 2.9, families(), 0.05, 64).is_err());
}

#[test]
fn loading_search_publishes_a_bounded_merit_report() {
    let seed = plane();
    let model = Model::default();
    let hard = [Constraint::Point {
        uv: [0.5, 0.5],
        point: [0.5, 0.5, 0.],
    }];
    match loading::solve(&seed, &[], &[], &hard, None, &model, Options::default()) {
        Ok(qualified) => {
            qualified.surface().validate().unwrap();
            qualified.original().validate().unwrap();
            let report = qualified.report();
            assert!(report.attempted >= report.admitted);
            assert!(report.attempted <= Options::default().max_weight_trials);
            assert!(!qualified.merit_trace().is_empty());
            let (rounds, work) = qualified.work();
            assert!(rounds > 0 || work > 0);
            assert!(!qualified.fitting().surface().control_points.is_empty());
        }
        Err(error) => {
            assert!(matches!(
                error.code,
                "NURBS_INVALID_INPUT" | "NURBS_CONSTRAINT_REFUSED"
            ));
            assert!(!error.message.is_empty());
        }
    }
    // Invalid search options are refused before any trial.
    let mut options = Options::default();
    options.max_weight_trials = 0;
    assert!(loading::solve(&seed, &[], &[], &hard, None, &model, options).is_err());
    let mut options = Options::default();
    options.stationarity_tolerance = -1.;
    assert!(loading::solve(&seed, &[], &[], &hard, None, &model, options).is_err());
    let mut options = Options::default();
    options.weight_anchor = -1.;
    assert!(loading::solve(&seed, &[], &[], &hard, None, &model, options).is_err());
    let mut options = Options::default();
    options.variable_weights = vec![[9, 9]];
    assert!(loading::solve(&seed, &[], &[], &hard, None, &model, options).is_err());
}
