use nurbs_numerics::distance_bounds::Interval;
use nurbs_numerics::practical_algorithms::*;

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} != {b} (tol {tolerance})");
}

#[test]
fn compensated_sum_recovers_cancellation() {
    let result = compensated_sum(&[1e16, 1.0, -1e16]).unwrap();
    close(result.value, 1.0, 0.0);
    assert!(result.error_bound >= 0.0);
    assert_eq!(compensated_sum(&[]).unwrap().value, 0.0);
}

#[test]
fn pairwise_reduction_is_repeatable_and_accurate() {
    let values = (0..1025).map(|i| 1.0 / (i + 1) as f64).collect::<Vec<_>>();
    let a = deterministic_pairwise_sum(&values).unwrap();
    let b = deterministic_pairwise_sum(&values).unwrap();
    assert_eq!(a, b);
    close(a.value, values.iter().sum(), 1e-12);
}

#[test]
fn stable_norm_avoids_intermediate_overflow_and_underflow() {
    close(
        stable_norm2(&[1e300, 1e300]).unwrap(),
        2.0_f64.sqrt() * 1e300,
        1e284,
    );
    assert_eq!(stable_norm2(&[0.0, 0.0]).unwrap(), 0.0);
    assert!(stable_norm2(&[f64::NAN]).is_err());
}

#[test]
fn online_moments_match_known_population_and_sample_variance() {
    let report = online_moments(&[1.0, 2.0, 3.0, 4.0]).unwrap();
    assert_eq!(report.count, 4);
    close(report.mean, 2.5, 0.0);
    close(report.population_variance, 1.25, 1e-15);
    close(report.sample_variance.unwrap(), 5.0 / 3.0, 1e-15);
    assert_eq!(online_moments(&[7.0]).unwrap().sample_variance, None);
}

#[test]
fn dot_condition_detects_cancellation_and_well_conditioning() {
    close(
        dot_condition_estimate(&[1.0, 2.0], &[3.0, 4.0]).unwrap(),
        1.0,
        1e-14,
    );
    assert_eq!(
        dot_condition_estimate(&[1.0, 1.0], &[1.0, -1.0]).unwrap(),
        f64::INFINITY
    );
}

#[test]
fn scaled_2x2_solve_pivots_and_reports_backward_error() {
    let result = solve_2x2_scaled([[0.0, 2.0], [1.0, 0.0]], [6.0, 2.0]).unwrap();
    close(result.x[0], 2.0, 1e-14);
    close(result.x[1], 3.0, 1e-14);
    assert!(result.normalized_backward_error < 1e-14);
    assert!(result.pivot_ratio > 0.0);
}

#[test]
fn scaled_3x3_solve_handles_large_common_scale() {
    let s = 1e200;
    let a = [
        [3.0 * s, 2.0 * s, -s],
        [2.0 * s, -2.0 * s, 4.0 * s],
        [-s, 0.5 * s, -s],
    ];
    let expected = [1.0, -2.0, 2.0];
    let b = std::array::from_fn(|i| (0..3).map(|j| a[i][j] * expected[j]).sum());
    let result = solve_3x3_scaled(a, b).unwrap();
    for i in 0..3 {
        close(result.x[i], expected[i], 1e-12);
    }
    assert!(result.normalized_backward_error < 1e-13);
}

#[test]
fn backward_error_2x2_distinguishes_exact_and_perturbed_candidates() {
    let a = [[2.0, 1.0], [1.0, 3.0]];
    let b = [5.0, 10.0];
    close(backward_error_2x2(a, [1.0, 3.0], b).unwrap(), 0.0, 0.0);
    assert!(backward_error_2x2(a, [1.0, 3.1], b).unwrap() > 0.01);
}

#[test]
fn line_plane_solve_returns_point_parameter_and_distance_residual() {
    let hit = line_plane_intersection_with_residual(
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        1e-14,
    )
    .unwrap();
    match hit {
        LinePlaneHit::Unique {
            parameter,
            point,
            normalized_residual,
        } => {
            close(parameter, 1.0, 0.0);
            assert_eq!(point, [2.0, 0.0, 0.0]);
            assert!(normalized_residual < 1e-14);
        }
        other => panic!("unexpected hit: {other:?}"),
    }
    assert_eq!(
        line_plane_intersection_with_residual([0.0; 3], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3], 0.0)
            .unwrap(),
        LinePlaneHit::Degenerate
    );
}

