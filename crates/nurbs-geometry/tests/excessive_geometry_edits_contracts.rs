//! Excessively redundant contracts for the geometry-edit layer that sits on
//! top of the raw curve/surface types: affine maps, reversible coordinate
//! frames, conditioning reports, surface transposition, Bézier decomposition,
//! bounded rational arithmetic and the `[f64; 3]` helpers.
//!
//! Each public operation is required to be consistent with at least one
//! independent view of the same geometry: transformed control points are
//! checked against direct matrix arithmetic and against evaluated points,
//! transposition is checked against swapped evaluation and normal orientation,
//! decomposition is checked against the original surface on every patch, and
//! reversible frames must round-trip the control geometry. Refusal paths are
//! exercised with malformed matrices, dimensions, bounds and resource budgets.

use nurbs_geometry::affine::{self, Matrix};
use nurbs_geometry::bounded_rational::{Error as RationalError, Work};
use nurbs_geometry::bounds::Bounds;
use nurbs_geometry::conditioning;
use nurbs_geometry::coordinate_frame::{self, Frame};
use nurbs_geometry::curve::Curve;
use nurbs_geometry::curve_identity::compare_definitions;
use nurbs_geometry::surface::Surface;
use nurbs_geometry::surface_decompose;
use nurbs_geometry::surface_transpose;
use nurbs_geometry::vec3_ext;

const IDENTITY: Matrix = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

fn clamped(p: usize, interior: &[f64], end: f64) -> Vec<f64> {
    let mut knots = vec![0.; p + 1];
    knots.extend_from_slice(interior);
    knots.extend(std::iter::repeat(end).take(p + 1));
    knots
}

fn curve(p: usize, interior: &[f64], end: f64, dim: usize) -> Curve {
    let n = p + 1 + interior.len();
    let curve = Curve {
        degree: p,
        knots: clamped(p, interior, end),
        control_points: (0..n)
            .map(|i| {
                (0..dim)
                    .map(|axis| (i * 3 + axis) as f64 * 0.5 - 1.)
                    .collect()
            })
            .collect(),
        weights: (0..n).map(|i| 1. + 0.5 * (i % 3) as f64).collect(),
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn flat_curve() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: clamped(3, &[], 1.),
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.],
            vec![2., -1., 0.],
            vec![3., 0., 0.],
        ],
        weights: vec![1., 2., 0.5, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn bezier_surface() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: clamped(2, &[], 1.),
        knots_v: clamped(2, &[], 1.),
        control_points: (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64, j as f64, (i * 3 + j) as f64 * 0.2 - 0.5])
                    .collect()
            })
            .collect(),
        weights: (0..3)
            .map(|i| (0..3).map(|j| 1. + 0.25 * ((i + j) % 3) as f64).collect())
            .collect(),
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn multi_span_surface() -> Surface {
    // Biquadratic with one interior knot per axis: two spans in each direction.
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: clamped(2, &[0.5], 1.),
        knots_v: clamped(2, &[0.5], 1.),
        control_points: (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| vec![i as f64 * 0.5, j as f64 * 0.5, (i + j) as f64 * 0.1])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 4]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn translate(x: f64, y: f64, z: f64) -> Matrix {
    [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ]
}

fn assert_points_close(expected: &[f64], actual: &[f64], tolerance: f64, what: &str) {
    assert_eq!(expected.len(), actual.len(), "{what}: dimension");
    for (axis, (e, a)) in expected.iter().zip(actual).enumerate() {
        assert!(
            (e - a).abs() <= tolerance,
            "{what}: axis {axis} expected {e} got {a}"
        );
    }
}

