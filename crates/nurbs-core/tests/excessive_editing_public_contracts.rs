//! Excessively redundant contracts for the public editing lane: curve
//! extension (analytic terminal continuation), direct point dragging, exact
//! linear simplification, rational weight edits and curvature fairing.
//!
//! Extensions are checked against the analytic continuation laws (line stays on
//! its line, circle keeps its radius and tangent), direct edits against the
//! prescribed target points and residuals, simplification against the retained
//! parameterized definition, weight edits against aliasing rules, and fairing
//! against the energy monotonicity/endpoint pinning contract.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::curve_extension::{Continuity, End, STABILITY_GROWTH_LIMIT, extend_curve};
use nurbs_core::editing::direct_edit::{DragConstraint, drag_curve_points_report};
use nurbs_core::editing::fairing::{
    FairingEnergy, curvature_comb_samples, curve_torsion_at, fair_curve_report,
    measure_fairness_report,
};
use nurbs_core::editing::linear_simplification;
use nurbs_core::editing::weight_edit;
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

fn cubic_curve() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn quarter_circle(radius: f64) -> Curve {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![radius, 0., 0.],
            vec![radius, radius, 0.],
            vec![0., radius, 0.],
        ],
        weights: vec![1., w, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn bilinear_patch() -> Surface {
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

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn line_and_circle_extensions_follow_the_analytic_continuation() {
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let report = extend_curve(&line, End::Stop, 1., Continuity::G1).unwrap();
    report.curve.validate().unwrap();
    assert!(report.stable);
    assert!(report.extrapolation_growth <= STABILITY_GROWTH_LIMIT + 1e-12);
    let domain = report.curve.domain();
    assert!(domain[0] <= line.domain()[0] + 1e-12);
    assert!(domain[1] > line.domain()[1] + 0.5, "domain {domain:?}");
    // The joint point and tangent match the original end.
    let joint = line.domain()[1];
    let original_end = line.evaluate(joint).unwrap();
    let extended_joint = report.curve.evaluate(joint).unwrap();
    assert!(distance(&original_end.point, &extended_joint.point) <= 1e-12);
    let d1_original = original_end.d1.unwrap();
    let d1_extended = extended_joint.d1.unwrap();
    for axis in 0..3 {
        assert!((d1_original[axis] - d1_extended[axis]).abs() <= 1e-9);
    }
    // The extension of a line stays on the line.
    let extended_point = report.curve.evaluate(domain[1]).unwrap().point;
    assert!((extended_point[1]).abs() <= 1e-9);
    assert!((extended_point[2]).abs() <= 1e-9);
    assert!(extended_point[0] > 1.5);
    // Start extension moves the leading domain end backwards.
    let report = extend_curve(&line, End::Start, 0.5, Continuity::G1).unwrap();
    report.curve.validate().unwrap();
    assert!(report.curve.domain()[0] < line.domain()[0] - 0.1);
    // A circle quarter keeps its radius and tangent across a G2 extension.
    let circle = quarter_circle(2.);
    let report = extend_curve(&circle, End::Stop, 0.2, Continuity::G2).unwrap();
    report.curve.validate().unwrap();
    assert!(report.stable);
    let domain = report.curve.domain();
    for step in 0..=8 {
        let u = 0.9 + 0.1 * step as f64 / 8.;
        if u > domain[1] {
            continue;
        }
        let point = report.curve.evaluate(u).unwrap().point;
        let radius = (point[0] * point[0] + point[1] * point[1]).sqrt();
        assert!((radius - 2.).abs() <= 1e-6, "radius {radius} at {u}");
    }
    // Refusals: periodic, non-positive and non-finite lengths.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    periodic.validate().unwrap();
    assert!(extend_curve(&periodic, End::Stop, 1., Continuity::G1).is_err());
    assert!(extend_curve(&line, End::Stop, 0., Continuity::G1).is_err());
    assert!(extend_curve(&line, End::Stop, f64::NAN, Continuity::G1).is_err());
}

#[test]
fn direct_edit_hits_every_drag_target() {
    let curve = cubic_curve();
    let constraints = [DragConstraint {
        parameter: 0.5,
        target: curve
            .evaluate(0.5)
            .unwrap()
            .point
            .iter()
            .enumerate()
            .map(|(axis, value)| value + if axis == 2 { 0.3 } else { 0. })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap(),
    }];
    let report = drag_curve_points_report(&curve, &constraints).unwrap();
    report.curve.validate().unwrap();
    assert!(report.max_control_displacement > 0.);
    assert!(report.residual <= 1e-9, "residual {}", report.residual);
    assert!(report.min_singular_value > 0.);
    let moved = report.curve.evaluate(0.5).unwrap().point;
    let target = curve.evaluate(0.5).unwrap().point;
    assert!((moved[0] - target[0]).abs() <= 1e-8);
    assert!((moved[1] - target[1]).abs() <= 1e-8);
    assert!((moved[2] - target[2] - 0.3).abs() <= 1e-8);
    // Two independent drags are both satisfied.
    let second = DragConstraint {
        parameter: 0.25,
        target: curve
            .evaluate(0.25)
            .unwrap()
            .point
            .iter()
            .enumerate()
            .map(|(axis, value)| value + if axis == 1 { 0.2 } else { 0. })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap(),
    };
    let first_again = DragConstraint {
        parameter: 0.5,
        target: curve
            .evaluate(0.5)
            .unwrap()
            .point
            .iter()
            .enumerate()
            .map(|(axis, value)| value + if axis == 2 { 0.3 } else { 0. })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap(),
    };
    let report = drag_curve_points_report(&curve, &[first_again, second]).unwrap();
    assert!(report.residual <= 1e-9);
    // Refusals: no constraints, out-of-domain parameter, periodic, 2D.
    assert!(drag_curve_points_report(&curve, &[]).is_err());
    let out = DragConstraint {
        parameter: 2.,
        target: [0., 0., 0.],
    };
    assert!(drag_curve_points_report(&curve, &[out]).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let flat = DragConstraint {
        parameter: 0.5,
        target: [0., 0., 0.],
    };
    assert!(drag_curve_points_report(&planar, &[flat]).is_err());
}

#[test]
fn exact_linear_simplification_retains_the_parameter_law() {
    // The middle control is exactly collinear in (parameter, coordinate)
    // space, so it is redundant.
    let redundant = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    redundant.validate().unwrap();
    let report = linear_simplification::simplify(&redundant, 1_000_000).unwrap();
    assert!(report.complete);
    assert_eq!(report.removed_source_controls, vec![1]);
    assert_eq!(report.retained_source_controls, vec![0, 2]);
    report.curve.validate().unwrap();
    for step in 0..=16 {
        let u = step as f64 / 16.;
        assert!(
            distance(
                &redundant.evaluate(u).unwrap().point,
                &report.curve.evaluate(u).unwrap().point
            ) <= 1e-15
        );
    }
    // A genuinely bent degree-one curve keeps its controls.
    let bent = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0.5, 0.], vec![1., 0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    bent.validate().unwrap();
    let report = linear_simplification::simplify(&bent, 1_000_000).unwrap();
    assert!(report.removed_source_controls.is_empty());
    assert_eq!(report.curve.control_points, bent.control_points);
    // Refusals: higher degree, periodic storage and empty budgets.
    assert!(linear_simplification::simplify(&cubic_curve(), 1_000_000).is_err());
    assert!(linear_simplification::simplify(&redundant, 0).is_err());
}

#[test]
fn weight_edits_follow_alias_and_validation_rules() {
    let curve = cubic_curve();
    let edited = weight_edit::curve(&curve, &[(1, 2.5)]).unwrap();
    edited.validate().unwrap();
    assert_eq!(edited.weights[1], 2.5);
    assert_eq!(edited.control_points, curve.control_points);
    assert_eq!(edited.knots, curve.knots);
    assert_eq!(edited.degree, curve.degree);
    // Refusals: out of range, duplicate logical entries, invalid weight.
    assert!(weight_edit::curve(&curve, &[(9, 1.)]).is_err());
    assert!(weight_edit::curve(&curve, &[(1, 2.), (1, 3.)]).is_err());
    assert!(weight_edit::curve(&curve, &[(1, 0.)]).is_err());
    assert!(weight_edit::curve(&curve, &[]).is_err());
    // Periodic aliases update the seam copy together.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    periodic.validate().unwrap();
    let edited = weight_edit::curve(&periodic, &[(0, 2.)]).unwrap();
    assert_eq!(edited.weights[0], 2.);
    assert_eq!(edited.weights[4], 2.);
    // Surface edits keep controls and update the selected tensor weight.
    let surface = bilinear_patch();
    let edited = weight_edit::surface(&surface, &[(0, 1, 3.)]).unwrap();
    edited.validate().unwrap();
    assert_eq!(edited.weights[0][1], 3.);
    assert_eq!(edited.control_points, surface.control_points);
    assert!(weight_edit::surface(&surface, &[(3, 0, 1.)]).is_err());
    assert!(weight_edit::surface(&surface, &[(0, 1, -1.)]).is_err());
    assert!(weight_edit::surface(&surface, &[]).is_err());
}

#[test]
fn fairing_measurements_and_curve_fairing_follow_the_contract() {
    let circle = quarter_circle(2.);
    let samples = curvature_comb_samples(&circle, 9, 1.);
    assert_eq!(samples.len(), 9);
    for (base, tip, kappa) in &samples {
        assert!(kappa.is_finite());
        assert!((kappa - 0.5).abs() <= 1e-6, "circle curvature {kappa}");
        let base_distance = (base[0] * base[0] + base[1] * base[1]).sqrt();
        assert!((base_distance - 2.).abs() <= 1e-9);
        let tooth = distance(base, tip);
        assert!((tooth - 0.5).abs() <= 1e-6, "comb tooth {tooth}");
    }
    // Degenerate sampling requests produce an empty comb, never a panic.
    assert!(curvature_comb_samples(&circle, 0, 1.).is_empty());
    assert!(curvature_comb_samples(&circle, 5, f64::NAN).is_empty());
    // Planar curves have zero torsion; unresolved requests are typed errors.
    let torsion = curve_torsion_at(&circle, 0.5).unwrap();
    assert!(torsion.abs() <= 1e-6, "planar torsion {torsion}");
    // A bending fairness measurement reports both energies equal.
    let report = measure_fairness_report(&cubic_curve(), 16).unwrap();
    assert!((report.energy_before - report.energy_after).abs() <= 1e-15);
    assert!(report.max_curvature[0].is_finite() && report.max_curvature[1].is_finite());
    assert!(report.max_curvature[0] <= report.max_curvature[1]);
    assert_eq!(report.comb_samples.len(), 16);
    assert!(measure_fairness_report(&cubic_curve(), 1).is_err());
    // Fairing a clamped cubic does not increase the bending energy and keeps
    // the end control points pinned.
    let curve = cubic_curve();
    let faired = fair_curve_report(&curve, FairingEnergy::Bending, true, false).unwrap();
    faired.curve.validate().unwrap();
    assert!(faired.energy_after <= faired.energy_before + 1e-9);
    assert_eq!(faired.curve.control_points[0], curve.control_points[0]);
    let last = curve.control_points.len() - 1;
    assert_eq!(
        faired.curve.control_points[last],
        curve.control_points[last]
    );
    assert!((faired.curve.control_points[1][0] - curve.control_points[1][0]).abs() <= 1e-12);
    assert!(fair_curve_report(&curve, FairingEnergy::Bending, false, false).is_ok());
    // Periodic curves are outside the fairing lane.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    assert!(fair_curve_report(&periodic, FairingEnergy::Bending, false, false).is_err());
}
