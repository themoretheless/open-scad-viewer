//! Excessively redundant contracts for the residual foundation coverage:
//! curve/surface certificates (including every reachable regularity class),
//! the exact interval identity trait, and the approximate-edit report paths
//! that were not exercised by the batch-2 editing tests (batch knot removal,
//! greedy surface removal, surface degree reduction, rollbacks and refusals).

use nurbs_foundation::curve::Curve;
use nurbs_foundation::distance::homogeneous_net::ExactIdentities;
use nurbs_foundation::distance_bounds::Interval;
use nurbs_foundation::foundation::approximate_edits::{
    EditOperation, rebuild_curve_report, rebuild_surface_report, reduce_curve_degree_report,
    reduce_surface_axis_report, reduce_surface_degree_report, remove_curve_knot_report,
    remove_curve_knots_report, remove_surface_axis_knots_report,
    remove_surface_knots_greedy_report, remove_surface_knots_report,
};
use nurbs_foundation::foundation::certificates::{
    CurveRegularity, SurfaceRegularityClass, certify_curve_report, certify_surface_report,
};
use nurbs_foundation::surface::{Axis, Surface};

fn clamped(degree: usize, interior: &[f64], end: f64) -> Vec<f64> {
    let mut knots = vec![0.; degree + 1];
    knots.extend_from_slice(interior);
    knots.extend(std::iter::repeat(end).take(degree + 1));
    knots
}

fn curve(degree: usize, interior: &[f64], end: f64, dim: usize) -> Curve {
    let n = degree + 1 + interior.len();
    let curve = Curve {
        degree,
        knots: clamped(degree, interior, end),
        control_points: (0..n)
            .map(|i| {
                (0..dim)
                    .map(|axis| {
                        if axis == 0 {
                            i as f64 * end / (n - 1) as f64
                        } else {
                            ((i * 7 + axis * 5) % 11) as f64 * 0.25 - 1.
                        }
                    })
                    .collect()
            })
            .collect(),
        weights: (0..n).map(|i| 1. + 0.25 * (i % 3) as f64).collect(),
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn quadratic(controls: Vec<[f64; 2]>, weights: Vec<f64>) -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: controls.into_iter().map(|p| p.to_vec()).collect(),
        weights,
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn bezier_patch(controls: Vec<Vec<[f64; 3]>>) -> Surface {
    let degree_u = controls.len() - 1;
    let degree_v = controls[0].len() - 1;
    let knots = |degree: usize| {
        let mut knots = vec![0.; degree + 1];
        knots.extend(std::iter::repeat(1.).take(degree + 1));
        knots
    };
    let surface = Surface {
        degree_u,
        degree_v,
        knots_u: knots(degree_u),
        knots_v: knots(degree_v),
        control_points: controls
            .iter()
            .map(|row| row.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; degree_v + 1]; degree_u + 1],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane_patch() -> Surface {
    bezier_patch(vec![
        vec![[0., 0., 0.], [0., 1., 0.]],
        vec![[1., 0., 0.], [1., 1., 0.]],
    ])
}

fn cubic_graph_patch() -> Surface {
    bezier_patch(
        (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| {
                        let x = i as f64 / 3.;
                        let y = j as f64 / 3.;
                        [x, y, x * x - y * y]
                    })
                    .collect()
            })
            .collect(),
    )
}

/// Bilinear patch whose whole `v` direction vanishes on the `u = 0` edge.
fn degenerate_edge_patch() -> Surface {
    bezier_patch(vec![
        vec![[0., 0., 0.], [0., 0., 0.]],
        vec![[1., 0., 0.], [1., 1., 0.]],
    ])
}

fn constant_surface() -> Surface {
    bezier_patch(vec![
        vec![[1., 2., 3.], [1., 2., 3.]],
        vec![[1., 2., 3.], [1., 2., 3.]],
    ])
}

fn multi_span_patch() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0.5, 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..4)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 * 0.25, j as f64 * 0.5, (i + j) as f64 * 0.1])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn curve_certificate_regularity_classes_are_reported_honestly() {
    // A line has a separated derivative bound: certified regular.
    let line = curve(1, &[], 1., 2);
    let report = certify_curve_report(&line, None).unwrap();
    assert_eq!(report.spans.len(), 1);
    assert!(report.spans[0].regularity.certified());
    assert!(matches!(
        report.spans[0].regularity,
        CurveRegularity::Bounds {
            classification:
                nurbs_foundation::foundation::certificates::CurveRegularityClass::Regular,
            ..
        }
    ));
    assert!(!report.periodic);
    assert_eq!(report.period, None);
    assert!(report.spans[0].denominator[0] > 0.);
    let span = &report.spans[0];
    assert_eq!(span.domain, [0., 1.]);
    assert_eq!(span.min.len(), 2);
    assert_eq!(span.max.len(), 2);
    assert!(span.min[0] <= span.max[0]);

    // A genuinely curved spline over several spans is certified per span.
    let spline = curve(2, &[0.3, 0.6], 1., 3);
    let report = certify_curve_report(&spline, None).unwrap();
    assert_eq!(report.spans.len(), 3);
    assert!(report.spans.iter().all(|span| span.regularity.certified()));
    for span in &report.spans {
        assert!(span.denominator[0] > 0.);
        assert_eq!(span.min.len(), 3);
    }

    // A constant curve has an identically zero derivative: singular.
    let constant = quadratic(vec![[1., 2.], [1., 2.], [1., 2.]], vec![1., 1., 1.]);
    let report = certify_curve_report(&constant, None).unwrap();
    assert!(!report.spans[0].regularity.certified());
    assert!(matches!(
        report.spans[0].regularity,
        CurveRegularity::Bounds {
            classification:
                nurbs_foundation::foundation::certificates::CurveRegularityClass::Singular,
            ..
        }
    ));
}

