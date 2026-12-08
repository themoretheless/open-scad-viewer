//! Excessively redundant contracts for the practical curve/surface utility
//! operations: domain reversal, batch splitting, compatibility elevation,
//! ruled/Coons construction, Hermite interpolation, plane projections and
//! mirroring.
//!
//! Every result is revalidated and checked against closed-form geometry of the
//! input (endpoint order, split parameter image, coincidence with the plane,
//! mirrored symmetry).

use nurbs_core::core::curve::Curve;
use nurbs_core::practical_operations::{
    bilinear_coons_patch, interpolate_curve_with_end_tangents, make_curves_compatible,
    make_surface_axes_compatible, mirror_curve_about_plane, project_curve_to_plane,
    reverse_curve_to_domain, ruled_surface_best_orientation, split_curve_at_many,
    split_surface_grid,
};
use nurbs_core::surface::{Axis, Surface};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn cubic() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            p([0., 0., 0.]),
            p([1., 2., 0.5]),
            p([2., -1., 1.]),
            p([3., 0., -0.5]),
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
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
fn domain_and_split_operations_preserve_geometry() {
    let curve = cubic();
    // Reversed to the same domain swaps endpoint images.
    let reversed = reverse_curve_to_domain(&curve, [0., 1.]).unwrap();
    reversed.validate().unwrap();
    assert!(
        distance(
            &reversed.evaluate(0.).unwrap().point,
            &curve.evaluate(1.).unwrap().point
        ) <= 1e-9
    );
    assert!(
        distance(
            &reversed.evaluate(1.).unwrap().point,
            &curve.evaluate(0.).unwrap().point
        ) <= 1e-9
    );
    // Batch split keeps parameter order and reproduces the original image.
    let pieces = split_curve_at_many(&curve, &[0.25, 0.5, 0.75]).unwrap();
    assert_eq!(pieces.len(), 4);
    for piece in &pieces {
        piece.validate().unwrap();
    }
    for (index, piece) in pieces.iter().enumerate() {
        let [lo, hi] = piece.domain();
        let actual = piece.evaluate(0.5 * (lo + hi)).unwrap().point;
        let reference = curve.evaluate((index as f64 + 0.5) / 4.).unwrap().point;
        assert!(distance(&actual, &reference) <= 1e-9, "piece {index}");
    }
    let error = split_curve_at_many(&curve, &[0., 0.5]).is_err();
    assert!(error, "empty duplicate cuts are refused");
    // Surface grid split into four valid quadrants.
    let quadrants = split_surface_grid(&plate(), 0.5, 0.5).unwrap();
    for row in &quadrants {
        for patch in row {
            patch.validate().unwrap();
        }
    }
    let corner = quadrants[1][1].evaluate(1., 1.).unwrap().point;
    assert!(distance(&corner, &[1., 1., 0.]) <= 1e-9);
}

#[test]
fn compatibility_and_constructions_honor_inputs() {
    // Make a line and a quadratic share one basis.
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let quadratic = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![p([0., 1., 0.]), p([0.5, 2., 0.]), p([1., 1., 0.])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    quadratic.validate().unwrap();
    let compatible = make_curves_compatible(&[line.clone(), quadratic]).unwrap();
    assert_eq!(compatible.len(), 2);
    assert_eq!(compatible[0].degree, compatible[1].degree);
    assert_eq!(compatible[0].knots, compatible[1].knots);
    for curve in &compatible {
        curve.validate().unwrap();
    }
    let compatible_surfaces = make_surface_axes_compatible(&[plate(), plate()], Axis::U).unwrap();
    assert_eq!(
        compatible_surfaces[0].degree_u,
        compatible_surfaces[1].degree_u
    );
    // Ruled surface between two lines: linear interpolation in V.
    let lower = line3([0., 0., 0.], [1., 0., 0.]);
    let upper = line3([0., 0., 2.], [1., 0., 2.]);
    let (ruled, flipped) = ruled_surface_best_orientation(&lower, &upper).unwrap();
    ruled.validate().unwrap();
    let _ = flipped;
    let middle = ruled.evaluate(0.5, 0.5).unwrap().point;
    assert!((middle[2] - 1.).abs() <= 1e-9, "{middle:?}");
    // Bilinear Coons patch reproduces the four corners exactly.
    let corners = [[0., 0., 0.], [1., 0., 0.5], [1., 1., 1.], [0., 1., 0.5]];
    let patch = bilinear_coons_patch(corners).unwrap();
    patch.validate().unwrap();
    for (uv, expected) in [
        ([0., 0.], corners[0]),
        ([1., 0.], corners[1]),
        ([1., 1.], corners[2]),
        ([0., 1.], corners[3]),
    ] {
        let actual = patch.evaluate(uv[0], uv[1]).unwrap().point;
        assert!(distance(&actual, &expected) <= 1e-9, "corner {uv:?}");
    }
}

#[test]
fn hermite_projection_and_mirroring_follow_closed_forms() {
    // Hermite curve through three collinear points with authored end tangents.
    let parameters = [0., 0.5, 1.];
    let points = vec![p([0., 0., 0.]), p([0.5, 0., 0.]), p([1., 0., 0.])];
    let curve =
        interpolate_curve_with_end_tangents(&parameters, &points, &[2., 0., 0.], &[2., 0., 0.])
            .unwrap();
    curve.validate().unwrap();
    for parameter in parameters {
        let actual = curve.evaluate(parameter).unwrap().point;
        assert!((actual[0] - parameter).abs() <= 1e-9);
        assert!(actual[1].abs() <= 1e-12);
    }
    // Plane projection onto z = 0 removes the Z coordinate.
    let lifted = cubic();
    let projected = project_curve_to_plane(&lifted, [0., 0., 0.], [0., 0., 1.]).unwrap();
    projected.validate().unwrap();
    for step in 0..=8 {
        let point = projected.evaluate(step as f64 / 8.).unwrap().point;
        assert!(point[2].abs() <= 1e-12);
    }
    // Mirroring about z = 0 negates Z.
    let mirrored = mirror_curve_about_plane(&lifted, [0., 0., 0.], [0., 0., 1.]).unwrap();
    mirrored.validate().unwrap();
    for step in 0..=8 {
        let t = step as f64 / 8.;
        let original = lifted.evaluate(t).unwrap().point;
        let reflected = mirrored.evaluate(t).unwrap().point;
        assert!(distance(&reflected, &[original[0], original[1], -original[2]]) <= 1e-12);
    }
    // Refusals: invalid normals and 2D curves for plane operations.
    assert!(project_curve_to_plane(&lifted, [0., 0., 0.], [0., 0., 0.]).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(project_curve_to_plane(&planar, [0., 0., 0.], [0., 0., 1.]).is_err());
}
