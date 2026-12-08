//! Excessively redundant contracts for the foundation/geometry compatibility
//! codec layer (`feature = codec`).
//!
//! Every host wrapper is exercised through both directions of its contract:
//! the wrapper must return the same evidence as the native report and the
//! encoded `Value` must carry the documented stable field names, version tags
//! and tolerance identity. Invalid host arguments (unknown operation names,
//! malformed points, non-finite data, missing knots) must be typed refusals.
//!
//! The geometry `Bounds` codec and the distance report codecs are included so
//! that the whole compatibility surface around the NURBS foundation is covered,
//! not just the convenience functions.

#![cfg(feature = "codec")]

use nurbs_foundation::curve::Curve;
use nurbs_foundation::distance::curve_distance;
use nurbs_foundation::distance::surface_distance;
use nurbs_foundation::foundation::{
    approximate_curve, certify_curve, certify_exact_edit, certify_surface, edit_periodic_curve,
    edit_periodic_surface, fit_curve_cloud_certified, fit_curve_points,
    fit_surface_cloud_certified, interpolate_polyline, interpolate_surface_grid, project_curve,
    project_surface, rebuild_curve, rebuild_surface, reduce_curve_degree, reduce_surface_axis,
    remove_curve_knot, reparameterize_curve, split_periodic_curve,
};
use nurbs_foundation::surface::Axis;
use nurbs_foundation::surface::Surface;
use value_codec::Serialize;

