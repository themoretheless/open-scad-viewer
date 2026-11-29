use nurbs_geometry::curve::Curve;
use nurbs_geometry::practical_queries::*;
use nurbs_geometry::surface::{Axis, Surface};

fn close(a: f64, b: f64, tolerance: f64) {
    assert!(
        (a - b).abs() <= tolerance * (1. + a.abs().max(b.abs())),
        "{a} != {b}"
    );
}
fn close_vec(a: &[f64], b: &[f64], tolerance: f64) {
    assert_eq!(a.len(), b.len());
    for (&x, &y) in a.iter().zip(b) {
        close(x, y, tolerance);
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn quarter_circle() -> Curve {
    Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![1., 0., 0.], vec![1., 1., 0.], vec![0., 1., 0.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    }
}
fn multispan_curve() -> Curve {
    Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 2., 2., 2.],
        control_points: vec![
            vec![1., 0., 0.],
            vec![2., 0., 0.],
            vec![2., 2., 0.],
            vec![0., 2., 0.],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    }
}
fn periodic_curve() -> Curve {
    Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.], vec![0., 0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: true,
    }
}
fn plane() -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 2., 0.]],
            vec![vec![3., 0., 0.], vec![3., 2., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    }
}
fn rational_paraboloid() -> Surface {
    let mut s = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![0.5, 0., 0.], vec![0.5, 1., 0.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1.; 2]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    s.weights[1][0] = 2.;
    s.weights[1][1] = 2.;
    s
}
fn cylinder() -> Surface {
    let p = std::f64::consts::FRAC_1_SQRT_2;
    Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
            vec![vec![1., 1., 0.], vec![1., 1., 1.]],
            vec![vec![0., 1., 0.], vec![0., 1., 1.]],
            vec![vec![-1., 1., 0.], vec![-1., 1., 1.]],
            vec![vec![-1., 0., 0.], vec![-1., 0., 1.]],
            vec![vec![-1., -1., 0.], vec![-1., -1., 1.]],
            vec![vec![0., -1., 0.], vec![0., -1., 1.]],
            vec![vec![1., -1., 0.], vec![1., -1., 1.]],
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
        ],
        weights: vec![
            vec![1., 1.],
            vec![p, p],
            vec![1., 1.],
            vec![p, p],
            vec![1., 1.],
            vec![p, p],
            vec![1., 1.],
            vec![p, p],
            vec![1., 1.],
        ],
        periodic_u: false,
        periodic_v: false,
    }
}
fn periodic_cylinder() -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
            vec![vec![0., 1., 0.], vec![0., 1., 1.]],
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
        ],
        weights: vec![vec![1., 1.]; 3],
        periodic_u: true,
        periodic_v: false,
    }
}
fn singular_surface() -> Surface {
    let mut s = plane();
    s.control_points[0][0] = vec![0., 0., 0.];
    s.control_points[0][1] = vec![0., 0., 0.];
    s.control_points[1][0] = vec![0., 0., 0.];
    s.control_points[1][1] = vec![0., 0., 0.];
    s
}
fn pcurve_line() -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.2, 0.2], vec![0.8, 0.6]],
        weights: vec![1., 1.],
        periodic: false,
    }
}

#[test]
fn feature_01_batch_curve_jets_matches_rational_derivatives() {
    let c = quarter_circle();
    let got = curve_batch_jets(&c, &[0., 0.25, 1.], 3).unwrap();
    assert_eq!(got.len(), 3);
    for item in got {
        close_vec(
            &item.derivatives[2],
            &c.derivatives(item.parameter, 3).unwrap()[2],
            1e-13,
        );
    }
    assert!(curve_batch_jets(&c, &[f64::NAN], 1).is_err());
}

#[test]
fn feature_02_batch_surface_jets_preserves_mixed_layout() {
    let s = rational_paraboloid();
    let got = surface_batch_jets(&s, &[[0.2, 0.4], [0.7, 0.1]], 2).unwrap();
    assert_eq!(
        got[0].derivatives.iter().map(Vec::len).collect::<Vec<_>>(),
        [3, 2, 1]
    );
    close_vec(
        &got[0].derivatives[1][1],
        &s.derivatives(0.2, 0.4, 2).unwrap()[1][1],
        1e-13,
    );
}

#[test]
fn feature_03_homogeneous_curve_jet_recovers_rational_point_and_derivative() {
    let c = quarter_circle();
    let h = curve_homogeneous_jet(&c, 0.3, 2).unwrap().derivatives;
    let point = c.evaluate(0.3).unwrap();
    for a in 0..3 {
        close(h[0][a] / h[0][3], point.point[a], 1e-14);
    }
    let quotient = (h[1][0] * h[0][3] - h[0][0] * h[1][3]) / h[0][3].powi(2);
    close(quotient, point.d1.unwrap()[0], 1e-13);
}