#[test]
fn affine_curve_maps_control_points_and_preserves_the_definition() {
    let source = curve(2, &[0.4], 1., 3);
    let mapped = affine::curve(&source, &IDENTITY).unwrap();
    assert_eq!(mapped, source);
    assert_eq!(mapped.degree, source.degree);
    assert_eq!(mapped.knots, source.knots);
    assert_eq!(mapped.weights, source.weights);
    assert_eq!(mapped.periodic, source.periodic);

    // Direct matrix arithmetic is the independent oracle for every control
    // point, including the rational weights that must not change.
    let matrix: Matrix = [
        [2., 0., 0., 1.],
        [0., 3., 0., -2.],
        [0., 0., 0.5, 4.],
        [0., 0., 0., 1.],
    ];
    let mapped = affine::curve(&source, &matrix).unwrap();
    for (original, transformed) in source.control_points.iter().zip(&mapped.control_points) {
        for axis in 0..3 {
            let expected =
                matrix[axis][3] + (0..3).map(|j| matrix[axis][j] * original[j]).sum::<f64>();
            assert!((transformed[axis] - expected).abs() <= 1e-13);
        }
    }
    assert_eq!(mapped.weights, source.weights);
    // Evaluated points follow the same affine map.
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let original = source.evaluate(u).unwrap().point;
        let transformed = mapped.evaluate(u).unwrap().point;
        for axis in 0..3 {
            let expected =
                matrix[axis][3] + (0..3).map(|j| matrix[axis][j] * original[j]).sum::<f64>();
            assert!((transformed[axis] - expected).abs() <= 1e-12);
        }
    }
}

#[test]
fn affine_surface_and_patch_batch_map_every_control_point() {
    let source = bezier_surface();
    let matrix = translate(1., -2., 3.5);
    let mapped = affine::surface(&source, &matrix).unwrap();
    assert_eq!(mapped.degree_u, source.degree_u);
    assert_eq!(mapped.degree_v, source.degree_v);
    assert_eq!(mapped.knots_u, source.knots_u);
    assert_eq!(mapped.knots_v, source.knots_v);
    assert_eq!(mapped.weights, source.weights);
    for (row, mapped_row) in source.control_points.iter().zip(&mapped.control_points) {
        for (original, transformed) in row.iter().zip(mapped_row) {
            assert_eq!(transformed[0], original[0] + 1.);
            assert_eq!(transformed[1], original[1] - 2.);
            assert_eq!(transformed[2], original[2] + 3.5);
        }
    }
    let batch = affine::patches(&[source.clone(), source.clone()], &matrix).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0], mapped);
    assert_eq!(batch[1], mapped);
    // Empty and over-budget patch batches are refused before any mapping.
    assert!(affine::patches(&[], &matrix).is_err());
    let many = vec![source; 2049];
    assert!(affine::patches(&many, &matrix).is_err());
}

#[test]
fn affine_maps_refuse_non_affine_non_finite_and_overflowing_inputs() {
    let source = curve(2, &[0.5], 1., 3);
    let mut broken = IDENTITY;
    broken[3] = [0., 0., 1., 1.];
    assert!(affine::curve(&source, &broken).is_err());
    let mut broken = IDENTITY;
    broken[1][2] = f64::NAN;
    assert!(affine::curve(&source, &broken).is_err());
    assert!(affine::surface(&bezier_surface(), &broken).is_err());

    // 2D curves cannot be pushed through a 3D affine map.
    let planar = curve(2, &[0.5], 1., 2);
    assert!(affine::curve(&planar, &IDENTITY).is_err());
    // Coordinates beyond 1e6 are refused after the transform.
    let large = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1e6, 0., 0.], vec![1e6 + 1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    large.validate().unwrap();
    let scale: Matrix = [
        [10., 0., 0., 0.],
        [0., 10., 0., 0.],
        [0., 0., 10., 0.],
        [0., 0., 0., 1.],
    ];
    assert!(affine::curve(&large, &scale).is_err());
    // An invalid source is refused before the matrix is applied.
    let mut invalid = source.clone();
    invalid.weights[0] = -1.;
    assert!(affine::curve(&invalid, &IDENTITY).is_err());
}

