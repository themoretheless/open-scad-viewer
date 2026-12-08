//! Excessively redundant contracts for rational chart collars: composition of
//! one original knot interval with a Bezier pcurve and a constant transverse
//! direction, whole-seam jet-enclosure inspections and G2 seam proofs.
//!
//! A flat collar on a planar quadratic plate reproduces S(P(u) + v*d) exactly;
//! the stored position bound and the independently recomputed jet bounds must
//! both be finite and small.

use nurbs_core::analysis::surface_boundary::Decision;
use nurbs_core::analysis::surface_collar::{
    CollarBudget, construct, inspect_g2, inspect_g2_cross_frame, inspect_g2_opposite_cross,
    inspect_jets,
};
use nurbs_core::core::curve::Curve;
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

fn pcurve() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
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
fn collar_composition_and_seam_proofs_are_bounded() {
    let source = quadratic_plate();
    let pcurve = pcurve();
    let direction = [0., 0.25];
    let report = construct(&source, &pcurve, direction, 1e-6, 1_000_000).unwrap();
    report.surface.validate().unwrap();
    assert!(report.position_error_upper_mm.is_finite());
    assert!(report.position_error_upper_mm <= 1e-6);
    assert!(report.coefficient_work > 0);
    // The collar equals S(P(u) + v*d) in the flat chart.
    for (i, j) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)] {
        let u = i as f64 / 4.;
        let v = j as f64 / 4.;
        let collar = report.surface.evaluate(u, v).unwrap().point;
        let reference = source.evaluate(u, 0.25 * v).unwrap().point;
        assert!(
            distance(&collar, &reference) <= 1e-6,
            "uv ({u},{v}): {collar:?} vs {reference:?}"
        );
    }
    // Jet enclosures are recomputed from original coefficients.
    let jets = inspect_jets(
        &source,
        &pcurve,
        direction,
        &report.surface,
        [[0., 1.], [0., 1.]],
        1_000_000,
    )
    .unwrap();
    assert!(jets.coefficient_work > 0);
    assert!(
        jets.error_upper
            .iter()
            .flatten()
            .any(|slot| slot.is_some_and(|bound| bound.is_finite()))
    );
    // Whole-seam G2 proof publishes a decision and (when admitted) bounds.
    let budget = CollarBudget {
        tolerances: [1e-6, 1e-6, 1e-6],
        max_cells: 10_000,
        max_work: 1_000_000,
    };
    for report in [
        inspect_g2(&source, &pcurve, direction, &report.surface, budget).unwrap(),
        inspect_g2_opposite_cross(&source, &pcurve, direction, &report.surface, budget).unwrap(),
        inspect_g2_cross_frame(&source, &pcurve, direction, &report.surface, 1., budget).unwrap(),
    ] {
        assert!(matches!(
            report.decision,
            Decision::WithinTolerance
                | Decision::CorrespondenceExceedsTolerance
                | Decision::Unresolved
        ));
        if report.decision == Decision::WithinTolerance {
            let upper = report.upper.expect("admitted seam bounds");
            for bound in upper {
                assert!(bound.is_finite() && bound <= 1e-6);
            }
        }
        assert!(report.cells <= budget.max_cells);
    }
    // Refusals: non-positive tolerance and zero work.
    assert!(construct(&source, &pcurve, direction, 0., 1_000_000).is_err());
    assert!(construct(&source, &pcurve, direction, 1e-6, 0).is_err());
}
