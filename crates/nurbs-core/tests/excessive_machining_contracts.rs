//! Excessively redundant contracts for outside-contour machining pass
//! generation: nested offset passes with original-boundary clearance.

use nurbs_core::core::curve::Curve;
use nurbs_core::offset::machining::{Limits, Spec, Stop, generate};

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

fn square_contour() -> Vec<Curve> {
    vec![
        line2([-1., -1.], [1., -1.]),
        line2([1., -1.], [1., 1.]),
        line2([1., 1.], [-1., 1.]),
        line2([-1., 1.], [-1., -1.]),
    ]
}

fn spec(passes: usize) -> Spec {
    Spec {
        tool_radius: 0.25,
        stock_allowance: 0.1,
        stepover: 0.2,
        passes,
        tolerance: 1e-3,
    }
}

#[test]
fn nested_passes_are_clearance_qualified() {
    let contour = square_contour();
    let report = generate(&contour, spec(3), Limits::default()).unwrap();
    assert_eq!(report.stop, Stop::Complete);
    let paths = report.paths.expect("qualified machining plan");
    assert_eq!(paths.len(), 3);
    assert_eq!(report.qualified_passes, 3);
    for pass in &paths {
        assert!(!pass.curves.is_empty());
        for curve in &pass.curves {
            curve.validate().unwrap();
        }
        assert!(pass.offset_distance > 0.);
        assert!(pass.source_offset_error_upper >= 0.);
        assert!(pass.nominal_offset_error_upper >= 0.);
        let clearance = pass.minimum_clearance_bounds;
        assert!(clearance[0] <= clearance[1]);
        assert!(pass.outside_proven);
        // Every pass stays outside the original contour by the tool radius.
        assert!(clearance[0] >= 0.);
    }
    // Outermost pass is farther from the source than the innermost pass.
    assert!(paths[0].offset_distance >= paths[paths.len() - 1].offset_distance);
    assert!(report.offset_cells_charged > 0);
    assert!(report.clearance_cells_charged > 0);
    // A single pass is also valid.
    let single = generate(&contour, spec(1), Limits::default()).unwrap();
    assert_eq!(single.stop, Stop::Complete);
    assert_eq!(single.paths.expect("single pass").len(), 1);
}

#[test]
fn invalid_requests_are_refused_explicitly() {
    let contour = square_contour();
    // Invalid pass count, contour size and tolerances are typed errors.
    assert!(generate(&contour, spec(0), Limits::default()).is_err());
    assert!(generate(&contour[..1], spec(1), Limits::default()).is_err());
    let mut invalid = spec(1);
    invalid.tolerance = 0.;
    assert!(generate(&contour, invalid, Limits::default()).is_err());
    let mut invalid = spec(1);
    invalid.tool_radius = -1.;
    assert!(generate(&contour, invalid, Limits::default()).is_err());
    let mut invalid = spec(1);
    invalid.stepover = 0.;
    let stepover = generate(&contour, invalid, Limits::default());
    assert!(stepover.is_err() || stepover.unwrap().stop != Stop::Complete);
    // A self-intersecting figure-eight contour cannot be qualified.
    let figure_eight = vec![
        line2([-1., -1.], [1., 1.]),
        line2([1., 1.], [1., -1.]),
        line2([1., -1.], [-1., 1.]),
        line2([-1., 1.], [-1., -1.]),
    ];
    let report = generate(&figure_eight, spec(2), Limits::default());
    match report {
        Ok(report) => {
            assert_ne!(report.stop, Stop::Complete);
            assert!(report.paths.is_none());
        }
        Err(error) => assert!(!error.message.is_empty()),
    }
    // Zero cell budgets stop the plan without publishing passes.
    let limits = Limits {
        offset_cells: 1,
        clearance_cells: 1,
        ..Limits::default()
    };
    let report = generate(&contour, spec(2), limits).unwrap();
    assert!(report.paths.is_none());
    assert_ne!(report.stop, Stop::Complete);
}