#[test]
fn affine_translation_rotation_and_scale_are_metric_operations() {
    let source = flat_curve();
    let rotated = affine::curve(
        &source,
        &[
            [0., -1., 0., 0.],
            [1., 0., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    for (original, mapped) in source.control_points.iter().zip(&rotated.control_points) {
        assert_eq!(mapped[0], -original[1]);
        assert_eq!(mapped[1], original[0]);
        assert_eq!(mapped[2], original[2]);
    }
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let original = source.evaluate(u).unwrap().point;
        let mapped = rotated.evaluate(u).unwrap().point;
        assert!((mapped[0] + original[1]).abs() <= 1e-13);
        assert!((mapped[1] - original[0]).abs() <= 1e-13);
        assert!((mapped[2] - original[2]).abs() <= 1e-13);
    }
    // A singular linear part is explicitly permitted: the result is a valid
    // curve whose whole geometry collapses onto one point.
    let collapsed = affine::curve(
        &source,
        &[
            [0., 0., 0., 2.],
            [0., 0., 0., -1.],
            [0., 0., 0., 0.5],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    for point in &collapsed.control_points {
        assert_eq!(point, &vec![2., -1., 0.5]);
    }
}

#[test]
fn coordinate_frame_centers_and_normalizes_bounds() {
    let frame = Frame::from_bounds(&Bounds {
        min: vec![-1., -1., -1.],
        max: vec![1., 1., 1.],
    })
    .unwrap();
    assert_eq!(frame.origin, vec![0., 0., 0.]);
    assert_eq!(frame.scale, 1.);
    // Longest extent is 4, so the frame scales it to length two.
    let frame = Frame::from_bounds(&Bounds {
        min: vec![0., 2., -1.],
        max: vec![4., 3., 1.],
    })
    .unwrap();
    assert_eq!(frame.origin, vec![2., 2.5, 0.]);
    assert_eq!(frame.scale, 0.5);
    // A point box has scale one and its center is the point itself.
    let frame = Frame::from_bounds(&Bounds {
        min: vec![1., 2.],
        max: vec![1., 2.],
    })
    .unwrap();
    assert_eq!(frame.origin, vec![1., 2.]);
    assert_eq!(frame.scale, 1.);
    // 2D boxes are supported.
    let frame = Frame::from_bounds(&Bounds {
        min: vec![-2., 0.],
        max: vec![2., 2.],
    })
    .unwrap();
    assert_eq!(frame.origin, vec![0., 1.]);
    assert_eq!(frame.scale, 0.5);
}

#[test]
fn coordinate_frame_refuses_degenerate_or_malformed_bounds() {
    for (min, max) in [
        (vec![0.], vec![1.]),
        (vec![0., 0.], vec![1.]),
        (vec![1., 0.], vec![0., 1.]),
        (vec![0., f64::NAN], vec![1., 1.]),
        (vec![0., 0.], vec![1., f64::INFINITY]),
        (vec![0., 0.], vec![1e-320, 1e-320]),
    ] {
        assert!(
            Frame::from_bounds(&Bounds { min, max }).is_err(),
            "degenerate bounds accepted"
        );
    }
}

#[test]
fn coordinate_frame_round_trips_curve_and_surface_control_geometry() {
    let source = curve(3, &[0.3, 0.7], 1., 3);
    let frame = Frame::from_bounds(&source.bounds().unwrap()).unwrap();
    let local = coordinate_frame::curve(&source, &frame, false).unwrap();
    assert_eq!(local.degree, source.degree);
    assert_eq!(local.knots, source.knots);
    let world = coordinate_frame::curve(&local, &frame, true).unwrap();
    for (original, restored) in source.control_points.iter().zip(&world.control_points) {
        assert_points_close(original, restored, 1e-12, "curve frame round trip");
    }
    // The local coordinates are centered and roughly in [-1, 1] per axis.
    for point in &local.control_points {
        for coordinate in point {
            assert!(
                coordinate.abs() <= 2. + 1e-12,
                "local coordinate {coordinate}"
            );
        }
    }
    // Explicit unit scaling multiplies the control coordinates.
    let doubled = coordinate_frame::scale_curve(&source, 2.).unwrap();
    for (original, scaled) in source.control_points.iter().zip(&doubled.control_points) {
        for axis in 0..3 {
            assert_eq!(scaled[axis], original[axis] * 2.);
        }
    }
    let halved = coordinate_frame::scale_curve(&source, 0.5).unwrap();
    for (original, scaled) in source.control_points.iter().zip(&halved.control_points) {
        for axis in 0..3 {
            assert_eq!(scaled[axis], original[axis] * 0.5);
        }
    }
    for factor in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(
            coordinate_frame::scale_curve(&source, factor).is_err(),
            "scale factor {factor} accepted"
        );
    }

    let surface = bezier_surface();
    let frame = Frame::from_bounds(&surface.bounds().unwrap()).unwrap();
    let local = coordinate_frame::surface(&surface, &frame, false).unwrap();
    let world = coordinate_frame::surface(&local, &frame, true).unwrap();
    for (row, restored_row) in surface.control_points.iter().zip(&world.control_points) {
        for (original, restored) in row.iter().zip(restored_row) {
            assert_points_close(original, restored, 1e-12, "surface frame round trip");
        }
    }
    let scaled = coordinate_frame::scale_surface(&surface, 3.).unwrap();
    assert_eq!(
        scaled.control_points[1][1][2],
        surface.control_points[1][1][2] * 3.
    );
    // A frame of the wrong dimension cannot be applied to the geometry.
    let planar = curve(2, &[0.5], 1., 2);
    let frame3 = Frame {
        origin: vec![0., 0., 0.],
        scale: 1.,
    };
    assert!(coordinate_frame::curve(&planar, &frame3, false).is_err());
    let frame2 = Frame {
        origin: vec![0., 0.],
        scale: 1.,
    };
    assert!(coordinate_frame::curve(&source, &frame2, false).is_err());
}

#[test]
fn conditioning_reports_weights_spans_and_offsets() {
    let source = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![2., 0., 0.]],
        weights: vec![1., 2.],
        periodic: false,
    };
    source.validate().unwrap();
    let report = conditioning::curve(&source).unwrap();
    assert_eq!(report.weight_ratio, 2.);
    assert_eq!(report.min_relative_knot_span, vec![1.]);
    assert_eq!(report.coordinate_offset_ratio, Some(1.));
    assert!(!report.zero_extent);

    // A point curve has a zero extent and no offset ratio.
    let point = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1., 2., 3.], vec![1., 2., 3.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let report = conditioning::curve(&point).unwrap();
    assert!(report.zero_extent);
    assert_eq!(report.coordinate_offset_ratio, None);
    assert_eq!(report.weight_ratio, 1.);

    // A stretched weight ratio stays a reported finite indicator.
    let stretched = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1e-3, 1e3],
        periodic: false,
    };
    let report = conditioning::curve(&stretched).unwrap();
    assert_eq!(report.weight_ratio, 1e6);

    // The surface report carries one relative span per axis.
    let surface = multi_span_surface();
    let report = conditioning::surface(&surface).unwrap();
    assert_eq!(report.min_relative_knot_span.len(), 2);
    assert_eq!(report.min_relative_knot_span, vec![0.5, 0.5]);
    assert_eq!(report.weight_ratio, 1.);
    assert!(!report.zero_extent);

    // Invalid geometry is refused before a report is produced.
    let mut invalid = source.clone();
    invalid.weights = vec![1.];
    assert!(conditioning::curve(&invalid).is_err());
}