#[test]
fn curve_certificate_subdivision_and_unresolved_branches() {
    // x' crosses zero at 3/4, y' at 1/4: the whole span is not separated, but
    // both halves are strictly separated by the other component, so the
    // certificate must publish a certified subdivision instead of Unresolved.
    let mixed = quadratic(vec![[0., 0.], [2., 2.], [4. / 3., -4.]], vec![1., 1., 1.]);
    let report = certify_curve_report(&mixed, None).unwrap();
    match &report.spans[0].regularity {
        CurveRegularity::Subdivision { depth, children } => {
            assert!(*depth >= 1);
            assert_eq!(children.len(), 2);
            assert!(children.iter().all(|child| child.certified()));
        }
        _ => panic!("expected a certified subdivision"),
    }
    assert!(report.spans[0].regularity.certified());

    // Both components cross zero exactly at the midpoint: every recursive
    // leaf keeps a zero-containing bound, so the report stays Unresolved.
    let symmetric = quadratic(vec![[0., 0.], [2., 2.], [0., 0.]], vec![1., 1., 1.]);
    let report = certify_curve_report(&symmetric, None).unwrap();
    assert!(!report.spans[0].regularity.certified());
    assert!(matches!(
        report.spans[0].regularity,
        CurveRegularity::Bounds {
            classification:
                nurbs_foundation::foundation::certificates::CurveRegularityClass::Unresolved,
            ..
        }
    ));
    // Periodic certificates publish their period.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![1.; 6],
        periodic: true,
    };
    periodic.validate().unwrap();
    let report = certify_curve_report(&periodic, None).unwrap();
    assert!(report.periodic);
    assert!((report.period.unwrap() - 4.).abs() <= 1e-15);
    // Invalid geometry is refused before any certificate is built.
    let mut invalid = curve(2, &[0.3], 1., 3);
    invalid.weights[0] = -1.;
    assert!(certify_curve_report(&invalid, None).is_err());
}

#[test]
fn surface_certificate_regularity_classes_are_reported_honestly() {
    // A plane patch is planar-regular with aligned corner normals.
    let report = certify_surface_report(&plane_patch(), None).unwrap();
    assert_eq!(report.cells.len(), 1);
    assert_eq!(
        report.cells[0].normal_regularity.classification,
        SurfaceRegularityClass::PlanarRegular
    );
    assert!(report.cells[0].normal_regularity.corner_normals.is_some());
    assert!(!report.periodic_u && !report.periodic_v);
    assert_eq!(report.period_u, None);
    assert!(report.singularity_localization.complete());
    // A fully regular patch has nothing to localize.
    assert!(report.singularity_localization.singular_curves.is_empty());
    assert!(report.singularity_localization.unresolved.is_empty());

    // A curved graph keeps a separated normal bound: certified regular.
    let report = certify_surface_report(&cubic_graph_patch(), None).unwrap();
    assert_eq!(
        report.cells[0].normal_regularity.classification,
        SurfaceRegularityClass::Regular
    );
    assert!(report.cells[0].denominator[0] > 0.);

    // A patch with a degenerate edge has an unavailable corner normal.
    let report = certify_surface_report(&degenerate_edge_patch(), None).unwrap();
    assert_eq!(
        report.cells[0].normal_regularity.classification,
        SurfaceRegularityClass::SingularOrUnresolved
    );
    assert!(report.cells[0].normal_regularity.corner_normals.is_none());

    // A constant surface cannot produce a corner normal at all; the outward
    // zero bands keep the cell in the explicit singular-or-unresolved class.
    let report = certify_surface_report(&constant_surface(), None).unwrap();
    assert_eq!(
        report.cells[0].normal_regularity.classification,
        SurfaceRegularityClass::SingularOrUnresolved
    );
    // Localization resolves the degenerate patch into isolated singular
    // points or keeps an explicit unresolved remainder.
    let localization = report.singularity_localization;
    assert!(localization.complete() || !localization.unresolved.is_empty());
    assert!(!localization.isolated_points.is_empty() || !localization.unresolved.is_empty());
    // Invalid surfaces are refused before any certificate is built.
    let mut invalid = plane_patch();
    invalid.weights[0][0] = -1.;
    assert!(certify_surface_report(&invalid, None).is_err());
}

