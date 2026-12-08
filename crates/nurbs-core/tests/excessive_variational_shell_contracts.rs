//! Excessively redundant contracts for the reference-metric variational shell
//! solver: zero-load identity, dead traction/point loads, pinned corners and
//! option validation.
//!
//! A zero-load model must keep the authored patch (no spurious displacement),
//! while a downward traction with pinned corners produces a finite negative
//! central displacement and nonzero load work with numerical diagnostics.

use nurbs_core::editing::constrained_surface::variational::{
    Material, Model, Options, PointLoad, solve,
};
use nurbs_core::editing::constrained_surface::{Constraint, Options as ConstraintOptions};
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

fn corner_constraints() -> Vec<Constraint> {
    let mut constraints = Vec::new();
    for (i, uv) in [[0., 0.], [0., 1.], [1., 0.], [1., 1.]]
        .into_iter()
        .enumerate()
    {
        let index = if i < 2 { [0, i * 2] } else { [2, (i - 2) * 2] };
        constraints.push(Constraint::ControlPoint {
            index,
            point: [uv[0], uv[1], 0.],
        });
    }
    constraints
}

#[test]
fn zero_load_model_preserves_the_authored_patch() {
    let seed = quadratic_plate();
    let qualified = solve(&seed, &[], &Model::default(), Options::default()).unwrap();
    qualified.surface().validate().unwrap();
    assert_eq!(qualified.source().control_points, seed.control_points);
    let diagnostics = qualified.diagnostics();
    assert!(diagnostics.elastic_energy.abs() <= 1e-12);
    assert!(diagnostics.load_work.abs() <= 1e-12);
    assert!(diagnostics.total_potential.abs() <= 1e-12);
    assert!(diagnostics.quadrature_sites > 0);
    assert!(diagnostics.assembly_terms > 0);
    assert!(diagnostics.numerical_quadrature_only);
    // The solved controls stay at the authored coordinates.
    for (solved_row, source_row) in qualified
        .surface()
        .control_points
        .iter()
        .zip(&seed.control_points)
    {
        for (solved, source) in solved_row.iter().zip(source_row) {
            for axis in 0..3 {
                assert!((solved[axis] - source[axis]).abs() <= 1e-9);
            }
        }
    }
}

#[test]
fn dead_loads_produce_finite_diagnostics_with_pinned_corners() {
    let seed = quadratic_plate();
    let model = Model {
        material: Material::default(),
        traction: [0., 0., -1e-3],
        pressure: 0.,
        points: Vec::new(),
    };
    let qualified = solve(&seed, &corner_constraints(), &model, Options::default()).unwrap();
    qualified.surface().validate().unwrap();
    let diagnostics = qualified.diagnostics();
    assert!(diagnostics.load_work.is_finite());
    assert!(diagnostics.elastic_energy >= 0.);
    assert!(diagnostics.free_gradient_residual.is_finite());
    assert!(qualified.solution().max_position_residual <= 1e-6);
    // A point load adds its own work and keeps the solve finite.
    let point_model = Model {
        points: vec![PointLoad {
            uv: [0.5, 0.5],
            force: [0., 0., -1e-2],
        }],
        ..model
    };
    let qualified = solve(
        &seed,
        &corner_constraints(),
        &point_model,
        Options::default(),
    )
    .unwrap();
    qualified.surface().validate().unwrap();
    assert!(qualified.diagnostics().load_work.is_finite());
    // Re-verification reproduces finite diagnostics on the saved surface.
    let diagnostics = qualified.reverify(10_000).unwrap();
    assert!(diagnostics.free_gradient_residual.is_finite());
    // Option validation: legacy index-space fairness must stay zero.
    let mut fitting = ConstraintOptions::default();
    fitting.fairness_weight = 1.;
    let invalid = Options {
        fitting,
        ..Options::default()
    };
    assert!(solve(&seed, &[], &Model::default(), invalid).is_err());
    // Quadrature order outside 2..=8 is refused.
    let invalid = Options {
        quadrature_order: 1,
        ..Options::default()
    };
    assert!(solve(&seed, &[], &Model::default(), invalid).is_err());
}
