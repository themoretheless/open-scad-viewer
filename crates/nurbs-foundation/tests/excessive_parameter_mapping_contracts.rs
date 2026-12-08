//! Excessively redundant contracts for the certified rational parameter maps:
//! piecewise monotone maps, compositions, materialization, Möbius
//! reparameterization, endpoint-weight normalization and whole-domain retention.
//!
//! Maps are verified against an independent rational-Bezier evaluation of their
//! own control data; materialized curves are verified by comparing
//! `result(u)` with `source(map(u))` on a dense grid; Möbius maps are verified
//! through their closed-form `t = (a·s+b)/(c·s+d)` law; retention reports are
//! checked for honest acceptance, mismatch and unresolved statuses.

use nurbs_foundation::curve::Curve;
use nurbs_foundation::foundation::parameter_mapping::{
    MapPiece, MappingTree, ParameterMapProof, ParameterMapping, certify_reparameterization_report,
    evaluate_reparameterized_curve_report, materialize_reparameterized_curve_report,
    mobius_reparameterize_curve_report, normalize_endpoint_weights_report,
};

fn cubic_curve() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 0.5, 2., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn line_piece(domain: [f64; 2], range: [f64; 2]) -> MapPiece {
    MapPiece {
        domain,
        range,
        values: vec![range[0], range[1]],
        weights: vec![1., 1.],
    }
}

fn identity_mapping() -> ParameterMapping {
    ParameterMapping::Pieces(vec![line_piece([0., 1.], [0., 1.])])
}

