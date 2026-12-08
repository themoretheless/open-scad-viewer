//! Excessively redundant contracts for complete isolated roots on original
//! authored quadric carriers.

use nurbs_core::curve::Curve;
use nurbs_core::intersection::certified_curve_surface::original_quadric_carrier_roots;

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

fn squashed_sphere() -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    for i in 0..3 {
        matrix[i][i] = 1.;
    }
    matrix[3][3] = -1.;
    matrix
}

fn plane_quadric() -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    matrix[2][3] = 0.5;
    matrix[3][2] = 0.5;
    matrix
}

#[test]
fn quadric_carrier_roots_are_complete_and_multiplicity_typed() {
    // Transverse sphere crossing: two exact isolated roots of multiplicity one.
    let sphere = squashed_sphere();
    let crossing = line3([-2., 0., 0.5], [2., 0., 0.5]);
    let roots =
        original_quadric_carrier_roots(&crossing, sphere, &[], 1e-9, 1024, 1_000_000).unwrap();
    assert!(roots.complete);
    assert_eq!(roots.roots.len(), 2);
    assert_eq!(roots.spans, 1);
    assert!(roots.exact_work > 0);
    for root in &roots.roots {
        assert_eq!(root.multiplicities, vec![1]);
        assert_eq!(root.source_spans, vec![1]);
        assert_eq!(root.normalized_original_span_parameters.len(), 1);
        assert!(root.parameter[0] <= root.parameter[1]);
        for bounds in &root.position_bounds {
            assert!(bounds[0] <= bounds[1]);
        }
    }
    // Product-factor constant contribution changes the carrier radius exactly.
    let radius_half =
        original_quadric_carrier_roots(&crossing, sphere, &[[0.5, 0.5]], 1e-9, 1024, 1_000_000)
            .unwrap();
    assert_eq!(radius_half.roots.len(), 2);
    // A tangent line has one double root.
    let tangent = line3([-1., 0., 1.], [1., 0., 1.]);
    let roots =
        original_quadric_carrier_roots(&tangent, sphere, &[], 1e-9, 1024, 1_000_000).unwrap();
    assert!(roots.complete);
    assert_eq!(roots.roots.len(), 1);
    assert_eq!(roots.roots[0].multiplicities, vec![2]);
    // A separated line proves no roots on its complete span.
    let outside = line3([-1., 0., 2.], [1., 0., 2.]);
    let roots =
        original_quadric_carrier_roots(&outside, sphere, &[], 1e-9, 1024, 1_000_000).unwrap();
    assert!(roots.complete);
    assert!(roots.roots.is_empty());
    // A linear plane quadric crossing has one transverse root.
    let crossing_plane = line3([0.3, 0., -1.], [0.3, 0., 1.]);
    let roots = original_quadric_carrier_roots(
        &crossing_plane,
        plane_quadric(),
        &[],
        1e-9,
        1024,
        1_000_000,
    )
    .unwrap();
    assert!(roots.complete);
    assert_eq!(roots.roots.len(), 1);
    assert_eq!(roots.roots[0].multiplicities, vec![1]);
}

#[test]
fn quadric_carrier_requests_validate_inputs() {
    let sphere = squashed_sphere();
    let crossing = line3([-2., 0., 0.5], [2., 0., 0.5]);
    assert!(original_quadric_carrier_roots(&crossing, sphere, &[], 0., 1024, 1_000_000).is_err());
    assert!(original_quadric_carrier_roots(&crossing, sphere, &[], 1e-9, 0, 1_000_000).is_err());
    let mut periodic = crossing.clone();
    periodic.periodic = true;
    assert!(original_quadric_carrier_roots(&periodic, sphere, &[], 1e-9, 1024, 1_000_000).is_err());
    let flat = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let flat = {
        let c = flat;
        c.validate().unwrap();
        c
    };
    assert!(original_quadric_carrier_roots(&flat, sphere, &[], 1e-9, 1024, 1_000_000).is_err());
    let mut nan_matrix = sphere;
    nan_matrix[0][0] = f64::NAN;
    assert!(
        original_quadric_carrier_roots(&crossing, nan_matrix, &[], 1e-9, 1024, 1_000_000).is_err()
    );
    let many = vec![[1., 1.]; 17];
    assert!(
        original_quadric_carrier_roots(&crossing, sphere, &many, 1e-9, 1024, 1_000_000).is_err()
    );
}