#[test]
fn feature_04_homogeneous_surface_jet_recovers_mixed_rational_derivative() {
    let s = rational_paraboloid();
    let h = surface_homogeneous_jet(&s, [0.4, 0.7], 2)
        .unwrap()
        .derivatives;
    let e = s.derivatives(0.4, 0.7, 2).unwrap();
    for a in 0..3 {
        close(h[0][0][a] / h[0][0][3], e[0][0][a], 1e-13);
    }
    let expected = (h[1][0][2] * h[0][0][3] - h[0][0][2] * h[1][0][3]) / h[0][0][3].powi(2);
    close(expected, e[1][0][2], 1e-13);
}

#[test]
fn feature_05_span_bounds_exclude_distant_nonlocal_poles() {
    let c = multispan_curve();
    let b = curve_span_bounds(&c, 2).unwrap();
    assert_eq!(b.max, vec![2., 2., 0.]);
    for i in 0..=32 {
        let p = c.evaluate(i as f64 / 32.).unwrap().point;
        assert!(p
            .iter()
            .zip(&b.min)
            .zip(&b.max)
            .all(|((&x, &lo), &hi)| lo <= x && x <= hi));
    }
    assert!(curve_span_bounds(&c, 0).is_err());
}

#[test]
fn feature_06_patch_bounds_enclose_samples_and_are_local() {
    let s = rational_paraboloid();
    let b = surface_patch_bounds(&s, [[0., 0.25], [0., 1.]]).unwrap();
    assert!(b.max[2] <= 1.);
    for i in 0..=8 {
        let p = s.evaluate(0.25 * i as f64 / 8., 0.3).unwrap().point;
        for a in 0..3 {
            assert!(b.min[a] <= p[a] && p[a] <= b.max[a]);
        }
    }
    assert!(surface_patch_bounds(&s, [[-0.1, 0.2], [0., 1.]]).is_err());
}

#[test]
fn feature_07_endpoint_frames_use_one_sided_circle_jets() {
    let frames = curve_endpoint_frames(&quarter_circle()).unwrap();
    close_vec(&frames[0].origin, &[1., 0., 0.], 1e-14);
    close_vec(&frames[0].tangent, &[0., 1., 0.], 1e-13);
    close_vec(&frames[1].origin, &[0., 1., 0.], 1e-14);
    for f in frames {
        close(f.curvature, 1., 1e-12);
    }
    let line = Curve::from_polyline(vec![vec![0., 0., 0.], vec![1., 0., 0.]]).unwrap();
    assert!(curve_endpoint_frames(&line).is_err());
}

#[test]
fn feature_08_span_frames_visit_each_nonempty_span() {
    let c = quarter_circle();
    let f = curve_span_frames(&c).unwrap();
    assert_eq!(f.len(), 1);
    close(f[0].parameter, 0.5, 0.);
    close(f[0].curvature, 1., 1e-12);
    assert!(norm(f[0].normal) > 0.999999);
}

#[test]
fn feature_09_tangent_plane_is_orthonormal_and_implicitly_consistent() {
    let p = surface_tangent_plane(&rational_paraboloid(), [0.4, 0.2]).unwrap();
    close(norm(p.tangent_u), 1., 1e-13);
    close(norm(p.tangent_v), 1., 1e-13);
    close(dot(p.tangent_u, p.tangent_v), 0., 1e-13);
    close(dot(p.normal, p.origin), p.offset, 1e-13);
    assert!(surface_tangent_plane(&singular_surface(), [0., 0.5]).is_err());
}

#[test]
fn feature_10_fundamental_forms_match_paraboloid_graph() {
    let s = rational_paraboloid();
    s.validate().unwrap();
    // Replace unequal weights so this fixture is exactly z=x².
    let mut polynomial = s;
    polynomial.weights = vec![vec![1.; 2]; 3];
    let f = surface_fundamental_forms(&polynomial, [0.4, 0.7]).unwrap();
    close(f.first[0][0], 1. + 4. * 0.4f64.powi(2), 1e-12);
    assert!(
        (f.second[0][0] - 2. / (1. + 4. * 0.4f64.powi(2)).sqrt()).abs() < 1e-12,
        "{f:?}"
    );
    close(f.metric_determinant, f.first[0][0], 1e-12);
}

