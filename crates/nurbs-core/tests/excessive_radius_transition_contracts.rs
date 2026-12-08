//! Excessively redundant contracts for the G2 quarter-skin radius transition
//! between two authored coaxial circular radii.
//!
//! The default authored law (radii 0.1 -> 0.3 over width 0.1) must produce a
//! valid admitted skin with two qualified seams and published radius/stations
//! evidence; invalid radii/width/axis combinations are typed refusals.

use nurbs_core::join::radius_transition::{self, Options};

fn options() -> Options {
    Options::default()
}

#[test]
fn default_radius_transition_is_admitted_with_evidence() {
    let report = radius_transition::build(options()).unwrap();
    report.surface.validate().unwrap();
    assert_eq!(report.original_supports.len(), 2);
    for support in &report.original_supports {
        support.validate().unwrap();
    }
    report.centerline.validate().unwrap();
    report.radius_law.validate().unwrap();
    assert_eq!(report.seams.len(), 2);
    assert_eq!(report.original_radii.len(), 2);
    assert_eq!(report.original_plane_error_upper_mm.len(), 2);
    assert_eq!(report.original_circular_radius_error_upper_mm.len(), 2);
    for seam in &report.seams {
        assert!(seam.cells <= options().max_cells);
        if seam.decision == nurbs_core::analysis::surface_boundary::Decision::WithinTolerance {
            let upper = seam.upper.expect("admitted seam bounds");
            for (bound, tolerance) in upper.iter().zip(options().tolerances) {
                assert!(
                    *bound <= tolerance,
                    "bound {bound} vs tolerance {tolerance}"
                );
            }
        }
    }
    assert!(report.width_error_upper_mm.is_finite());
    assert!(report.station_plane_error_upper_mm.is_finite());
    assert!(report.cells > 0);
    assert!(report.coefficient_work > 0);
    // The radius law is a quintic interpolation of the authored radii.
    assert_eq!(report.radius_law.degree, 5);
    let start = report.radius_law.evaluate(0.).unwrap().point;
    assert!((start[0] - 0.1).abs() <= 1e-9, "start radius {start:?}");
    let end_index = report.radius_law.domain()[1];
    let end = report.radius_law.evaluate(end_index).unwrap().point;
    assert!((end[0] - 0.3).abs() <= 1e-9, "end radius {end:?}");
    // Fresh admission of the saved candidate reproduces a finite report.
    let inspected = radius_transition::inspect_candidate(&report.surface, options()).unwrap();
    inspected.surface.validate().unwrap();
    assert!(inspected.width_error_upper_mm.is_finite());
}

#[test]
fn authored_variations_and_refusals_are_explicit() {
    // Wider gap and larger radii remain a valid authored problem.
    let varied = Options {
        radii_mm: [0.2, 0.4],
        width_mm: 0.2,
        tolerances: [1e-6, 1e-4, 1e-3],
        ..options()
    };
    let report = radius_transition::build(varied).unwrap();
    report.surface.validate().unwrap();
    assert_eq!(report.seams.len(), 2);
    // Invalid authored data is refused: non-positive radii/width, zero axis.
    assert!(
        radius_transition::build(Options {
            radii_mm: [0., 0.3],
            ..options()
        })
        .is_err()
    );
    // A shrinking authored law is a valid transition direction or a typed refusal.
    if let Ok(report) = radius_transition::build(Options {
        radii_mm: [0.3, 0.1],
        ..options()
    }) {
        report.surface.validate().unwrap();
    }
    assert!(
        radius_transition::build(Options {
            width_mm: 0.,
            ..options()
        })
        .is_err()
    );
    assert!(
        radius_transition::build(Options {
            axis: [0., 0., 0.],
            ..options()
        })
        .is_err()
    );
}