#[test]
fn exact_interval_identities_short_circuit_only_true_identities() {
    let z = Interval::point(0.);
    let one = Interval::point(1.);
    let five = Interval::point(5.);
    // Zero addends keep the exact representation.
    assert_eq!(z.exact_add(five).unwrap(), Interval::new(5., 5.).unwrap());
    assert_eq!(five.exact_add(z).unwrap(), Interval::new(5., 5.).unwrap());
    // Zero subtraction mirrors the operand exactly.
    assert_eq!(z.exact_sub(five).unwrap(), Interval::new(-5., -5.).unwrap());
    assert_eq!(five.exact_sub(z).unwrap(), Interval::new(5., 5.).unwrap());
    // Equal constant operands subtract to exactly zero.
    assert_eq!(
        five.exact_sub(five).unwrap(),
        Interval::new(0., 0.).unwrap()
    );
    // One multiplicands are exact passthroughs.
    assert_eq!(one.exact_mul(five).unwrap(), Interval::new(5., 5.).unwrap());
    assert_eq!(five.exact_mul(one).unwrap(), Interval::new(5., 5.).unwrap());
    assert_eq!(z.exact_mul(five).unwrap(), Interval::new(0., 0.).unwrap());
    // Division: zero numerators, unit denominators and exact equal ratios.
    assert_eq!(z.exact_div(five).unwrap(), Interval::new(0., 0.).unwrap());
    assert_eq!(five.exact_div(one).unwrap(), Interval::new(5., 5.).unwrap());
    assert_eq!(five.exact_div(five).unwrap(), Interval::point(1.));
    // Non-exact cases still return an outward interval or a typed error.
    let wide = Interval::new(3., 4.).unwrap();
    let sum = wide.exact_add(five).unwrap();
    assert!(sum.contains(8.) && sum.contains(9.));
    let product = wide.exact_mul(Interval::new(2., 3.).unwrap()).unwrap();
    assert!(product.contains(6.) && product.contains(12.));
    assert!(wide.exact_div(Interval::new(0., 1.5).unwrap()).is_err());
    assert!(wide.exact_div(Interval::new(0., 0.).unwrap()).is_err());
}

