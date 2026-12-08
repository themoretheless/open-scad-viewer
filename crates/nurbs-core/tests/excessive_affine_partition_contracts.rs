//! Excessively redundant contracts for exact affine support dimensions and
//! exact curve partition/closure agreement.

use nurbs_core::analysis::affine_support;
use nurbs_core::analysis::curve_partition_agreement::{
    certify, exact_bezier_span_partition, verify_exact_span_restriction,
    verify_periodic_source_closure, verify_source_closure,
};
use nurbs_core::curve::Curve;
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

fn triangle() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.], vec![0., 1., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn periodic_ring() -> Curve {
    let points = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let curve = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: true,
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
fn affine_support_dimensions_are_exact_or_bounded() {
    let line = line3([0., 0., 0.], [1., 1., 0.]);
    let report = affine_support::curve(&line, 1_000_000).unwrap();
    assert_eq!(report.dimension, 1);
    assert!(report.complete);
    assert_eq!(report.control_count, 2);
    assert!(!report.witness_indices.is_empty());
    let _ = report.work_used;
    let triangle = triangle();
    let report = affine_support::curve(&triangle, 1_000_000).unwrap();
    assert_eq!(report.dimension, 2);
    assert!(report.complete);
    let surface = plane();
    let report = affine_support::surface(&surface, 1_000_000).unwrap();
    assert_eq!(report.dimension, 2);
    assert!(report.complete);
    assert_eq!(report.control_count, 4);
    // Bounded work refuses instead of guessing.
    assert!(affine_support::curve(&line, 0).is_err());
    assert!(affine_support::surface(&surface, 0).is_err());
}

#[test]
fn curve_partition_and_closure_identity_are_exact() {
    let original = line3([0., 0., 0.], [1., 1., 0.]);
    let partition = exact_bezier_span_partition(&original)
        .unwrap()
        .expect("single Bernstein span");
    assert_eq!(partition.len(), 1);
    assert!(verify_exact_span_restriction(&original, &partition[0]).unwrap());
    let unrelated = line3([0., 0., 0.], [0., 1., 0.]);
    assert!(!verify_exact_span_restriction(&original, &unrelated).unwrap());
    // A span with insufficient interior multiplicity has no literal partition.
    let multi = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.5, 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![0.25, 0., 0.],
            vec![0.75, 0., 0.],
            vec![1., 1., 0.],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    let multi = {
        let mut c = multi;
        c.validate().unwrap();
        c
    };
    assert_eq!(exact_bezier_span_partition(&multi).unwrap(), None);
    // Closure: a closed periodic ring is exact; open curves are not.
    let ring = periodic_ring();
    assert!(verify_source_closure(&ring).unwrap());
    assert!(verify_periodic_source_closure(&ring).unwrap());
    assert!(!verify_periodic_source_closure(&original).unwrap());
    assert!(!verify_source_closure(&original).unwrap());
    // Bounded agreement report for an admissible piece.
    let report = certify(&original, &partition[0], 1e-9, 10_000).unwrap();
    assert!(!report.cells.is_empty());
    for cell in &report.cells {
        assert!(cell.interval[0] <= cell.interval[1]);
        assert!(cell.admitted || cell.error_upper.is_some() || cell.anchor_error.is_some());
    }
    assert!(report.visited > 0 || report.cells.is_empty());
    // Validation contracts.
    assert!(certify(&original, &partition[0], 0., 10_000).is_err());
    assert!(certify(&original, &partition[0], 1e-9, 0).is_err());
}