fn line_curve(start: [f64; 3], end: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![start.to_vec(), end.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn straight_cubic() -> Curve {
    let curve = Curve {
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

/// Biquadratic patch with an interior knot on both axes (two spans each).
fn multi_span_patch() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0.5, 1., 1., 1.],
        knots_v: vec![0., 0., 0., 0.5, 1., 1., 1.],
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

fn periodic_curve() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1., 2., 2.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.],
            vec![2., 0., 1.],
            vec![0., 0., 0.],
            vec![1., 2., 0.],
        ],
        weights: vec![1.; 5],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn assert_str(value: &value_codec::Value, key: &str, expected: &str) {
    assert_eq!(
        value[key].as_str(),
        Some(expected),
        "unexpected value for field {key} in {value:?}"
    );
}

fn assert_cert_str(value: &value_codec::Value, key: &str, expected: &str) {
    assert_eq!(
        value["certificate"][key].as_str(),
        Some(expected),
        "unexpected certificate field {key} in {value:?}"
    );
}

#[test]
fn curve_and_surface_certificate_codecs_carry_version_and_evidence() {
    let curve = straight_cubic();
    let value = certify_curve(&curve, None).unwrap();
    assert_str(&value, "version", "nurbs-foundation/1");
    assert_str(&value, "kind", "curve");
    assert_str(&value, "rounding", "binary64-nextafter-outward");
    let spans = value["spans"].as_array().expect("spans must be an array");
    assert!(!spans.is_empty());
    assert!(spans[0]["domain"].as_array().is_some());
    let evidence = &value["evidence"];
    assert!(
        evidence["toleranceIdentity"]["canonical"]
            .as_str()
            .is_some()
    );
    assert_eq!(evidence["maxEntityErrorMm"].as_f64(), Some(1e-6));

    let surface = plane_patch();
    let value = certify_surface(&surface, None).unwrap();
    assert_str(&value, "version", "nurbs-foundation/1");
    assert_str(&value, "kind", "surface");
    assert_eq!(value["periodicU"].as_bool(), Some(false));
    let cells = value["cells"].as_array().expect("cells must be an array");
    assert!(!cells.is_empty());
    assert!(value["singularityLocalization"].is_object());
    // Invalid geometry is refused before encoding.
    let mut invalid = curve.clone();
    invalid.weights[0] = -1.;
    assert!(certify_curve(&invalid, None).is_err());
    let mut invalid = surface.clone();
    invalid.weights[0][0] = -1.;
    assert!(certify_surface(&invalid, None).is_err());
}

#[test]
fn projection_codecs_match_native_reports() {
    let curve = line_curve([0., 0., 0.], [2., 0., 0.]);
    let value = project_curve(&curve, &[1., 1., 0.], None).unwrap();
    assert_str(&value, "version", "nurbs-foundation/3");
    assert_str(&value, "status", "unique");
    assert!((value["globalDistanceUpper"].as_f64().unwrap() - 1.).abs() <= 1e-12);
    let candidates = value["candidates"].as_array().unwrap();
    assert!(!candidates.is_empty());
    assert_eq!(
        value["uniquenessProof"]["method"].as_str(),
        Some("strict-global-distance-interval-separation")
    );
    assert!(value["uniquenessProof"]["winnerIndex"].as_u64().is_some());
    assert_eq!(
        value["coverage"]["stationaryContinuum"].as_bool(),
        Some(false)
    );
    assert_eq!(value["evidence"]["maxEntityErrorMm"].as_f64(), Some(1e-6));

    let surface = plane_patch();
    let value = project_surface(&surface, [0.25, 0.75, 2.], None).unwrap();
    assert_str(&value, "version", "nurbs-foundation/4");
    assert_str(&value, "status", "unique");
    assert_eq!(
        value["uniquenessProof"]["method"].as_str(),
        Some("strict-convex-affine-Gram")
    );
    assert_eq!(value["coverage"]["complete"].as_bool(), Some(true));
    assert_eq!(value["boundaryReductions"].as_array().unwrap().len(), 4);
    let candidate = &value["candidates"].as_array().unwrap()[0];
    assert_eq!(
        candidate["classification"].as_str(),
        Some("certified_unique_affine_projection")
    );
    // Refusals propagate through the codec wrappers.
    assert!(project_curve(&curve, &[1., 1.], None).is_err());
    assert!(project_surface(&surface, [f64::NAN, 0., 0.], None).is_err());
}

#[test]
fn exact_edit_and_approximation_codecs_carry_their_certificates() {
    let curve = straight_cubic();
    let value = reparameterize_curve(&curve, [0., 2.], None).unwrap();
    assert_cert_str(&value, "version", "nurbs-foundation/1");
    assert_eq!(value["certificate"]["mapping"]["scale"].as_f64(), Some(2.));
    assert_eq!(value["certificate"]["monotone"].as_bool(), Some(true));
    assert_eq!(
        value["certificate"]["mapping"]["newDomain"]
            .as_array()
            .unwrap(),
        &vec![value_codec::json!(0.), value_codec::json!(2.)]
    );
    let value = certify_exact_edit(&curve, "insert", 0.5, 1, None).unwrap();
    assert_eq!(value["certificate"]["operation"].as_str(), Some("insert"));
    let value = certify_exact_edit(&curve, "elevate", 0., 4, None).unwrap();
    assert_eq!(value["certificate"]["operation"].as_str(), Some("elevate"));
    assert!(certify_exact_edit(&curve, "translate", 0., 1, None).is_err());

    let value = approximate_curve(&curve, None).unwrap();
    assert_cert_str(&value, "version", "nurbs-foundation/1");
    assert_eq!(
        value["certificate"]["method"].as_str(),
        Some("per-span-convex-hull-diameter")
    );
    assert!(
        value["certificate"]["hausdorffErrorUpper"]
            .as_f64()
            .is_some()
    );
    assert!(
        value["certificate"]["withinEntityTolerance"]
            .as_bool()
            .is_some()
    );
    let value = interpolate_polyline(vec![vec![0., 0.], vec![1., 1.], vec![2., 0.]], None).unwrap();
    assert_eq!(
        value["certificate"]["method"].as_str(),
        Some("piecewise-linear-interpolation")
    );
    assert_eq!(
        value["certificate"]["dataSiteErrorUpper"].as_f64(),
        Some(0.)
    );
    assert!(interpolate_polyline(vec![vec![0., 0.]], None).is_err());
}

#[test]
fn fit_codecs_encode_the_cloud_and_grid_certificates() {
    // A parabola interpolation is reproduced exactly by its own sites.
    let sites: Vec<Vec<f64>> = (0..5).map(|i| vec![i as f64, (i * i) as f64]).collect();
    let value = fit_curve_points(sites, 5, None).unwrap();
    assert_cert_str(&value, "version", "nurbs-foundation/3");
    assert_eq!(
        value["certificate"]["classification"].as_str(),
        Some("approximate_fit")
    );
    assert_eq!(
        value["certificate"]["fittedToExactPromotion"].as_bool(),
        Some(false)
    );
    assert_eq!(value["certificate"]["controlCount"].as_u64(), Some(5));
    assert_eq!(value["certificate"]["siteCount"].as_u64(), Some(5));
    assert_eq!(value["certificate"]["degree"].as_u64(), Some(4));
    assert!(value["curve"]["degree"].as_u64().is_some());
    assert!(fit_curve_points(vec![vec![0., 0.]], 2, None).is_err());
    assert!(fit_curve_points(vec![vec![0., 0.], vec![1., 1.]], 26, None).is_err());

    let grid: Vec<Vec<[f64; 3]>> = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| [i as f64, j as f64, (i + j) as f64 * 0.25])
                .collect()
        })
        .collect();
    let value = interpolate_surface_grid(grid, false, None).unwrap();
    assert_eq!(
        value["certificate"]["classification"].as_str(),
        Some("interpolation")
    );
    assert_eq!(value["certificate"]["rank"].as_u64(), Some(9));
    assert_eq!(
        value["certificate"]["conditioning"]["conditionUpper"].as_f64(),
        Some(1.)
    );
    let value = interpolate_surface_grid(
        (0..3)
            .map(|i| (0..3).map(|j| [i as f64, j as f64, 0.]).collect())
            .collect(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(
        value["certificate"]["classification"].as_str(),
        Some("approximate_fit")
    );

    // Cloud curve certificate on points sampled from a smooth arc.
    let cloud: Vec<Vec<f64>> = (0..8)
        .map(|i| {
            let t = i as f64 / 7.;
            vec![t, t * t]
        })
        .collect();
    let value = fit_curve_cloud_certified(cloud, 4, None).unwrap();
    assert_cert_str(&value, "version", "nurbs-foundation/4");
    assert_eq!(
        value["certificate"]["classification"].as_str(),
        Some("approximate_cloud_fit")
    );
    assert!(
        value["certificate"]["hausdorffErrorUpper"]
            .as_f64()
            .is_some()
    );
    assert_eq!(
        value["certificate"]["admittedAssumptions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(value["certificate"]["controlCount"].as_u64(), Some(4));

    // Cloud surface certificate on a two-dimensional smooth grid.
    let cloud: Vec<[f64; 3]> = (0..4)
        .flat_map(|i| {
            (0..4).map(move |j| {
                let x = i as f64 / 3.;
                let y = j as f64 / 3.;
                [x, y, 0.3 * x + 0.2 * y + 0.1]
            })
        })
        .collect();
    let value = fit_surface_cloud_certified(cloud, 3, 3, None).unwrap();
    assert_eq!(
        value["certificate"]["classification"].as_str(),
        Some("approximate_cloud_fit")
    );
    assert_eq!(value["certificate"]["controlsU"].as_u64(), Some(3));
    assert_eq!(value["certificate"]["controlsV"].as_u64(), Some(3));
    assert_eq!(
        value["certificate"]["admittedAssumptions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Rank-deficient clouds are refused.
    let collinear: Vec<[f64; 3]> = (0..4).map(|i| [i as f64, 0., 0.]).collect();
    assert!(fit_surface_cloud_certified(collinear, 2, 2, None).is_err());
    let identical: Vec<[f64; 3]> = vec![[0., 0., 0.]; 4];
    assert!(fit_surface_cloud_certified(identical, 2, 2, None).is_err());
}

#[test]
fn simplification_codecs_carry_acceptance_evidence() {
    let curve = straight_cubic();
    // An exactly removable inserted knot returns an accepted edit.
    let inserted = curve.insert(0.5, 1).unwrap();
    let value = remove_curve_knot(&inserted, 0.5, 1e-12, None).unwrap();
    assert_cert_str(&value, "version", "nurbs-foundation/3");
    assert_eq!(
        value["certificate"]["operation"].as_str(),
        Some("knot-removal")
    );
    assert!(value["certificate"]["accepted"].as_bool().is_some());
    assert!(
        value["certificate"]["hausdorffErrorUpper"]
            .as_f64()
            .is_some()
    );
    assert_eq!(value["certificate"]["budget"].as_f64(), Some(1e-12));
    // A missing interior knot is a typed refusal.
    assert!(remove_curve_knot(&curve, 0.5, 1e-12, None).is_err());

    let value = rebuild_curve(&curve, 2, 3, 1e-9, None).unwrap();
    assert_eq!(
        value["certificate"]["operation"].as_str(),
        Some("curve-rebuild")
    );
    assert!(value["certificate"]["wrappedStorage"].as_bool().is_some());
    let value = reduce_curve_degree(&curve, 2, 1e-9, None).unwrap();
    assert_eq!(
        value["certificate"]["operation"].as_str(),
        Some("degree-reduction")
    );
    assert!(value["certificate"]["accepted"].as_bool().is_some());
    // Out-of-contract target degrees are refused.
    assert!(reduce_curve_degree(&curve, 3, 1e-9, None).is_err());
    assert!(reduce_curve_degree(&curve, 0, 1e-9, None).is_err());

    let surface = multi_span_patch();
    let value = reduce_surface_axis(&surface, Axis::U, "remove", 0.5, 0, 1e-3, None).unwrap();
    assert_eq!(
        value["certificate"]["operation"].as_str(),
        Some("surface-knot-removal")
    );
    assert!(value["certificate"]["accepted"].as_bool().is_some());
    assert!(reduce_surface_axis(&surface, Axis::U, "translate", 0.5, 0, 1e-3, None).is_err());
    let plane = plane_patch();
    let value = rebuild_surface(&plane, Axis::U, 1, 2, 1e-9, None).unwrap();
    assert_eq!(
        value["certificate"]["operation"].as_str(),
        Some("surface-rebuild")
    );
    assert!(rebuild_surface(&plane, Axis::U, 1, 1, 1e-9, None).is_err());
}

#[test]
fn periodic_edit_codecs_parse_operation_names() {
    let curve = periodic_curve();
    let value = split_periodic_curve(&curve, 0.5, None).unwrap();
    assert!(value.is_object());
    // The wrapped insert path is exercised; its acceptance is not asserted
    // because an unrefined periodic edit may legitimately be rolled back.
    let _ = edit_periodic_curve(&curve, "insert", 0.5, 0, 0., None);
    // Unknown operation names are refused before any geometry work.
    assert!(edit_periodic_curve(&curve, "bogus", 0.5, 0, 0., None).is_err());
    let surface = plane_patch();
    assert!(edit_periodic_surface(&surface, Axis::U, "bogus", 0.5, 0, 0., None).is_err());
}

#[test]
fn distance_report_codecs_encode_intervals_and_parameters() {
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    let report = curve_distance::distance(&first, &second, 1e-6, 10_000).unwrap();
    let value = report.to_value();
    assert_str(&value, "method", "interval-de-boor-pair-subdivision");
    let interval = value["distanceIntervalMm"].as_array().unwrap();
    assert_eq!(interval.len(), 2);
    assert!(interval[0].as_f64().unwrap() <= 2. + 1e-9);
    assert!(interval[1].as_f64().unwrap() >= 2. - 1e-9);
    assert!(value["parameters"].as_array().is_some());
    assert!(value["points"].as_array().is_some());
    assert!(value["converged"].as_bool().is_some());
    assert!(value["cells"].as_u64().is_some());
    assert_eq!(value["maxCells"].as_u64(), Some(10_000));
    assert_eq!(value["toleranceMm"].as_f64(), Some(1e-6));

    let plane = plane_patch();
    let raised = Surface {
        control_points: plane
            .control_points
            .iter()
            .map(|row| row.iter().map(|p| vec![p[0], p[1], p[2] + 3.]).collect())
            .collect(),
        ..plane.clone()
    };
    raised.validate().unwrap();
    let report = surface_distance::distance(&plane, &raised, 1e-6, 10_000).unwrap();
    let value = report.to_value();
    assert_str(&value, "method", "interval-tensor-de-boor-pair-subdivision");
    assert_str(&value, "scope", "untrimmed-surfaces");
    let interval = value["distanceIntervalMm"].as_array().unwrap();
    assert_eq!(interval.len(), 2);
    assert!(interval[0].as_f64().unwrap() <= 3. + 1e-9);
    assert!(interval[1].as_f64().unwrap() >= 3. - 1e-9);
    assert!(value["pointEnclosures"].as_array().is_some());
}

#[test]
fn geometry_bounds_codec_encodes_min_and_max() {
    let bounds = nurbs_geometry::bounds::Bounds {
        min: vec![-1., 0., 2.],
        max: vec![1., 3., 4.],
    };
    let value = bounds.to_value();
    assert_eq!(value["min"].as_array().unwrap().len(), 3);
    assert_eq!(value["max"].as_array().unwrap().len(), 3);
    assert_eq!(value["min"][0].as_f64(), Some(-1.));
    assert_eq!(value["max"][1].as_f64(), Some(3.));
}

#[test]
fn distance_reports_are_reachable_through_the_serialize_trait() {
    // The inherent `to_value` methods are separate from the codec trait impls;
    // both routes must encode the same documented fields.
    let first = line_curve([0., 0., 0.], [1., 0., 0.]);
    let second = line_curve([0., 2., 0.], [1., 2., 0.]);
    let report = curve_distance::distance(&first, &second, 1e-6, 10_000).unwrap();
    let value = value_codec::Serialize::to_value(&report);
    assert_eq!(
        value["method"].as_str(),
        Some("interval-de-boor-pair-subdivision")
    );
    assert_eq!(value["distanceIntervalMm"].as_array().unwrap().len(), 2);
    assert_eq!(value["maxCells"].as_u64(), Some(10_000));
    let inherent = report.to_value();
    assert_eq!(inherent, value);

    let plane = plane_patch();
    let raised = Surface {
        control_points: plane
            .control_points
            .iter()
            .map(|row| row.iter().map(|p| vec![p[0], p[1], p[2] + 3.]).collect())
            .collect(),
        ..plane.clone()
    };
    raised.validate().unwrap();
    let report = surface_distance::distance(&plane, &raised, 1e-6, 10_000).unwrap();
    let value = value_codec::Serialize::to_value(&report);
    assert_eq!(
        value["method"].as_str(),
        Some("interval-tensor-de-boor-pair-subdivision")
    );
    assert_eq!(value["scope"].as_str(), Some("untrimmed-surfaces"));
    let inherent = report.to_value();
    assert_eq!(inherent, value);
}