fn shifted_mapping() -> ParameterMapping {
    ParameterMapping::Pieces(vec![MapPiece {
        domain: [0., 1.],
        range: [0., 1.],
        values: vec![0., 0.3, 1.],
        weights: vec![1., 1., 1.],
    }])
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn rational_map_value(piece: &MapPiece, u: f64) -> f64 {
    let t = (u - piece.domain[0]) / (piece.domain[1] - piece.domain[0]);
    let degree = piece.values.len() - 1;
    let binomial = |n: usize, k: usize| {
        let mut coefficient = 1u64;
        for i in 0..k.min(n - k) {
            coefficient = coefficient * (n - i) as u64 / (i + 1) as u64;
        }
        coefficient as f64
    };
    let mut numerator = 0.;
    let mut denominator = 0.;
    for i in 0..=degree {
        let basis = binomial(degree, i) * t.powi(i as i32) * (1. - t).powi((degree - i) as i32);
        numerator += basis * piece.weights[i] * piece.values[i];
        denominator += basis * piece.weights[i];
    }
    numerator / denominator
}

#[test]
fn piecewise_maps_certify_only_monotone_contiguous_definitions() {
    let certificate = certify_reparameterization_report(&identity_mapping(), None).unwrap();
    match &certificate.proof {
        ParameterMapProof::Piecewise(pieces) => {
            assert_eq!(pieces.len(), 1);
            assert!(pieces[0].derivative_numerator_bounds[0] > 0.);
            assert!(pieces[0].denominator_bounds[0] <= 1.);
            assert!(pieces[0].denominator_bounds[1] >= 1.);
        }
        _ => panic!("expected a piecewise proof"),
    }
    // A rational piece with an interior control value between the endpoints is
    // still strictly increasing.
    let certificate = certify_reparameterization_report(&shifted_mapping(), None).unwrap();
    assert!(matches!(certificate.proof, ParameterMapProof::Piecewise(_)));
    // Two contiguous pieces certify; a gap or a range discontinuity refuses.
    let contiguous = ParameterMapping::Pieces(vec![
        line_piece([0., 0.5], [0., 0.25]),
        line_piece([0.5, 1.], [0.25, 1.]),
    ]);
    assert!(certify_reparameterization_report(&contiguous, None).is_ok());
    let domain_gap = ParameterMapping::Pieces(vec![
        line_piece([0., 0.4], [0., 0.25]),
        line_piece([0.5, 1.], [0.25, 1.]),
    ]);
    assert!(certify_reparameterization_report(&domain_gap, None).is_err());
    let range_gap = ParameterMapping::Pieces(vec![
        line_piece([0., 0.5], [0., 0.25]),
        line_piece([0.5, 1.], [0.5, 1.]),
    ]);
    assert!(certify_reparameterization_report(&range_gap, None).is_err());
    // Decreasing maps have a negative derivative bound and are refused.
    let decreasing = ParameterMapping::Pieces(vec![MapPiece {
        domain: [0., 1.],
        range: [0., 1.],
        values: vec![1., 0.],
        weights: vec![1., 1.],
    }]);
    assert!(certify_reparameterization_report(&decreasing, None).is_err());
    // Malformed pieces are refused by their own validation.
    let bad_range = ParameterMapping::Pieces(vec![MapPiece {
        domain: [0., 1.],
        range: [0., 1.],
        values: vec![0.5, 1.],
        weights: vec![1., 1.],
    }]);
    assert!(certify_reparameterization_report(&bad_range, None).is_err());
    let bad_weights = ParameterMapping::Pieces(vec![MapPiece {
        domain: [0., 1.],
        range: [0., 1.],
        values: vec![0., 1.],
        weights: vec![0., 1.],
    }]);
    assert!(certify_reparameterization_report(&bad_weights, None).is_err());
    // Empty piece lists are refused.
    assert!(
        certify_reparameterization_report(&ParameterMapping::Pieces(Vec::new()), None).is_err()
    );
    // Compositions require matching factor supports.
    let composition = ParameterMapping::Composition {
        factors: vec![
            ParameterMapping::Pieces(vec![line_piece([0., 1.], [0., 0.5])]),
            ParameterMapping::Pieces(vec![line_piece([0., 0.5], [0., 1.])]),
        ],
        piece_support: None,
    };
    let certificate = certify_reparameterization_report(&composition, None).unwrap();
    assert!(matches!(
        certificate.proof,
        ParameterMapProof::Composition(_)
    ));
    let mismatched = ParameterMapping::Composition {
        factors: vec![
            ParameterMapping::Pieces(vec![line_piece([0., 1.], [0., 0.5])]),
            ParameterMapping::Pieces(vec![line_piece([0., 0.25], [0., 1.])]),
        ],
        piece_support: None,
    };
    assert!(certify_reparameterization_report(&mismatched, None).is_err());
}

#[test]
fn map_evaluation_matches_an_independent_rational_bezier_oracle() {
    let curve = cubic_curve();
    let mapping = shifted_mapping();
    let map_piece = match &mapping {
        ParameterMapping::Pieces(pieces) => pieces[0].clone(),
        _ => unreachable!(),
    };
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let expected = rational_map_value(&map_piece, u);
        let report = evaluate_reparameterized_curve_report(&curve, &mapping, u, None).unwrap();
        assert_eq!(report.parameter, u);
        assert!(
            (report.source_parameter - expected).abs() <= 1e-13,
            "map oracle mismatch at {u}: {} vs {expected}",
            report.source_parameter
        );
        let expected_point = curve.evaluate(expected).unwrap().point;
        for axis in 0..3 {
            assert!((report.evaluation.point[axis] - expected_point[axis]).abs() <= 1e-12);
        }
    }
    // Queries outside the map domain are refused.
    assert!(evaluate_reparameterized_curve_report(&curve, &mapping, 1.5, None).is_err());
    assert!(evaluate_reparameterized_curve_report(&curve, &mapping, -0.1, None).is_err());
    // Invalid curves are refused before evaluation.
    let mut invalid = curve.clone();
    invalid.weights[0] = -1.;
    assert!(evaluate_reparameterized_curve_report(&invalid, &mapping, 0.5, None).is_err());
}