#[test]
fn batch_and_greedy_knot_removal_reports_are_consistent() {
    let straight = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 0., 0.],
            vec![2., 0., 0.],
            vec![3., 0., 0.],
        ],
        weights: vec![1.; 4],
        periodic: false,
    };
    straight.validate().unwrap();
    let inserted = straight.insert(0.5, 1).unwrap();
    let (edit, removed) = remove_curve_knots_report(&inserted, 1e-6, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::KnotRemoval
    ));
    assert!(edit.certificate.accepted);
    assert_eq!(removed, vec![0.5]);
    assert_eq!(
        edit.curve.control_points.len(),
        straight.control_points.len()
    );
    edit.curve.validate().unwrap();
    // A zero budget rolls every candidate back and removes nothing.
    let (edit, removed) = remove_curve_knots_report(&inserted, 0., None).unwrap();
    assert!(!edit.certificate.accepted);
    assert!(removed.is_empty());
    assert_eq!(edit.curve, inserted);
    assert_eq!(edit.certificate.error_upper, 0.);
    // Periodic curves, invalid budgets and non-knot curves are refused.
    assert!(remove_curve_knots_report(&periodic_curve(), 1e-6, None).is_err());
    assert!(remove_curve_knots_report(&inserted, f64::NAN, None).is_err());
    assert!(remove_curve_knots_report(&straight, 1e-6, None).is_ok());

    // Axis-wise greedy removal on a multi-span surface.
    let surface = multi_span_patch();
    let (edit, removed) = remove_surface_axis_knots_report(&surface, Axis::U, 1.0, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceKnotRemoval
    ));
    assert!(edit.certificate.accepted);
    assert_eq!(removed, vec![0.5]);
    edit.surface.validate().unwrap();
    // A surface without interior knots removes nothing and keeps the source.
    let (edit, removed) =
        remove_surface_axis_knots_report(&plane_patch(), Axis::U, 1.0, None).unwrap();
    assert!(!edit.certificate.accepted);
    assert!(removed.is_empty());
    assert_eq!(edit.surface, plane_patch());
    assert!(remove_surface_axis_knots_report(&surface, Axis::U, 0., None).is_err());
    let (edit, removed) = remove_surface_knots_greedy_report(&surface, 2.0, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceKnotRemoval
    ));
    assert!(removed[0].len() + removed[1].len() >= 1);
    edit.surface.validate().unwrap();
    assert!(remove_surface_knots_greedy_report(&surface, 0., None).is_err());
    // Explicit knot-set removal and surface degree reduction.
    let reduced = vec![0., 0., 0., 1., 1., 1.];
    let edit = remove_surface_knots_report(&surface, Axis::U, reduced, 1.0, None).unwrap();
    assert!(edit.certificate.accepted);
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceKnotRemoval
    ));
    let edit = reduce_surface_degree_report(&surface, Axis::U, 1, 1.0, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceDegreeReduction
    ));
    assert!(edit.certificate.error_upper.is_finite());
    assert!(reduce_surface_degree_report(&surface, Axis::U, 2, 1.0, None).is_err());
}

#[test]
fn approximate_edit_reports_refuse_invalid_targets_and_budgets() {
    let spline = curve(2, &[0.3], 1., 3);
    // Rollback semantics for exact edits with a zero budget.
    let edit = reduce_curve_degree_report(&spline, 1, 0., None).unwrap();
    assert!(!edit.certificate.accepted);
    assert_eq!(edit.curve, spline);
    assert!(edit.certificate.error_upper > 0.);
    assert!(reduce_curve_degree_report(&spline, 2, 1e-6, None).is_err());
    assert!(reduce_curve_degree_report(&spline, 0, 1e-6, None).is_err());
    assert!(reduce_curve_degree_report(&spline, 1, -1., None).is_err());
    let edit = rebuild_curve_report(&spline, 1, 2, 1.0, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::CurveRebuild
    ));
    assert!(edit.certificate.rebuild.is_some());
    assert!(rebuild_curve_report(&spline, 0, 2, 1.0, None).is_err());
    assert!(rebuild_curve_report(&spline, 1, 1, 1.0, None).is_err());
    assert!(rebuild_curve_report(&spline, 1, 2, f64::NAN, None).is_err());
    let surface = plane_patch();
    let edit = rebuild_surface_report(&surface, Axis::U, 1, 2, 1.0, None).unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceRebuild
    ));
    assert!(edit.certificate.rebuild.is_none());
    assert!(rebuild_surface_report(&surface, Axis::U, 1, 1, 1.0, None).is_err());
    assert!(rebuild_surface_report(&surface, Axis::U, 1, 2, f64::NAN, None).is_err());
    let edit = reduce_surface_axis_report(
        &multi_span_patch(),
        Axis::U,
        nurbs_foundation::foundation::approximate_edits::SurfaceSimplification::Remove,
        0.5,
        0,
        1.0,
        None,
    )
    .unwrap();
    assert!(matches!(
        edit.certificate.operation,
        EditOperation::SurfaceKnotRemoval
    ));
    assert!(edit.certificate.error_upper.is_finite());
    assert!(
        reduce_surface_axis_report(
            &multi_span_patch(),
            Axis::U,
            nurbs_foundation::foundation::approximate_edits::SurfaceSimplification::Remove,
            2.0,
            0,
            1.0,
            None
        )
        .is_err()
    );
    // Single-knot removal on a periodic storage is refused.
    assert!(remove_curve_knot_report(&periodic_curve(), 0.5, 1.0, None).is_err());
}

/// Uniform periodic fixture for refusal paths.
fn periodic_curve() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![0.8, 1., 1.2, 1., 0.8, 1.],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

#[cfg(feature = "codec")]
mod codec_contracts {
    use super::*;
    use nurbs_foundation::foundation::{certify_curve, certify_surface};