#[test]
fn feature_11_normal_curvature_depends_on_direction() {
    let mut s = rational_paraboloid();
    s.weights = vec![vec![1.; 2]; 3];
    let ku = surface_normal_curvature(&s, [0.4, 0.2], [1., 0.]).unwrap();
    let kv = surface_normal_curvature(&s, [0.4, 0.2], [0., 3.]).unwrap();
    close(kv, 0., 1e-14);
    close(ku, 2. / (1. + 4. * 0.4f64.powi(2)).powf(1.5), 1e-12);
    assert!(surface_normal_curvature(&s, [0.4, 0.2], [0., 0.]).is_err());
}

#[test]
fn feature_12_curve_on_surface_decomposes_curvature() {
    let m = curve_on_surface_measures(&plane(), &pcurve_line(), 0.4).unwrap();
    close(m.normal_curvature, 0., 1e-14);
    close(m.geodesic_curvature, 0., 1e-14);
    close(m.curvature, 0., 1e-14);
    close(
        m.area_stretch,
        (9. * 0.6f64.powi(2) + 4. * 0.4f64.powi(2)).sqrt()
            / (0.6f64.powi(2) + 0.4f64.powi(2)).sqrt(),
        1e-13,
    );
    let mut outside = pcurve_line();
    outside.control_points[0][0] = 2.;
    assert!(curve_on_surface_measures(&plane(), &outside, 0.).is_err());
}

#[test]
fn feature_13_uv_jacobian_inverts_metric_and_scales_area() {
    let j = surface_uv_jacobian(&plane(), [0.3, 0.4]).unwrap();
    close(j.matrix[0][0], 3., 1e-14);
    close(j.matrix[1][1], 2., 1e-14);
    assert_eq!(j.matrix[2], [0., 0.]);
    close(j.determinant, 36., 1e-13);
    close(j.gram_inverse[0][0], 1. / 9., 1e-13);
    close(j.gram_inverse[1][1], 1. / 4., 1e-13);
}

#[test]
fn feature_14_singularity_diagnostics_detects_collapsed_pole() {
    let good = surface_singularity_diagnostics(&plane(), [0.2, 0.3], 1e-8).unwrap();
    close(good.tangent_angle_sine, 1., 1e-13);
    assert!(!good.is_near_singular);
    let pole = surface_singularity_diagnostics(&singular_surface(), [0., 0.5], 1e-8).unwrap();
    assert!(pole.is_stationary && pole.is_near_singular);
    assert!(pole.metric_condition_number.is_infinite());
}

#[test]
fn feature_15_periodic_unwrap_tracks_winding_and_evaluation() {
    let c = periodic_curve();
    let q = unwrap_periodic_curve_parameter(&c, 4.25).unwrap();
    assert_eq!(q.winding, 2);
    close(q.parameter, 0.25, 1e-14);
    close_vec(
        &c.evaluate(q.parameter).unwrap().point,
        &[0.25, 0., 0.],
        1e-14,
    );
    assert!(unwrap_periodic_curve_parameter(&quarter_circle(), 0.2).is_err());
}

#[test]
fn feature_16_periodic_surface_chart_maps_both_coordinates() {
    let s = periodic_cylinder();
    let q = periodic_surface_chart(&s, [4.25, 0.75]).unwrap();
    assert_eq!(q.cells, [2, 0]);
    close(q.uv[0], 0.25, 1e-14);
    close(q.normalized[0], 0.125, 1e-14);
    close(q.normalized[1], 0.75, 1e-14);
    close_vec(
        &s.evaluate(q.uv[0], q.uv[1]).unwrap().point,
        &s.evaluate(0.25, 0.75).unwrap().point,
        1e-14,
    );
}

#[test]
fn feature_17_iso_curve_frame_combines_curve_and_transverse_tangent() {
    let q = iso_curve_frame(&cylinder(), Axis::U, 0.5, 0.25).unwrap();
    assert_eq!(q.curve.degree, 1);
    close(dot(q.curve_tangent, q.surface_normal), 0., 1e-12);
    close(dot(q.transverse_tangent, q.surface_normal), 0., 1e-12);
    close(q.surface_point[2], 0.25, 1e-13);
}