#[test]
fn materialized_curves_reproduce_the_mapped_source_geometry() {
    let curve = cubic_curve();
    for mapping in [identity_mapping(), shifted_mapping()] {
        let report = materialize_reparameterized_curve_report(&curve, &mapping, None).unwrap();
        report.curve.validate().unwrap();
        assert_eq!(report.curve.domain(), curve.domain());
        assert!(!report.periodic_cover);
        assert!(matches!(
            report.tree,
            MappingTree::Piecewise { piece_count: 1 }
        ));
        for step in 0..=16 {
            let u = step as f64 / 16.;
            let mapped = evaluate_reparameterized_curve_report(&curve, &mapping, u, None)
                .unwrap()
                .source_parameter;
            let expected = curve.evaluate(mapped).unwrap().point;
            let actual = report.curve.evaluate(u).unwrap().point;
            assert!(
                distance(&expected, &actual) <= 1e-9,
                "materialized deviation at {u}: {expected:?} vs {actual:?}"
            );
        }
    }
    // Composition materializes both factors and keeps the composed map.
    let composition = ParameterMapping::Composition {
        factors: vec![identity_mapping(), identity_mapping()],
        piece_support: None,
    };
    let report = materialize_reparameterized_curve_report(&curve, &composition, None).unwrap();
    report.curve.validate().unwrap();
    assert!(matches!(report.tree, MappingTree::Composition { .. }));
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let expected = curve.evaluate(u).unwrap().point;
        let actual = report.curve.evaluate(u).unwrap().point;
        assert!(distance(&expected, &actual) <= 1e-9);
    }
    // A map whose range leaves the curve domain is refused.
    let outside = ParameterMapping::Pieces(vec![MapPiece {
        domain: [0., 1.],
        range: [0., 2.],
        values: vec![0., 1., 2.],
        weights: vec![1., 1., 1.],
    }]);
    assert!(materialize_reparameterized_curve_report(&curve, &outside, None).is_err());
}

#[test]
fn mobius_reparameterization_follows_its_closed_form_law() {
    let curve = cubic_curve();
    // Identity map: t = s.
    let identity = mobius_reparameterize_curve_report(&curve, 1., 0., 0., 1.).unwrap();
    assert_eq!(identity.coefficients, [1., 0., 0., 1.]);
    assert_eq!(identity.old_domain, curve.domain());
    assert!((identity.new_domain[0] - 0.).abs() <= 1e-12);
    assert!((identity.new_domain[1] - 1.).abs() <= 1e-12);
    assert!(identity.deviation <= 1e-9);
    for step in 0..=16 {
        let s = identity.new_domain[0]
            + (identity.new_domain[1] - identity.new_domain[0]) * step as f64 / 16.;
        let t = s;
        let expected = curve.evaluate(t).unwrap().point;
        let actual = identity.curve.evaluate(s).unwrap().point;
        assert!(distance(&expected, &actual) <= identity.deviation + 1e-12);
    }
    // Scaling map: t = 2s.
    let scaled = mobius_reparameterize_curve_report(&curve, 2., 0., 0., 1.).unwrap();
    assert!((scaled.new_domain[1] - 0.5).abs() <= 1e-12);
    for step in 0..=16 {
        let s = scaled.new_domain[0]
            + (scaled.new_domain[1] - scaled.new_domain[0]) * step as f64 / 16.;
        let t = 2. * s;
        let expected = curve.evaluate(t).unwrap().point;
        let actual = scaled.curve.evaluate(s).unwrap().point;
        assert!(distance(&expected, &actual) <= scaled.deviation + 1e-12);
    }
    // Refusals: singular determinant, denominator root in the domain,
    // decreasing map and non-finite coefficients.
    assert!(mobius_reparameterize_curve_report(&curve, 0., 0., 0., 1.).is_err());
    assert!(mobius_reparameterize_curve_report(&curve, 1., 0., 1., -0.5).is_err());
    assert!(mobius_reparameterize_curve_report(&curve, -1., 1., 0., 1.).is_err());
    assert!(mobius_reparameterize_curve_report(&curve, f64::NAN, 0., 0., 1.).is_err());
}