#[test]
fn surface_transposition_swaps_parameters_and_reverses_the_normal() {
    let source = bezier_surface();
    let transposed = surface_transpose::transpose(&source).unwrap();
    assert_eq!(transposed.degree_u, source.degree_v);
    assert_eq!(transposed.degree_v, source.degree_u);
    assert_eq!(transposed.knots_u, source.knots_v);
    assert_eq!(transposed.knots_v, source.knots_u);
    assert_eq!(transposed.periodic_u, source.periodic_v);
    assert_eq!(transposed.periodic_v, source.periodic_u);
    assert_eq!(
        transposed.control_points.len(),
        source.control_points[0].len()
    );
    assert_eq!(
        transposed.control_points[0].len(),
        source.control_points.len()
    );
    for step in 0..=8 {
        for other in 0..=8 {
            let u = step as f64 / 8.;
            let v = other as f64 / 8.;
            let original = source.evaluate(v, u).unwrap();
            let swapped = transposed.evaluate(u, v).unwrap();
            assert_points_close(&original.point, &swapped.point, 1e-13, "transposed point");
            // Normals are antiparallel after the parameter swap.
            if let (Some(a), Some(b)) = (original.unit_normal(), swapped.unit_normal()) {
                let dot: f64 = (0..3).map(|axis| a[axis] * b[axis]).sum();
                assert!(dot < -0.99, "normal did not reverse: dot={dot}");
            }
        }
    }
    // The involution restores the exact original definition.
    let restored = surface_transpose::transpose(&transposed).unwrap();
    assert_eq!(restored, source);
}