#[test]
fn signed_plane_distance_normalizes_nonunit_normals() {
    close(
        point_plane_signed_distance([0.0, 0.0, 6.0], [0.0; 3], [0.0, 0.0, 5.0]).unwrap(),
        6.0,
        1e-15,
    );
    assert!(point_plane_signed_distance([0.0; 3], [0.0; 3], [0.0; 3]).is_err());
}

#[test]
fn interval_hull_tracks_only_observed_extrema() {
    let hull = interval_hull(&[3.0, -2.0, 8.0, 0.0]).unwrap();
    assert_eq!((hull.lo, hull.hi), (-2.0, 8.0));
    assert!(interval_hull(&[]).is_err());
    assert!(interval_hull(&[1.0, f64::INFINITY]).is_err());
}

#[test]
fn interval_polynomial_encloses_linear_polynomial_range() {
    let range = interval_polynomial(&[1.0, 2.0], Interval::new(-1.0, 2.0).unwrap()).unwrap();
    assert!(range.lo <= -1.0 && range.hi >= 5.0);
    assert!(range.hi - range.lo < 6.0 + 1e-14);
}

#[test]
fn interval_affine_map_handles_negative_slope() {
    let range = interval_affine_map(Interval::new(-2.0, 3.0).unwrap(), -2.0, 1.0).unwrap();
    assert!(range.lo <= -5.0 && range.hi >= 5.0);
}

#[test]
fn interval_norm_encloses_box_norm_range() {
    let bounds = interval_norm2_enclosure(&[
        Interval::new(-1.0, 2.0).unwrap(),
        Interval::new(3.0, 4.0).unwrap(),
    ])
    .unwrap();
    assert!(bounds.0 <= 3.0 && bounds.1 >= 20.0_f64.sqrt());
    assert!(bounds.0 >= 0.0);
}

#[test]
fn adaptive_simpson_integrates_polynomial_and_honors_budget() {
    let result =
        adaptive_simpson_quadrature(|x| Ok(x * x * x * x), 0.0, 1.0, 1e-10, 20, 1000).unwrap();
    close(result.value, 0.2, 1e-10);
    assert!(result.converged && result.evaluations >= 5);
    let limited =
        adaptive_simpson_quadrature(|x| Ok((100.0 * x).sin()), 0.0, 1.0, 1e-12, 20, 3).unwrap();
    assert!(!limited.converged);
    assert_eq!(limited.evaluations, 3);
}

#[test]
fn sampled_extrema_are_deterministic_and_include_endpoints() {
    let report = deterministic_sampled_extrema(|x| Ok((x - 0.5).powi(2)), 0.0, 1.0, 5).unwrap();
    assert_eq!(report.minimum, 0.0);
    assert_eq!(report.minimum_at, 0.5);
    assert_eq!(report.maximum, 0.25);
    assert_eq!(report.maximum_at, 0.0); // first maximum wins the tie
    close(report.max_sample_spacing, 0.25, 0.0);
}

#[test]
fn lipschitz_samples_produce_global_enclosure_for_known_function() {
    let range = lipschitz_sampled_bounds(|x| Ok(x), 0.0, 1.0, 3, 1.0).unwrap();
    assert!(range.lo <= 0.0 && range.hi >= 1.0);
    assert!(range.lo >= -0.26 && range.hi <= 1.26);
}

#[test]
fn sign_scan_finds_changes_and_exact_zeros_without_claiming_even_roots() {
    let brackets = scan_sign_change_brackets(|x| Ok(x * (x - 1.0)), 0.0, 2.0, 4).unwrap();
    assert_eq!(brackets.len(), 2);
    assert_eq!(brackets[0].kind, BracketKind::ExactZero);
    assert_eq!(brackets[1].kind, BracketKind::ExactZero);
    let missed_even = scan_sign_change_brackets(|x| Ok((x - 0.3).powi(2)), 0.0, 1.0, 4).unwrap();
    assert!(missed_even.is_empty());
}

