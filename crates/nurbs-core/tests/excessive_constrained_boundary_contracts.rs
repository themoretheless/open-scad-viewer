//! Excessively redundant contracts for solving a constrained surface while
//! preserving complete rational boundary jets against a reference.
//!
//! The three locked boundary coefficient layers must remain the reference
//! jets after solving interior constraints, and the seams must be re-qualified;
//! mismatched bases and empty constraint lists follow the documented paths.

use nurbs_core::editing::constrained_surface::{Constraint, Options, boundary};
use nurbs_core::surface::Surface;
use nurbs_core::surface_join::Boundary;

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

fn options() -> Options {
    Options {
        anchor_weight: 1.0,
        fairness_weight: 0.01,
        position_tolerance: 1e-8,
        derivative_tolerance: 1e-8,
        normal_tolerance: 1e-8,
    }
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn locked_boundaries_keep_the_reference_jets() {
    let reference = quadratic_plate();
    let mut seed = reference.clone();
    seed.control_points[1][1][2] = 0.1;
    seed.validate().unwrap();
    let constraints = vec![Constraint::Point {
        uv: [0.5, 0.5],
        point: [0.5, 0.5, 0.],
    }];
    let qualified = boundary::solve_preserving_g2(
        &seed,
        &reference,
        &[Boundary::UMax, Boundary::VMin],
        &constraints,
        options(),
        [1e-8, 1e-6, 1e-6],
        10_000,
    )
    .unwrap();
    let surface = qualified.surface();
    surface.validate().unwrap();
    assert_eq!(
        qualified.reference().control_points,
        reference.control_points
    );
    assert_eq!(qualified.seams().len(), 2);
    // Locked boundary rows must stay the reference jets.
    for v in 0..3 {
        let reference_point = reference.evaluate(1., v as f64 * 0.5).unwrap().point;
        let solved_point = surface.evaluate(1., v as f64 * 0.5).unwrap().point;
        assert!(
            distance(&reference_point, &solved_point) <= 1e-8,
            "uMax v {v}: {reference_point:?} vs {solved_point:?}"
        );
        let reference_point = reference.evaluate(v as f64 * 0.5, 0.).unwrap().point;
        let solved_point = surface.evaluate(v as f64 * 0.5, 0.).unwrap().point;
        assert!(distance(&reference_point, &solved_point) <= 1e-8);
    }
    // The interior point constraint is honored within the reported tolerance.
    let solution = qualified.solution();
    assert!(solution.max_position_residual <= 1e-8);
    let center = surface.evaluate(0.5, 0.5).unwrap().point;
    assert!(
        distance(&center, &[0.5, 0.5, 0.]) <= 1e-6,
        "center {center:?}"
    );
}

#[test]
fn empty_constraints_keep_the_seed_and_locks() {
    let reference = quadratic_plate();
    let qualified = boundary::solve_preserving_g2(
        &reference,
        &reference,
        &[Boundary::VMax],
        &[],
        options(),
        [1e-8, 1e-6, 1e-6],
        10_000,
    )
    .unwrap();
    qualified.surface().validate().unwrap();
    assert_eq!(qualified.seams().len(), 1);
    for u in 0..3 {
        let u = u as f64 * 0.5;
        let reference_point = reference.evaluate(u, 1.).unwrap().point;
        let solved_point = qualified.surface().evaluate(u, 1.).unwrap().point;
        assert!(distance(&reference_point, &solved_point) <= 1e-8);
    }
    // A mismatched reference basis is refused.
    let mismatched = {
        let mut surface = reference.clone();
        surface.degree_u = 1;
        surface.knots_u = vec![0., 0., 1., 1.];
        surface.control_points = vec![
            surface.control_points[0].clone(),
            surface.control_points[2].clone(),
        ];
        surface.weights = vec![surface.weights[0].clone(), surface.weights[2].clone()];
        surface
    };
    let error = match boundary::solve_preserving_g2(
        &reference,
        &mismatched,
        &[Boundary::UMax],
        &[],
        options(),
        [1e-8, 1e-6, 1e-6],
        10_000,
    ) {
        Ok(_) => panic!("mismatched reference basis must be refused"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
}