#[test]
fn endpoint_weight_normalization_snaps_both_weights() {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 0.5, 2., 4.],
        periodic: false,
    };
    curve.validate().unwrap();
    let report = normalize_endpoint_weights_report(&curve).unwrap();
    report.curve.validate().unwrap();
    assert_eq!(report.curve.weights[0], 1.);
    let last = *report.curve.weights.last().unwrap();
    assert!((last - 1.).abs() <= 1e-12, "last weight {last}");
    assert!(report.deviation.is_finite());
    // The image is the source under the certified Möbius law
    // t = (a·s + b) / (c·s + d), not a pointwise-preserving map.
    let [a, b, c, d] = report.coefficients;
    let [s0, s1] = report.new_domain;
    for step in 0..=16 {
        let s = s0 + (s1 - s0) * step as f64 / 16.;
        let t = (a * s + b) / (c * s + d);
        let expected = curve.evaluate(t).unwrap().point;
        let actual = report.curve.evaluate(s).unwrap().point;
        assert!(distance(&expected, &actual) <= 1e-8);
    }
    // Periodic storage is refused.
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
    assert!(normalize_endpoint_weights_report(&periodic).is_err());
}

#[cfg(feature = "codec")]
mod codec_contracts {
    use super::*;
    use nurbs_foundation::foundation::certify_reparameterization;
    use nurbs_foundation::foundation::{
        certify_reparameterized_curve_retention, certify_reparameterized_surface_section_retention,
    };
    use nurbs_foundation::surface::{Axis, Surface};
    use value_codec::json;

    fn identity_value() -> value_codec::Value {
        json!({"pieces":[{"domain":[0.,1.],"range":[0.,1.],"controlValues":[0.,1.],"weights":[1.,1.]}]})
    }

    fn rational_value() -> value_codec::Value {
        json!({"pieces":[{"domain":[0.,1.],"range":[0.,1.],"controlValues":[0.,0.3,1.],"weights":[1.,1.,1.]}]})
    }