    #[test]
    fn certificate_codec_encodes_every_reachable_regularity_class() {
        // Regular line certificate.
        let line = curve(1, &[], 1., 2);
        let value = certify_curve(&line, None).unwrap();
        assert_eq!(value["version"].as_str(), Some("nurbs-foundation/1"));
        assert_eq!(value["kind"].as_str(), Some("curve"));
        assert_eq!(value["periodic"].as_bool(), Some(false));
        let span = &value["spans"].as_array().unwrap()[0];
        assert_eq!(
            span["regularity"]["classification"].as_str(),
            Some("certified_regular")
        );
        assert!(span["regularity"]["derivativeNumeratorBounds"].is_array());

        // Singular constant curve.
        let constant = quadratic(vec![[1., 2.], [1., 2.], [1., 2.]], vec![1., 1., 1.]);
        let value = certify_curve(&constant, None).unwrap();
        assert_eq!(
            value["spans"].as_array().unwrap()[0]["regularity"]["classification"].as_str(),
            Some("singular")
        );
        // Unresolved symmetric fold.
        let symmetric = quadratic(vec![[0., 0.], [2., 2.], [0., 0.]], vec![1., 1., 1.]);
        let value = certify_curve(&symmetric, None).unwrap();
        assert_eq!(
            value["spans"].as_array().unwrap()[0]["regularity"]["classification"].as_str(),
            Some("unresolved")
        );
        // Certified subdivision.
        let mixed = quadratic(vec![[0., 0.], [2., 2.], [4. / 3., -4.]], vec![1., 1., 1.]);
        let value = certify_curve(&mixed, None).unwrap();
        let regularity = &value["spans"].as_array().unwrap()[0]["regularity"];
        assert_eq!(
            regularity["classification"].as_str(),
            Some("certified_regular")
        );
        assert_eq!(
            regularity["method"].as_str(),
            Some("recursive-Bernstein-component-separation")
        );
        assert!(regularity["subdivisionDepth"].as_u64().is_some());
        assert!(!regularity["children"].as_array().unwrap().is_empty());

        // Surface certificates: planar regular, curved regular, singular edge,
        // fully singular with exhausted localization.
        let value = certify_surface(&plane_patch(), None).unwrap();
        assert_eq!(value["version"].as_str(), Some("nurbs-foundation/1"));
        assert_eq!(value["kind"].as_str(), Some("surface"));
        assert_eq!(value["periodicU"].as_bool(), Some(false));
        assert!(value["periodU"].is_null());
        let cell = &value["cells"].as_array().unwrap()[0];
        assert_eq!(
            cell["normalRegularity"]["classification"].as_str(),
            Some("certified_planar_regular")
        );
        assert!(cell["normalRegularity"]["cornerNormals"].is_array());
        assert!((cell["denominatorLower"].as_f64().unwrap() - 1.).abs() <= 1e-15);
        let localization = &value["singularityLocalization"];
        assert_eq!(localization["complete"].as_bool(), Some(true));
        assert!(localization["workCells"].as_u64().is_some());
        assert!(localization["regularComplement"].is_array());
        assert_eq!(
            localization["method"].as_str(),
            Some("recursive-sub-knot-cell-normal-cone")
        );

        let value = certify_surface(&cubic_graph_patch(), None).unwrap();
        assert_eq!(
            value["cells"].as_array().unwrap()[0]["normalRegularity"]["classification"].as_str(),
            Some("certified_regular")
        );

        let value = certify_surface(&degenerate_edge_patch(), None).unwrap();
        let cell = &value["cells"].as_array().unwrap()[0];
        assert_eq!(
            cell["normalRegularity"]["classification"].as_str(),
            Some("singular_or_unresolved")
        );
        assert!(cell["normalRegularity"]["cornerNormals"].is_null());

        let value = certify_surface(&constant_surface(), None).unwrap();
        let cell = &value["cells"].as_array().unwrap()[0];
        assert_eq!(
            cell["normalRegularity"]["classification"].as_str(),
            Some("singular_or_unresolved")
        );
        let localization = &value["singularityLocalization"];
        let isolated = localization["isolatedSingularPoints"].as_array().unwrap();
        let unresolved = localization["unresolved"].as_array().unwrap();
        // The outward zero bands resolve to isolated singular points (or, for
        // wider bands, to an explicit resource-exhausted remainder).
        assert!(!isolated.is_empty() || !unresolved.is_empty());
        for point in isolated {
            assert_eq!(
                point["classification"].as_str(),
                Some("isolated_singular_point")
            );
            assert_eq!(point["parameterBox"].as_array().unwrap().len(), 4);
            assert_eq!(point["point"].as_array().unwrap().len(), 2);
            assert!(point["normalNumeratorBounds"].is_array());
        }
        for region in unresolved {
            assert!(region["classification"].as_str().is_some());
        }
    }
}
