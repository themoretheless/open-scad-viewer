use nurbs_core::{
    practical_operations::*, surface::Axis, NurbsCurve as Curve, NurbsSurface as Surface,
};

fn assert_close(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (axis, (&a, &b)) in actual.iter().zip(expected).enumerate() {
        assert!((a - b).abs() <= tolerance, "axis {axis}: {a} != {b}");
    }
}

fn cubic() -> Curve {
    Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![0.3, 0.8, 0.2],
            vec![0.7, -0.4, 0.6],
            vec![1., 0.2, 0.],
        ],
        weights: vec![1.; 4],
        periodic: false,
    }
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
    nurbs_core::primitives::line(a, b).unwrap()
}

fn patch(z00: f64, z10: f64, z01: f64, z11: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z00], vec![0., 1., z01]],
            vec![vec![1., 0., z10], vec![1., 1., z11]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn reverse_to_domain_reverses_geometry_on_the_requested_clock() {
    let source = cubic();
    let reversed = reverse_curve_to_domain(&source, [10., 14.]).unwrap();
    assert_eq!(reversed.domain(), [10., 14.]);
    for t in [0., 0.13, 0.5, 0.91, 1.] {
        let original = source.evaluate(t).unwrap().point;
        let actual = reversed.evaluate(14. - 4. * t).unwrap().point;
        assert_close(&actual, &original, 1e-12);
    }
    assert!(reverse_curve_to_domain(&source, [2., 2.]).is_err());
}

#[test]
fn multi_split_preserves_all_pieces_and_ordered_seams() {
    let source = cubic().insert(0.4, 1).unwrap();
    let pieces = split_curve_at_many(&source, &[0.2, 0.4, 0.8]).unwrap();
    assert_eq!(pieces.len(), 4);
    let mut left = 0.;
    for (piece, &right) in pieces.iter().zip(&[0.2, 0.4, 0.8, 1.]) {
        assert_eq!(piece.domain(), [left, right]);
        assert_close(
            &piece.evaluate((left + right) / 2.).unwrap().point,
            &source.evaluate((left + right) / 2.).unwrap().point,
            1e-12,
        );
        left = right;
    }
    assert!(split_curve_at_many(&source, &[0.7, 0.2]).is_err());
}

#[test]
fn surface_cross_split_materializes_four_exact_subdomains() {
    let source = patch(0., 1., 2., 4.);
    let pieces = split_surface_grid(&source, 0.25, 0.6).unwrap();
    for (i, row) in pieces.iter().enumerate() {
        for (j, piece) in row.iter().enumerate() {
            assert_close(
                &piece
                    .evaluate_validated(0.1 + i as f64 * 0.25, 0.2 + j as f64 * 0.6)
                    .unwrap()
                    .point,
                &source
                    .evaluate(0.1 + i as f64 * 0.25, 0.2 + j as f64 * 0.6)
                    .unwrap()
                    .point,
                1e-14,
            );
        }
    }
    assert!(split_surface_grid(&source, 0., 0.5).is_err());
}

#[test]
fn curve_basis_matching_unifies_degree_and_knots_without_geometry_loss() {
    let a = cubic().insert(0.3, 1).unwrap();
    let b = line([1., 0.2, 0.], [2., 0., 1.]).insert(0.7, 1).unwrap();
    let compatible = make_curves_compatible(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(compatible[0].degree, 3);
    assert_eq!(compatible[1].degree, 3);
    assert_eq!(compatible[0].knots, compatible[1].knots);
    for t in [0., 0.3, 0.51, 0.7, 1.] {
        assert_close(
            &compatible[0].evaluate(t).unwrap().point,
            &a.evaluate(t).unwrap().point,
            1e-11,
        );
        assert_close(
            &compatible[1].evaluate(t).unwrap().point,
            &b.evaluate(t).unwrap().point,
            1e-11,
        );
    }
}

#[test]
fn surface_axis_matching_leaves_transverse_basis_and_points_unchanged() {
    let a = patch(0., 1., 0., 1.);
    let b = patch(1., 2., 1., 2.)
        .edit_axis(Axis::U, |c| c.elevate(2))
        .unwrap();
    let compatible = make_surface_axes_compatible(&[a.clone(), b.clone()], Axis::U).unwrap();
    assert_eq!(compatible[0].degree_u, 2);
    assert_eq!(compatible[0].knots_u, compatible[1].knots_u);
    assert_eq!(compatible[0].knots_v, a.knots_v);
    for (u, v) in [(0., 0.), (0.2, 0.8), (1., 1.)] {
        assert_close(
            &compatible[0].evaluate(u, v).unwrap().point,
            &a.evaluate(u, v).unwrap().point,
            1e-11,
        );
        assert_close(
            &compatible[1].evaluate(u, v).unwrap().point,
            &b.evaluate(u, v).unwrap().point,
            1e-11,
        );
    }
}

#[test]
fn ruled_orientation_reverses_only_the_crossed_second_rail() {
    let a = line([0., 0., 0.], [1., 0., 0.]);
    let b = line([1., 1., 0.], [0., 1., 0.]);
    let (surface, reversed) = ruled_surface_best_orientation(&a, &b).unwrap();
    assert!(reversed);
    for t in [0., 0.3, 1.] {
        assert_close(
            &surface.evaluate(t, 0.5).unwrap().point,
            &[t, 0.5, 0.],
            1e-12,
        );
    }
    let (_, direct) = ruled_surface_best_orientation(&a, &b.reverse().unwrap()).unwrap();
    assert!(!direct);
}

#[test]
fn bilinear_coons_reproduces_corners_and_nonplanar_bilinear_interior() {
    let corners = [[0., 0., 1.], [2., 0., 2.], [2., 3., -1.], [0., 3., 4.]];
    let surface = bilinear_coons_patch(corners).unwrap();
    for (uv, expected) in [
        ([0., 0.], corners[0]),
        ([1., 0.], corners[1]),
        ([1., 1.], corners[2]),
        ([0., 1.], corners[3]),
    ] {
        assert_close(
            &surface.evaluate(uv[0], uv[1]).unwrap().point,
            &expected,
            0.,
        );
    }
    let (u, v) = (0.25, 0.75);
    let expected: [f64; 3] = std::array::from_fn(|k| {
        (1. - u) * (1. - v) * corners[0][k]
            + u * (1. - v) * corners[1][k]
            + u * v * corners[2][k]
            + (1. - u) * v * corners[3][k]
    });
    assert_close(&surface.evaluate(u, v).unwrap().point, &expected, 1e-14);
}

#[test]
fn oriented_cylinder_sector_satisfies_radial_and_axial_invariants() {
    let base = [2., -1., 4.];
    let axis = [1., 2., 3.];
    let unit = {
        let n = (14f64).sqrt();
        axis.map(|x| x / n)
    };
    let surface = oriented_cylinder_sector(base, axis, 2., 5., -30., 120.).unwrap();
    for (u, v) in [(0., 0.), (0.2, 0.7), (1., 1.)] {
        let p = surface.evaluate(u, v).unwrap().point;
        let q: [f64; 3] = std::array::from_fn(|k| p[k] - base[k]);
        let axial: f64 = q.iter().zip(unit).map(|(a, b)| a * b).sum();
        let radial2: f64 = q.iter().map(|x| x * x).sum::<f64>() - axial * axial;
        assert!((radial2 - 4.).abs() < 1e-11);
        assert!((axial - 5. * v).abs() < 1e-11);
    }
    assert!(oriented_cylinder_sector(base, [0.; 3], 2., 5., 0., 90.).is_err());
}

#[test]
fn oriented_frustum_sector_interpolates_radius_and_supports_an_apex() {
    let base = [1., 2., 3.];
    let axis = [0., 0., 2.];
    let surface = oriented_cone_frustum_sector(base, axis, 3., 0., 4., 0., 90.).unwrap();
    for u in [0., 0.3, 1.] {
        for v in [0., 0.4, 1.] {
            let p = surface.evaluate(u, v).unwrap().point;
            assert!(((p[0] - 1.).hypot(p[1] - 2.) - 3. * (1. - v)).abs() < 1e-11);
            assert!((p[2] - 3. - 4. * v).abs() < 1e-11);
        }
    }
    assert!(oriented_cone_frustum_sector(base, axis, 0., 0., 4., 0., 90.).is_err());
}

#[test]
fn hermite_interpolation_hits_sites_and_authored_parametric_derivatives() {
    let parameters = [0., 0.5, 2.];
    let points = vec![vec![0., 0.], vec![1., 1.], vec![0., 0.]];
    let curve =
        interpolate_curve_with_end_tangents(&parameters, &points, &[1., 1.], &[1., -1.]).unwrap();
    for (&u, point) in parameters.iter().zip(&points) {
        assert_close(&curve.evaluate(u).unwrap().point, point, 1e-11);
    }
    assert_close(
        curve.evaluate(0.).unwrap().d1.as_ref().unwrap(),
        &[1., 1.],
        1e-10,
    );
    assert_close(
        curve.evaluate(2.).unwrap().d1.as_ref().unwrap(),
        &[1., -1.],
        1e-10,
    );
}

#[test]
fn constrained_least_squares_recovers_a_cubic_and_pins_both_ends() {
    let source = cubic();
    let samples: Vec<_> = (0..=12)
        .map(|i| {
            let t = i as f64 / 12.;
            FitPoint {
                parameter: t,
                point: source.evaluate(t).unwrap().point,
            }
        })
        .collect();
    let report = fit_curve_least_squares_constrained(&samples, 3, 4).unwrap();
    assert!(report.max_residual < 1e-10, "{}", report.max_residual);
    assert_eq!(report.curve.control_points[0], source.control_points[0]);
    assert_eq!(
        report.curve.control_points.last(),
        source.control_points.last()
    );
    assert!(fit_curve_least_squares_constrained(&samples, 3, 20).is_err());
}

#[test]
fn fixed_weight_rational_fit_recovers_quarter_circle() {
    let source = nurbs_core::primitives::circle_arc([0.; 3], [0., 0., 1.], 2., 0., 90.).unwrap();
    let samples: Vec<_> = (0..=16)
        .map(|i| {
            let t = i as f64 / 16.;
            FitPoint {
                parameter: t,
                point: source.evaluate(t).unwrap().point,
            }
        })
        .collect();
    let report = fit_rational_curve_fixed_weights(&samples, 2, 3, &source.weights).unwrap();
    assert!(report.max_residual < 1e-10, "{}", report.max_residual);
    assert_eq!(report.curve.weights, source.weights);
    for t in [0.2, 0.5, 0.9] {
        assert_close(
            &report.curve.evaluate(t).unwrap().point,
            &source.evaluate(t).unwrap().point,
            1e-10,
        );
    }
    assert!(fit_rational_curve_fixed_weights(&samples, 2, 3, &[1., -1., 1.]).is_err());
}

#[test]
fn bounded_simplification_removes_a_redundant_inserted_knot() {
    let original = cubic();
    let refined = original.insert(0.5, 1).unwrap();
    let report = simplify_curve_bounded(&refined, 1e-9, 1, 41).unwrap();
    assert_eq!(report.curve.control_points.len(), 4);
    assert!(report.max_residual <= 1e-9);
    for t in [0., 0.2, 0.5, 0.8, 1.] {
        assert_close(
            &report.curve.evaluate(t).unwrap().point,
            &original.evaluate(t).unwrap().point,
            1e-8,
        );
    }
    let curved = cubic();
    assert!(simplify_curve_bounded(&curved.insert(0.4, 1).unwrap(), 0., 1, 41).is_err());
}

#[test]
fn bounded_degree_reduction_recovers_an_elevated_parabola() {
    let parabola = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 1.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let elevated = parabola.elevate(3).unwrap();
    let report = reduce_curve_degree_bounded(&elevated, 1e-9, 31).unwrap();
    assert_eq!(report.curve.degree, 2);
    assert!(report.max_residual < 1e-9);
    for t in [0., 0.25, 0.7, 1.] {
        assert_close(
            &report.curve.evaluate(t).unwrap().point,
            &parabola.evaluate(t).unwrap().point,
            1e-9,
        );
    }
}

#[test]
fn bounded_curve_knot_repairs_tiny_spans_and_rejects_large_changes() {
    let mut source = cubic().insert(0.5, 1).unwrap();
    source = source.insert(0.5 + 1e-12, 1).unwrap();
    let report = repair_curve_knot_spacing_bounded(&source, 1e-8, 1e-6, 51).unwrap();
    assert!(report.changed_knots >= 2);
    assert!(report.max_sample_deviation <= 1e-6);
    assert_eq!(report.curve.domain(), source.domain());
    assert!(repair_curve_knot_spacing_bounded(&source, 0.6, 0., 51).is_err());
}

#[test]
fn localized_curve_edit_has_compact_support_and_fixed_weights() {
    let source = cubic();
    let edited = localized_curve_displacement(&source, 0.5, 0.4, &[0., 0., 2.]).unwrap();
    assert_eq!(edited.control_points[0], source.control_points[0]);
    assert_eq!(edited.control_points[3], source.control_points[3]);
    assert_ne!(edited.control_points[1], source.control_points[1]);
    assert_eq!(edited.weights, source.weights);
    assert!(localized_curve_displacement(&source, 0.5, 0., &[0.; 3]).is_err());
}

#[test]
fn localized_surface_edit_moves_only_the_selected_parameter_neighborhood() {
    let source = patch(0., 0., 0., 0.);
    let edited =
        localized_surface_displacement(&source, [0.5, 0.5], [0.4, 0.4], [0., 0., 1.]).unwrap();
    // Bilinear Greville sites are corners, hence all lie outside this compact support.
    assert_eq!(edited.control_points, source.control_points);
    let wide = localized_surface_displacement(&source, [0.5, 0.5], [1., 1.], [0., 0., 1.]).unwrap();
    assert_ne!(wide.control_points, source.control_points);
    assert!(localized_surface_displacement(&source, [0.5, 0.5], [-1., 1.], [0.; 3]).is_err());
}

#[test]
fn local_plane_flattening_reaches_plane_at_center_and_decays_outside() {
    let source = patch(1., 1., 1., 1.);
    let flattened =
        flatten_surface_toward_plane(&source, [0.5, 0.5], [2., 2.], 1., [0.; 3], [0., 0., 1.])
            .unwrap();
    for (i, row) in flattened.control_points.iter().enumerate() {
        for (j, point) in row.iter().enumerate() {
            let greville: f64 = if i == 0 { 0. } else { 1. };
            let gv: f64 = if j == 0 { 0. } else { 1. };
            let d = (((greville - 0.5) / 2.).powi(2) + ((gv - 0.5) / 2.).powi(2)).sqrt();
            let t = 1. - d;
            let support = t * t * t * (10. + t * (-15. + 6. * t));
            assert!((point[2] - (1. - support)).abs() < 1e-14);
        }
    }
    assert!(
        flatten_surface_toward_plane(&source, [0.5; 2], [1.; 2], 1., [0.; 3], [0.; 3]).is_err()
    );
}

#[test]
fn cubic_curve_bridges_match_positions_and_parametric_tangents() {
    let a = line([0., 0., 0.], [1., 0., 0.]);
    let b = line([2., 1., 0.], [3., 1., 1.]);
    let chain = bridge_curve_chain_cubic(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(chain.len(), 3);
    let bridge = &chain[1];
    assert_close(&bridge.evaluate(0.).unwrap().point, &[1., 0., 0.], 1e-12);
    assert_close(&bridge.evaluate(1.).unwrap().point, &[2., 1., 0.], 1e-12);
    assert_close(
        bridge.evaluate(0.).unwrap().d1.as_ref().unwrap(),
        &[1., 0., 0.],
        1e-12,
    );
    assert_close(
        bridge.evaluate(1.).unwrap().d1.as_ref().unwrap(),
        &[1., 0., 1.],
        1e-12,
    );
}

#[test]
fn ruled_surface_row_bridges_preserve_patch_boundaries() {
    let a = patch(0., 0., 0., 0.);
    let mut b = patch(0., 0., 0., 0.);
    for point in b.control_points.iter_mut().flatten() {
        point[0] += 2.;
        point[2] += 1.;
    }
    let chain = bridge_surface_row_ruled(&[a, b], Axis::U).unwrap();
    assert_eq!(chain.len(), 3);
    let bridge = &chain[1];
    assert_close(
        &bridge.evaluate(0., 0.4).unwrap().point,
        &[1., 0.4, 0.],
        1e-12,
    );
    assert_close(
        &bridge.evaluate(1., 0.4).unwrap().point,
        &[2., 0.4, 1.],
        1e-12,
    );
    assert_close(
        &bridge.evaluate(0.5, 0.4).unwrap().point,
        &[1.5, 0.4, 0.5],
        1e-12,
    );
}

#[test]
fn curve_plane_projection_is_the_orthogonal_affine_image() {
    let source = cubic();
    let projected = project_curve_to_plane(&source, [0., 0., 2.], [0., 0., 2.]).unwrap();
    for t in [0., 0.3, 1.] {
        let p = projected.evaluate(t).unwrap().point;
        let q = source.evaluate(t).unwrap().point;
        assert_close(&p, &[q[0], q[1], 2.], 1e-12);
    }
    assert_eq!(projected.weights, source.weights);
}

#[test]
fn curve_plane_mirror_handles_oblique_planes_and_preserves_basis() {
    let source = cubic();
    let mirrored = mirror_curve_about_plane(&source, [0., 0., 2.], [0., 0., 5.]).unwrap();
    for t in [0., 0.4, 1.] {
        let p = mirrored.evaluate(t).unwrap().point;
        let q = source.evaluate(t).unwrap().point;
        assert_close(&p, &[q[0], q[1], 4. - q[2]], 1e-12);
    }
    assert_eq!(mirrored.knots, source.knots);
}

#[test]
fn surface_plane_mirror_reflects_points_and_preserves_cross_product_normal() {
    let source = patch(0., 0., 0., 0.);
    let mirrored = mirror_surface_about_plane(&source, [0., 0., 1.], [0., 0., 1.]).unwrap();
    for (u, v) in [(0., 0.), (0.3, 0.7), (1., 1.)] {
        let p = mirrored.evaluate(u, v).unwrap().point;
        let q = source.evaluate(u, v).unwrap().point;
        assert_close(&p, &[q[0], q[1], 2. - q[2]], 1e-12);
        let a = mirrored.evaluate(u, v).unwrap().unit_normal().unwrap();
        let b = source.evaluate(u, v).unwrap().unit_normal().unwrap();
        // det(R) * R * n is the cross-product transform for a reflection R.
        assert_close(&a, &b, 1e-12);
    }
}

#[test]
fn surface_least_squares_fixed_corners_recovers_a_bilinear_field() {
    let mut samples = Vec::new();
    for i in 0..=4 {
        for j in 0..=2 {
            let u = i as f64 / 4.;
            let v = j as f64 / 2.;
            samples.push(SurfaceSample {
                uv: [u, v],
                point: [u, v, 2. * u - 3. * v + 0.5],
            });
        }
    }
    let report = fit_surface_least_squares_fixed_corners(&samples, [1, 1], [3, 2], 1e-10).unwrap();
    assert!(report.max_residual < 1e-10, "{}", report.max_residual);
    for sample in samples
        .iter()
        .filter(|s| (s.uv[0] == 0. || s.uv[0] == 1.) && (s.uv[1] == 0. || s.uv[1] == 1.))
    {
        assert_close(
            &report
                .surface
                .evaluate(sample.uv[0], sample.uv[1])
                .unwrap()
                .point,
            &sample.point,
            1e-11,
        );
    }
    assert!(fit_surface_least_squares_fixed_corners(&samples[..8], [1, 1], [3, 2], 1.).is_err());
}

#[test]
fn bounded_surface_knot_repair_audits_both_axes() {
    let mut source = patch(0., 1., 2., 4.);
    source.knots_u = vec![0., 0., 0., 0.5, 0.5 + 1e-12, 1., 1., 1.];
    source.degree_u = 2;
    source.control_points = vec![
        vec![vec![0., 0., 0.], vec![0., 1., 2.]],
        vec![vec![0.2, 0., 0.2], vec![0.2, 1., 2.2]],
        vec![vec![0.4, 0., 0.4], vec![0.4, 1., 2.4]],
        vec![vec![0.7, 0., 0.7], vec![0.7, 1., 3.2]],
        vec![vec![1., 0., 1.], vec![1., 1., 4.]],
    ];
    source.weights = vec![vec![1.; 2]; 5];
    source.validate().unwrap();
    let report = repair_surface_knot_spacing_bounded(&source, Axis::U, 1e-8, 1e-6, 9).unwrap();
    assert_eq!(report.changed_knots, 2);
    assert!(report.max_sample_deviation <= 1e-6);
    assert_eq!(report.surface.knots_v, source.knots_v);
    assert!(repair_surface_knot_spacing_bounded(&source, Axis::U, 0.6, 0., 9).is_err());
}