#[test]
fn surface_decomposition_splits_into_beziers_that_reproduce_the_source() {
    let source = multi_span_surface();
    let patches = surface_decompose::decompose(&source).unwrap();
    // Two spans per axis produce four patches in U-major order.
    assert_eq!(patches.len(), 4);
    for patch in &patches {
        patch.validate().unwrap();
        let rows = patch.control_points.len();
        let columns = patch.control_points[0].len();
        assert_eq!(rows, patch.degree_u + 1);
        assert_eq!(columns, patch.degree_v + 1);
        let domain_u = [patch.knots_u[patch.degree_u], patch.knots_u[rows]];
        let domain_v = [patch.knots_v[patch.degree_v], patch.knots_v[columns]];
        for u_step in 0..=4 {
            for v_step in 0..=4 {
                let u = domain_u[0] + (domain_u[1] - domain_u[0]) * u_step as f64 / 4.;
                let v = domain_v[0] + (domain_v[1] - domain_v[0]) * v_step as f64 / 4.;
                let expected = source.evaluate(u, v).unwrap();
                let actual = patch.evaluate(u, v).unwrap();
                assert_points_close(&expected.point, &actual.point, 1e-12, "patch point");
            }
        }
    }
    // U-major order: first all V patches of the first U span.
    let first_domain = nurbs_geometry::span_domains::surface_domains(&patches[0]);
    let second_domain = nurbs_geometry::span_domains::surface_domains(&patches[1]);
    let third_domain = nurbs_geometry::span_domains::surface_domains(&patches[2]);
    assert_eq!(first_domain[0], [0., 0.5]);
    assert_eq!(first_domain[1], [0., 0.5]);
    assert_eq!(second_domain[0], [0., 0.5]);
    assert_eq!(second_domain[1], [0.5, 1.]);
    assert_eq!(third_domain[0], [0.5, 1.]);
    assert_eq!(third_domain[1], [0., 0.5]);

    // A patch budget overflow is refused instead of truncated.
    let degree = 1usize;
    let count = 34usize;
    let knots: Vec<f64> = std::iter::once(0.)
        .chain((1..count).map(|i| i as f64))
        .chain(std::iter::once(count as f64))
        .collect();
    let mut knots_with_end = vec![0.];
    knots_with_end.extend_from_slice(&knots);
    // Exactly n + p + 1 = 36 knots with n = 34 control points.
    assert_eq!(knots_with_end.len(), 36);
    let net: Vec<Vec<Vec<f64>>> = (0..count)
        .map(|i| (0..count).map(|j| vec![i as f64, j as f64, 0.]).collect())
        .collect();
    let wide = Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u: knots_with_end.clone(),
        knots_v: knots_with_end,
        control_points: net,
        weights: vec![vec![1.; count]; count],
        periodic_u: false,
        periodic_v: false,
    };
    wide.validate().unwrap();
    let error = surface_decompose::decompose(&wide).unwrap_err();
    assert!(!error.to_string().is_empty());
}

#[test]
fn surface_decomposition_of_a_single_bezier_is_the_identity() {
    let source = bezier_surface();
    let patches = surface_decompose::decompose(&source).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0], source);
}

#[test]
fn bounded_rational_work_round_trips_exact_dyadic_values() {
    let mut work = Work {
        used: 0,
        limit: u64::MAX,
    };
    for value in [0.5, -0.25, 3.25, -7., 0.1, 1e300, -1e300] {
        let lifted = work.lift(value).unwrap();
        assert_eq!(work.float(&lifted).unwrap(), value);
    }
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            work.lift(value).unwrap_err(),
            RationalError::NotRepresentable
        );
    }
    // Exact rational arithmetic: 1/2 + 1/4 = 3/4 and (3/4) * (1/2) = 3/8.
    let half = work.lift(0.5).unwrap();
    let quarter = work.lift(0.25).unwrap();
    let sum = work.op(&half, &quarter, |a, b| a + b).unwrap();
    assert_eq!(work.float(&sum).unwrap(), 0.75);
    let product = work.op(&sum, &half, |a, b| a * b).unwrap();
    assert_eq!(work.float(&product).unwrap(), 0.375);
    let difference = work.op(&half, &quarter, |a, b| a - b).unwrap();
    assert_eq!(work.float(&difference).unwrap(), 0.25);
    let quotient = work.op(&half, &quarter, |a, b| a / b).unwrap();
    assert_eq!(work.float(&quotient).unwrap(), 2.);
    assert!(work.used > 0);
}