    fn section_surface() -> Surface {
        let surface = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 0., 1.]],
                vec![vec![1., 0., 0.], vec![1., 0., 1.]],
            ],
            weights: vec![vec![1., 1.], vec![1., 1.]],
            periodic_u: false,
            periodic_v: false,
        };
        surface.validate().unwrap();
        surface
    }

    #[test]
    fn coded_mapping_routes_reproduce_the_native_mapping() {
        let mapping = identity_value();
        let certificate = certify_reparameterization(&mapping, None).unwrap();
        assert_eq!(
            certificate["classification"].as_str(),
            Some("certified_strictly_monotone")
        );
        assert_eq!(certificate["mapping"], mapping);
        assert_eq!(certificate["domain"], json!([0., 1.]));
        assert_eq!(certificate["range"], json!([0., 1.]));
        assert_eq!(
            certificate["evidence"]["maxEntityErrorMm"].as_f64(),
            Some(1e-6)
        );
        assert_eq!(
            certificate["inverse"].as_str(),
            Some("interval-bisection-certified")
        );
        // Malformed host payloads are typed refusals.
        assert!(certify_reparameterization(&json!({}), None).is_err());
        assert!(certify_reparameterization(&json!({"pieces": []}), None).is_err());
        let mut bad = identity_value();
        bad["pieces"][0]["domain"] = json!([1., 0.]);
        assert!(certify_reparameterization(&bad, None).is_err());
    }

    #[test]
    fn retention_reports_honest_acceptance_mismatch_and_refusals() {
        let source = cubic_curve();
        // Identity mapping against an exact degree-elevated copy is retained.
        let result = source.elevate(4).unwrap();
        let report = certify_reparameterized_curve_retention(
            &source,
            &identity_value(),
            &result,
            1e-6,
            10_000,
            50_000,
        )
        .unwrap();
        assert_eq!(report["certificate"]["accepted"].as_bool(), Some(true));
        assert_eq!(report["certificate"]["exact"].as_bool(), Some(false));
        assert!(report["certificate"]["errorUpper"].as_f64().is_some());
        assert!(report["certificate"]["residualCells"].as_u64().is_some());
        // A distorted interior is an explicit mismatch, not silent acceptance.
        let mut distorted = result.clone();
        distorted.control_points[2][1] = 2.5;
        let report = certify_reparameterized_curve_retention(
            &source,
            &identity_value(),
            &distorted,
            1e-6,
            10_000,
            50_000,
        )
        .unwrap();
        assert_eq!(report["certificate"]["accepted"].as_bool(), Some(false));
        assert_eq!(report["certificate"]["status"].as_str(), Some("mismatch"));
        // A one-cell budget cannot finish the subdivision of the distorted
        // interior; exhaustion is reported instead of acceptance.
        let report = certify_reparameterized_curve_retention(
            &source,
            &identity_value(),
            &distorted,
            1e-12,
            1,
            10,
        )
        .unwrap();
        assert_eq!(report["certificate"]["accepted"].as_bool(), Some(false));
        let status = report["certificate"]["status"].as_str().unwrap();
        assert!(
            status == "mismatch" || status == "unresolved_cell_budget",
            "unexpected non-accepting status {status}"
        );
        // Refusals: budget, tolerance, periodic storage and domain mismatch.
        assert!(
            certify_reparameterized_curve_retention(
                &source,
                &identity_value(),
                &result,
                1e-6,
                0,
                10
            )
            .is_err()
        );
        assert!(
            certify_reparameterized_curve_retention(
                &source,
                &identity_value(),
                &result,
                f64::NAN,
                10,
                10
            )
            .is_err()
        );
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
        assert!(
            certify_reparameterized_curve_retention(
                &periodic,
                &identity_value(),
                &result,
                1e-6,
                10,
                10
            )
            .is_err()
        );
        // A mapping range outside the source domain is refused.
        let outside: value_codec::Value = json!({"pieces":[{"domain":[0.,1.],"range":[0.,2.],"controlValues":[0.,2.],"weights":[1.,1.]}]});
        assert!(
            certify_reparameterized_curve_retention(&source, &outside, &result, 1e-6, 10, 10)
                .is_err()
        );
        // The rational mapping route is exercised as well.
        let materialized = nurbs_foundation::foundation::materialize_reparameterized_curve(
            &source,
            &rational_value(),
            None,
        )
        .unwrap();
        let mapped: Curve = value_codec::from_value(materialized["curve"].clone()).unwrap();
        let report = certify_reparameterized_curve_retention(
            &source,
            &rational_value(),
            &mapped,
            1e-5,
            10_000,
            50_000,
        )
        .unwrap();
        assert_eq!(report["certificate"]["accepted"].as_bool(), Some(true));
    }

    #[test]
    fn surface_section_retention_uses_the_surface_axis_law() {
        let surface = section_surface();
        let source = surface.iso(Axis::V, 0.25).unwrap();
        let report = certify_reparameterized_surface_section_retention(
            &source,
            &identity_value(),
            &surface,
            0.25,
            1e-6,
            10_000,
            50_000,
        )
        .unwrap();
        assert_eq!(report["certificate"]["accepted"].as_bool(), Some(true));
        assert!(
            report["certificate"]["method"]
                .as_str()
                .unwrap()
                .contains("tensor-Bernstein")
        );
        // A 2D source is outside the section-retention matrix.
        let planar = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0., 0.], vec![1., 1.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        assert!(
            certify_reparameterized_surface_section_retention(
                &planar,
                &identity_value(),
                &surface,
                0.25,
                1e-6,
                100,
                100
            )
            .is_err()
        );
    }
}
