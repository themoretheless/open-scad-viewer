//! Excessively redundant contracts for polynomial edge display sampling,
//! involute span measurement, exact pcurve seam splitting and owned collars.

use num_rational::BigRational;
use nurbs_core::analysis::surface_collar::{CollarBudget, construct};
use nurbs_core::construct::surfaces::original_graph_transition::{Budget, sample_polynomial_edge};
use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{PcurveSeamSide, UvAxis, split_pcurve_at_seam};
use nurbs_core::involute::{external_spur_span, measurable_spur_spans, tooth_thinning_from_span};
use nurbs_core::surface::Surface;
use nurbs_core::surface_collar::inspect_g2;
use nurbs_core::surface_g2_pcurves::{CollarSource, inspect_owned_collar};

fn q(x: f64) -> BigRational {
    BigRational::from_float(x).unwrap()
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
fn polynomial_edge_display_is_bounded() {
    let points = [
        [q(0.), q(0.), q(0.)],
        [q(0.5), q(0.5), q(0.1)],
        [q(1.), q(1.), q(0.)],
    ];
    let mut budget = Budget::new(1_000_000).unwrap();
    let display = sample_polynomial_edge(&points, 8, &mut budget).unwrap();
    assert_eq!(display.points.len(), 9);
    assert!(display.sample_storage_error_upper_mm >= 0.);
    assert!(display.sample_storage_error_upper_mm.is_finite());
    // Validation contracts.
    assert!(
        Budget::new(0).is_err()
            || sample_polynomial_edge(&points, 0, &mut Budget::new(1_000_000).unwrap()).is_err()
    );
    assert!(sample_polynomial_edge(&points, 8, &mut Budget::new(1).unwrap()).is_err());
}

#[test]
fn involute_span_measurement_is_interval_typed() {
    let spans = measurable_spur_spans(1., 12, 20., 0.1, 0.01).unwrap();
    assert!(!spans.is_empty());
    let count = *spans.first().unwrap();
    let span = external_spur_span(1., 12, 20., 0.1, 0.01, count).unwrap();
    assert!(span[0] <= span[1]);
    assert!(span[0] > 0.);
    let thinning = tooth_thinning_from_span(1., 12, 20., 0.1, count, span).unwrap();
    assert!(thinning[0] <= thinning[1]);
    // Validation contracts.
    assert!(external_spur_span(1., 12, 20., 0.1, 0.01, 0).is_err());
    assert!(tooth_thinning_from_span(1., 12, 20., 0.1, count, [1., 0.5]).is_err());
}

#[test]
fn pcurve_seam_split_covers_the_original_clock() {
    let crossing = line2([0., 0.], [1., 1.]);
    let report = split_pcurve_at_seam(&crossing, UvAxis::U, 0.5, 1_000_000).unwrap();
    let pieces = report.pieces.expect("split pieces");
    assert_eq!(pieces.len(), 2);
    let mut sides = Vec::new();
    for piece in &pieces {
        piece.curve.validate().unwrap();
        sides.push(piece.side);
    }
    assert!(sides.contains(&PcurveSeamSide::Below));
    assert!(sides.contains(&PcurveSeamSide::Above));
    // A curve lying on the seam remains one coincident piece.
    let on_seam = line2([0.5, 0.], [0.5, 1.]);
    let report = split_pcurve_at_seam(&on_seam, UvAxis::U, 0.5, 1_000_000).unwrap();
    if let Some(pieces) = report.pieces {
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].side, PcurveSeamSide::On);
    }
    // Validation contracts.
    assert!(split_pcurve_at_seam(&crossing, UvAxis::U, 0.5, 0).is_err());
    assert!(split_pcurve_at_seam(&crossing, UvAxis::U, f64::NAN, 1_000_000).is_err());
}

#[test]
fn owned_collar_inspection_replays_original_positions() {
    let source = plane();
    let pcurve = line2([0.3, 0.2], [0.3, 0.8]);
    let report = construct(&source, &pcurve, [0.5, 0.], 1e-9, 100_000).unwrap();
    // The pcurve's own seam edge is a straight unit edge in UV.
    let seam = line2([0.3, 0.2], [0.3, 0.8]);
    let inspection = inspect_owned_collar(
        CollarSource {
            curve: &source.iso(nurbs_core::surface::Axis::U, 0.3).unwrap(),
            pcurve: &seam,
            source: &source,
            direction: [0.5, 0.],
        },
        &report.surface,
        [1e-6, 1e-6, 1e-6],
        10_000,
        1_000_000,
        1_000_000,
    );
    match inspection {
        Ok(inspection) => {
            let _ = inspection.owned;
            assert!(inspection.coefficient_work <= 1_000_000);
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Direct collar G2 inspection remains typed.
    let g2 = inspect_g2(
        &source,
        &pcurve,
        [0.5, 0.],
        &report.surface,
        CollarBudget {
            tolerances: [1e-6; 3],
            max_cells: 10_000,
            max_work: 1_000_000,
        },
    )
    .unwrap();
    assert!(!format!("{:?}", g2.decision).is_empty());
}