#[test]
fn bisection_returns_a_valid_shrunken_bracket_on_convergence() {
    let bracket = ScalarBracket {
        lo: 0.0,
        hi: 2.0,
        f_lo: -2.0,
        f_hi: 2.0,
        kind: BracketKind::SignChange,
    };
    let result = bisection_refine(|x| Ok(x * x - 2.0), bracket, 1e-12, 100).unwrap();
    assert_eq!(result.status, IterationStatus::Converged);
    assert!(result.bracket.hi - result.bracket.lo <= 1e-12);
    assert!(result.bracket.lo <= 2.0_f64.sqrt() && result.bracket.hi >= 2.0_f64.sqrt());
}

#[test]
fn safeguarded_newton_falls_back_when_derivative_is_zero() {
    let bracket = ScalarBracket {
        lo: 0.0,
        hi: 3.0,
        f_lo: -1.0,
        f_hi: 2.0,
        kind: BracketKind::SignChange,
    };
    let result = safeguarded_newton_refine(|x| Ok((x - 1.0, 0.0)), bracket, 1e-12, 100).unwrap();
    assert_eq!(result.status, IterationStatus::Converged);
    assert!(result.safeguarded_steps > 0);
    close(result.root_estimate, 1.0, 1e-12);
}

#[test]
fn residual_history_diagnoses_convergence_stagnation_and_divergence() {
    assert_eq!(
        diagnose_residual_history(&[1.0, 0.1, 1e-8], 1e-6, 1e-3).unwrap(),
        ResidualTrend::Converged
    );
    assert_eq!(
        diagnose_residual_history(&[1.0, 0.5, 0.2], 0.0, 1e-3).unwrap(),
        ResidualTrend::Progressing
    );
    assert_eq!(
        diagnose_residual_history(&[1.0, 1.0, 1.0], 0.0, 1e-3).unwrap(),
        ResidualTrend::Stagnating
    );
    assert_eq!(
        diagnose_residual_history(&[1.0, 1.2, 1.5], 0.0, 1e-3).unwrap(),
        ResidualTrend::Diverging
    );
}

#[test]
fn normalized_residual_rms_uses_each_component_scale() {
    close(
        normalized_residual_rms(&[3.0, 4.0], &[3.0, 2.0]).unwrap(),
        (2.5_f64).sqrt(),
        1e-15,
    );
    assert!(normalized_residual_rms(&[1.0], &[0.0]).is_err());
}

#[test]
fn convergence_assessment_preserves_individual_criteria() {
    assert_eq!(
        assess_iteration_convergence(1e-9, 1e-8, 1e-9, 10.0, 1e-8).unwrap(),
        AcceptanceStatus::ResidualAndStep
    );
    assert_eq!(
        assess_iteration_convergence(1e-9, 1e-8, 1.0, 10.0, 1e-8).unwrap(),
        AcceptanceStatus::ResidualOnly
    );
    assert_eq!(
        assess_iteration_convergence(1.0, 1e-8, 1e-9, 10.0, 1e-8).unwrap(),
        AcceptanceStatus::StepOnly
    );
    assert_eq!(
        assess_iteration_convergence(1.0, 1e-8, 1.0, 10.0, 1e-8).unwrap(),
        AcceptanceStatus::NotConverged
    );
}

#[test]
fn fixed_point_solver_reports_convergence_and_budget_exhaustion() {
    let result = fixed_point_solve(&[1.0], &[1.0], 1e-12, 100, |x| {
        Ok(vec![0.5 * (x[0] + 2.0 / x[0])])
    })
    .unwrap();
    assert_eq!(result.status, IterationStatus::Converged);
    close(result.iterate[0], 2.0_f64.sqrt(), 1e-12);
    let limited =
        fixed_point_solve(&[0.0], &[1.0], 1e-20, 2, |x| Ok(vec![0.5 * x[0] + 1.0])).unwrap();
    assert_eq!(limited.status, IterationStatus::BudgetExhausted);
    assert_eq!(limited.iterations, 2);
}

#[test]
fn mixed_tolerance_uses_larger_absolute_or_relative_component() {
    close(scaled_tolerance(1e-8, 1e-6, 100.0).unwrap(), 1e-4, 1e-18);
    close(scaled_tolerance(1e-2, 1e-6, 100.0).unwrap(), 1e-2, 0.0);
    assert!(scaled_tolerance(-1.0, 0.0, 0.0).is_err());
}