#[test]
fn feature_18_curve_ranked_projection_handles_multiple_queries() {
    let result = curve_ranked_projections(
        &quarter_circle(),
        &[vec![0., 0., 0.], vec![1., 1., 0.]],
        ProjectionOptions {
            samples: 20,
            rank: 2,
            ..ProjectionOptions::default()
        },
    )
    .unwrap();
    assert_eq!(result.candidates.len(), 2);
    assert!(!result.candidates[0].is_empty());
    for (i, candidates) in result.candidates.iter().enumerate() {
        assert!(candidates.iter().all(|c| c.query_index == i));
        assert!(candidates
            .windows(2)
            .all(|w| w[0].distance <= w[1].distance));
    }
    close(result.candidates[0][0].distance, 1., 1e-8);
}

#[test]
fn feature_19_surface_ranked_projection_finds_plane_stationary_point() {
    let result = surface_ranked_projections(
        &plane(),
        &[[1.2, 0.8, 2.], [2.4, 1.5, -1.]],
        ProjectionOptions {
            samples: 6,
            rank: 2,
            ..ProjectionOptions::default()
        },
    )
    .unwrap();
    close(result.candidates[0][0].parameters[0], 0.4, 1e-7);
    close(result.candidates[0][0].parameters[1], 0.4, 1e-7);
    close(result.candidates[0][0].distance, 2., 1e-8);
    assert!(result.candidates[0][0].residual_norm < 1e-6);
}

#[test]
fn feature_20_curve_distance_certificate_has_valid_global_enclosure() {
    let c = quarter_circle();
    let q = [2., 2., 0.];
    let certificate = curve_distance_certificate(&c, &q, 32).unwrap();
    assert!(certificate.lower <= certificate.upper);
    assert_eq!(certificate.samples, 33);
    let reference = c
        .sample_uniform(128, true)
        .unwrap()
        .iter()
        .map(|p| {
            p.iter()
                .zip(q)
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    assert!(certificate.lower <= reference + 1e-13 && certificate.upper >= reference - 1e-8);
}

#[test]
fn feature_21_surface_distance_certificate_has_valid_global_enclosure() {
    let s = plane();
    let q = [1.5, 1., 4.];
    let certificate = surface_distance_certificate(&s, q, [4, 4]).unwrap();
    close(certificate.lower, 4., 1e-13);
    close(certificate.upper, 4., 1e-13);
    assert_eq!(certificate.samples, 25);
    assert!(surface_distance_certificate(&s, q, [0, 2]).is_err());
}

#[test]
fn feature_22_adaptive_sampling_refines_curved_not_linear_geometry() {
    let curved = curve_adaptive_sampling(&quarter_circle(), 1e-5, 12).unwrap();
    assert!(curved.split_intervals > 0);
    assert!(curved.max_midpoint_chord_error > 1e-5);
    assert_eq!(curved.unresolved_intervals, 0);
    close(curved.max_curvature, 1., 1e-8);
    let line = Curve::from_polyline(vec![vec![0., 0., 0.], vec![1., 0., 0.]]).unwrap();
    let flat = curve_adaptive_sampling(&line, 1e-8, 4).unwrap();
    assert_eq!(flat.points.len(), 2);
}

#[test]
fn feature_23_sampled_curve_curvature_range_tracks_unit_circle() {
    let r = curve_sampled_curvature_range(&quarter_circle(), 8).unwrap();
    close(r.minimum, 1., 1e-10);
    close(r.maximum, 1., 1e-10);
    assert_eq!(r.samples, 8);
    assert!(r.minimum_parameter[0] > 0. && r.minimum_parameter[0] < 1.);
}

#[test]
fn feature_24_sampled_surface_curvature_ranges_distinguish_cylinder() {
    let ranges = surface_sampled_curvature_ranges(&cylinder(), [8, 2]).unwrap();
    close(ranges[0].minimum, 0., 1e-10);
    close(ranges[0].maximum, 0., 1e-10);
    close(ranges[1].minimum, -0.5, 1e-8);
    close(ranges[1].maximum, -0.5, 1e-8);
    assert_eq!(ranges[0].samples, 16);
}

#[test]
fn feature_25_quality_report_checks_seams_and_flags_degeneracy() {
    let s = periodic_cylinder();
    let q = surface_quality_report(&s, [4, 2], 1e-8).unwrap();
    assert_eq!(q.samples, 8);
    assert_eq!(q.singular_samples, 0);
    close(q.weight_ratio, 1., 0.);
    close(q.periodic_seam_position_errors[0].unwrap(), 0., 1e-14);
    close(
        q.periodic_seam_tangent_errors[0].unwrap(),
        8.0f64.sqrt(),
        1e-13,
    );
    assert!(q.periodic_seam_position_errors[1].is_none());
    let bad = surface_quality_report(&singular_surface(), [2, 2], 1e-8).unwrap();
    assert!(bad.singular_samples > 0);
}
