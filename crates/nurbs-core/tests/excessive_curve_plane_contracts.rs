//! Excessively redundant contracts for plane/curve root isolation on the
//! original control polygon: crossing lines, excluded cells, coplanar control
//! spans, tangent contacts and closed-curve inspection.
//!
//! A line crossing z=0 at its midpoint has exactly one isolated root at 0.5;
//! a line wholly above the plane has only excluded cells; a coplanar curve is
//! classified Coincident from its controls.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_plane::{Classification, inspect, inspect_closed};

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

#[test]
fn crossing_and_excluded_lines_are_classified() {
    let crossing = line3([0., 0., -1.], [0., 0., 1.]);
    let report = inspect(&crossing, [0., 0., 1.], 0., 1e-9, 1000).unwrap();
    assert!(!report.cells.is_empty());
    assert!(report.work > 0);
    assert!(report.all_roots_isolated);
    assert!(report.coverage_resolved);
    let roots: Vec<_> = report
        .cells
        .iter()
        .filter(|cell| cell.classification == Classification::UniqueRoot)
        .collect();
    assert_eq!(roots.len(), 1, "{:?}", report.cells);
    let bounds = roots[0].isolated_root_bounds.expect("root bounds");
    assert!(bounds[0] <= 0.5 && 0.5 <= bounds[1], "{bounds:?}");
    assert_eq!(roots[0].root_multiplicity, Some(1));
    // A line entirely above the plane only has excluded cells.
    let above = line3([0., 0., 1.], [0., 0., 2.]);
    let report = inspect(&above, [0., 0., 1.], 0., 1e-9, 1000).unwrap();
    for cell in &report.cells {
        assert_eq!(cell.classification, Classification::Excluded);
        assert!(cell.residual_bounds[0] > 0.);
    }
    assert!(report.coverage_resolved);
    // A line in the plane is exactly coincident on its control span.
    let coplanar = line3([0., 0., 0.], [1., 0., 0.]);
    let report = inspect(&coplanar, [0., 0., 1.], 0., 1e-9, 1000).unwrap();
    assert!(
        report
            .cells
            .iter()
            .any(|cell| cell.classification == Classification::Coincident)
    );
    // Offset planes isolate a different parameter.
    let report = inspect(
        &line3([0., 0., 0.], [0., 0., 4.]),
        [0., 0., 1.],
        1.,
        1e-9,
        1000,
    )
    .unwrap();
    let root = report
        .cells
        .iter()
        .find(|cell| cell.classification == Classification::UniqueRoot)
        .expect("offset root");
    let bounds = root.isolated_root_bounds.expect("offset bounds");
    assert!(bounds[0] <= 0.25 && 0.25 <= bounds[1], "{bounds:?}");
}

#[test]
fn tangent_and_closed_contacts_are_resolved() {
    // Quadratic z = t^2 touches z = 0 only at the start parameter.
    let parabola = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![1., 0., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    parabola.validate().unwrap();
    let report = inspect(&parabola, [0., 0., 1.], 0., 1e-9, 1000).unwrap();
    assert!(!report.cells.is_empty());
    assert!(
        report.cells.iter().any(|cell| matches!(
            cell.classification,
            Classification::TangencyAtStart
                | Classification::RootAtStart
                | Classification::HigherOrderContactAtStart
        )),
        "{:?}",
        report.cells
    );
    // A closed circle in the z = 0 plane is wholly coincident.
    let circle = nurbs_core::primitives::circle([0., 0., 0.], [0., 0., 1.], 1.).unwrap();
    circle.validate().unwrap();
    let closed = inspect_closed(&circle, [0., 0., 1.], 0., 1e-9, 1000).unwrap();
    assert!(!closed.report.cells.is_empty());
    assert!(
        closed
            .report
            .cells
            .iter()
            .any(|cell| cell.classification == Classification::Coincident)
    );
    // Refusals: planar curve, zero normal, invalid tolerance/budget.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(inspect(&planar, [0., 0., 1.], 0., 1e-9, 1000).is_err());
    assert!(inspect(&parabola, [0., 0., 0.], 0., 1e-9, 1000).is_err());
    assert!(inspect(&parabola, [0., 0., 1.], 0., 0., 1000).is_err());
    assert!(inspect(&parabola, [0., 0., 1.], 0., 1e-9, 0).is_err());
    assert!(inspect(&parabola, [0., 0., 1.], f64::NAN, 1e-9, 1000).is_err());
}