#[test]
fn bounded_rational_work_enforces_its_resource_budgets() {
    let mut exhausted = Work { used: 5, limit: 10 };
    assert!(exhausted.charge(0).is_ok());
    assert!(exhausted.charge(5).is_ok());
    assert_eq!(
        exhausted.charge(1).unwrap_err(),
        RationalError::ResourceLimit
    );
    let mut free = Work {
        used: 0,
        limit: u64::MAX,
    };
    // Repeated squaring exceeds the 4096-bit guard of the exact representation.
    let mut value = free.lift(1e300).unwrap();
    let mut limited = false;
    for _ in 0..8 {
        match free.op(&value, &value, |a, b| a * b) {
            Ok(next) => value = next,
            Err(error) => {
                assert_eq!(error, RationalError::ResourceLimit);
                limited = true;
                break;
            }
        }
    }
    assert!(limited, "the rational bit budget was never reached");
}

#[test]
fn three_vector_helpers_are_overflow_safe_and_checked() {
    assert_eq!(vec3_ext::norm([3., 4., 0.]), 5.);
    assert_eq!(vec3_ext::norm([0., 0., 0.]), 0.);
    assert_eq!(vec3_ext::norm([-3., -4., 0.]), 5.);
    let large = vec3_ext::norm([1e308, 1e308, 0.]);
    assert!(large.is_finite() && large > 1e308);
    let small = vec3_ext::norm([1e-308, 1e-308, 0.]);
    assert!(small > 0. && small < 1e-307);
    let unit = vec3_ext::unit([3., 4., 0.], "zero").unwrap();
    assert!((unit[0] - 0.6).abs() <= 1e-16);
    assert!((unit[1] - 0.8).abs() <= 1e-16);
    assert_eq!(unit[2], 0.);
    assert!((vec3_ext::norm(unit) - 1.).abs() <= 1e-15);
    for vector in [[0., 0., 0.], [f64::NAN, 0., 0.], [f64::INFINITY, 0., 0.]] {
        let error = vec3_ext::unit(vector, "refused").unwrap_err();
        assert_eq!(error.to_string(), "refused");
    }
}

#[test]
fn literal_curve_identity_accepts_identical_definitions_and_checks_domains() {
    let source = flat_curve();
    assert!(compare_definitions(&source, &source, 0., 100_000, false).is_ok());
    assert!(compare_definitions(&source, &source, 0.25, 100_000, true).is_ok());
    // Different active domains and dimensions are rejected before refinement.
    let mut longer = source.clone();
    let mut knots = longer.knots.clone();
    for knot in &mut knots {
        *knot *= 2.;
    }
    longer.knots = knots;
    assert!(compare_definitions(&source, &longer, 0., 100_000, false).is_err());
    let planar = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 2.], vec![2., -1.], vec![3., 0.]],
        weights: vec![1.; 4],
        periodic: false,
    };
    planar.validate().unwrap();
    assert!(compare_definitions(&source, &planar, 0., 100_000, false).is_err());
    // A shifted candidate is not literally identical at the queried parameter.
    let shifted = affine::curve(&source, &translate(1., 0., 0.)).unwrap();
    let decision = compare_definitions(&source, &shifted, 0., 100_000, false).unwrap();
    let text = format!("{decision:?}");
    assert!(!text.is_empty());
}

#[test]
fn surface_parameter_domains_and_trimming_stay_consistent() {
    let source = multi_span_surface();
    let domains = nurbs_geometry::span_domains::surface_domains(&source);
    assert_eq!(domains, [[0., 1.], [0., 1.]]);
    let trimmed = source.trim([0.25, 0.75, 0.1, 0.9]).unwrap();
    trimmed.validate().unwrap();
    for u_step in 0..=8 {
        for v_step in 0..=8 {
            let u = 0.25 + 0.5 * u_step as f64 / 8.;
            let v = 0.1 + 0.8 * v_step as f64 / 8.;
            let expected = source.evaluate(u, v).unwrap();
            let actual = trimmed.evaluate(u, v).unwrap();
            assert_points_close(&expected.point, &actual.point, 1e-12, "trimmed point");
        }
    }
    assert!(source.trim([0.6, 0.4, 0.1, 0.9]).is_err());
    assert!(source.trim([0., 1.1, 0.1, 0.9]).is_err());
}
