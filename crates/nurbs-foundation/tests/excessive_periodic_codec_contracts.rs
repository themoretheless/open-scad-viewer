//! Excessively redundant contracts for the periodic-edit host adapters and the
//! certified projection/distance host evidence.
//!
//! The codec lane must produce the same geometry as the native lane (curve and
//! surface edits checked against the source within the certified Hausdorff
//! bound), decode back into valid periodic storage, and expose the documented
//! certificate discriminators (operation, axis, wrapped storage, seam,
//! conditioning). Projection evidence is checked for its documented JSON shape
//! and for the affine vs Krawczyk/global classification split. Every malformed
//! operation/parameter/budget is a typed refusal or an explicit rollback.

#![cfg(feature = "codec")]

use nurbs_foundation::curve::Curve;
use nurbs_foundation::curve_surface_distance;
use nurbs_foundation::foundation::{
    edit_periodic_curve, edit_periodic_surface, project_surface, project_surface_report,
    split_periodic_curve,
};
use nurbs_foundation::surface::{Axis, Surface};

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
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn periodic_cylinder() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: (0..9).map(|i| i as f64).collect(),
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..6)
            .map(|i| {
                let angle = (i % 4) as f64 * std::f64::consts::FRAC_PI_2;
                vec![
                    vec![angle.cos(), angle.sin(), 0.],
                    vec![angle.cos(), angle.sin(), 3.],
                ]
            })
            .collect(),
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8]
            .into_iter()
            .map(|w| vec![w, w])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn decode_curve(value: &value_codec::Value) -> Curve {
    let curve: Curve = value_codec::from_value(value.clone()).unwrap();
    curve.validate().unwrap();
    curve
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn periodic_curve_edit_codec_preserves_geometry_and_storage() {
    let source = periodic_curve();
    for (operation, parameter, degree) in [
        ("insert", 3.5, 0),
        ("remove", 3.0, 0),
        ("elevate", 0.0, 3),
        ("reduce", 0.0, 1),
    ] {
        let value = edit_periodic_curve(&source, operation, parameter, degree, 10., None).unwrap();
        let certificate = &value["certificate"];
        assert_eq!(certificate["version"].as_str(), Some("nurbs-foundation/3"));
        assert_eq!(certificate["operation"].as_str(), Some(operation));
        assert_eq!(certificate["accepted"].as_bool(), Some(true));
        assert_eq!(certificate["rolledBack"].as_bool(), Some(false));
        assert_eq!(certificate["wrappedStorage"].as_bool(), Some(true));
        assert!(
            certificate["hausdorffErrorUpper"]
                .as_f64()
                .unwrap()
                .is_finite()
        );
        assert_eq!(certificate["budget"].as_f64(), Some(10.));
        assert!(certificate["seam"].is_object());
        assert!(
            certificate["evidence"]["maxEntityErrorMm"]
                .as_f64()
                .is_some()
        );
        let edited = decode_curve(&value["curve"]);
        assert!(edited.periodic);
        assert_eq!(edited.domain(), source.domain());
        let error_upper = certificate["hausdorffErrorUpper"].as_f64().unwrap();
        for step in 0..=16 {
            let [a, b] = source.domain();
            let u = a + (b - a) * step as f64 / 16.;
            let deviation = distance(
                &source.evaluate(u).unwrap().point,
                &edited.evaluate(u).unwrap().point,
            );
            assert!(deviation <= error_upper + 1e-12, "{operation}: {deviation}");
        }
        // A zero budget rolls back to the exact source representation.
        let rolled = edit_periodic_curve(&source, operation, parameter, degree, 0., None).unwrap();
        let certificate = &rolled["certificate"];
        assert_eq!(certificate["accepted"].as_bool(), Some(false));
        assert_eq!(certificate["rolledBack"].as_bool(), Some(true));
        let curve = decode_curve(&rolled["curve"]);
        assert_eq!(curve, source);
    }
    // Malformed operation names, parameters and budgets are typed refusals.
    assert!(edit_periodic_curve(&source, "twist", 3., 0, 10., None).is_err());
    assert!(edit_periodic_curve(&source, "insert", 1.5, 0, 10., None).is_err());
    assert!(edit_periodic_curve(&source, "insert", 6.0, 0, 10., None).is_err());
    assert!(edit_periodic_curve(&source, "insert", 3.5, 0, -1., None).is_err());
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    open.validate().unwrap();
    assert!(edit_periodic_curve(&open, "insert", 0.5, 0, 10., None).is_err());
}

#[test]
fn periodic_split_codec_tiles_the_domain_and_certifies_orientation() {
    let source = periodic_curve();
    let value = split_periodic_curve(&source, 4., None).unwrap();
    let certificate = &value["certificate"];
    assert_eq!(
        certificate["operation"].as_str(),
        Some("periodic-seam-split")
    );
    assert_eq!(certificate["orientationPreserved"].as_bool(), Some(true));
    assert_eq!(
        certificate["sourceSeam"]["domain"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let coverage = certificate["coverage"].as_array().unwrap();
    assert_eq!(coverage.len(), 2);
    let curves = value["curves"].as_array().unwrap();
    assert_eq!(curves.len(), 2);
    let first = decode_curve(&curves[0]);
    let second = decode_curve(&curves[1]);
    assert!(!first.periodic && !second.periodic);
    assert_eq!(first.domain(), [4., 6.]);
    assert_eq!(second.domain(), [2., 4.]);
    // The end of the second piece coincides with the start of the first.
    let seam_end = second.evaluate(4.).unwrap().point;
    let seam_start = first.evaluate(4.).unwrap().point;
    assert!(distance(&seam_end, &seam_start) <= 1e-12);
    // Refusals: non-periodic sources and seam parameters outside the domain.
    assert!(split_periodic_curve(&source, 2., None).is_err());
    assert!(split_periodic_curve(&source, 6., None).is_err());
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(split_periodic_curve(&open, 0.5, None).is_err());
}

#[test]
fn periodic_surface_edit_codec_keeps_the_wrapped_axis() {
    let source = periodic_cylinder();
    let value = edit_periodic_surface(&source, Axis::U, "insert", 3.5, 0, 10., None).unwrap();
    let certificate = &value["certificate"];
    assert_eq!(
        certificate["operation"].as_str(),
        Some("periodic-surface-insert")
    );
    assert_eq!(certificate["axis"].as_str(), Some("u"));
    assert_eq!(certificate["accepted"].as_bool(), Some(true));
    assert_eq!(certificate["rolledBack"].as_bool(), Some(false));
    assert_eq!(certificate["wrappedStorage"].as_bool(), Some(true));
    assert!(certificate["representativeSeam"].is_object());
    assert!(
        certificate["conditioning"]["sampledTransverseLines"]
            .as_u64()
            .is_some()
    );
    assert!(
        certificate["hausdorffErrorUpper"]
            .as_f64()
            .unwrap()
            .is_finite()
    );
    let edited: Surface = value_codec::from_value(value["surface"].clone()).unwrap();
    edited.validate().unwrap();
    assert!(edited.periodic_u);
    let domain = |surface: &Surface| {
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ]
    };
    assert_eq!(domain(&edited), domain(&periodic_cylinder()));
    // A zero budget rolls the surface back to the exact source control net.
    let rolled = edit_periodic_surface(&source, Axis::U, "insert", 3.5, 0, 0., None).unwrap();
    assert_eq!(rolled["certificate"]["accepted"].as_bool(), Some(false));
    assert_eq!(rolled["certificate"]["rolledBack"].as_bool(), Some(true));
    let rolled_surface: Surface = value_codec::from_value(rolled["surface"].clone()).unwrap();
    assert_eq!(rolled_surface.control_points, source.control_points);
    assert_eq!(rolled_surface.weights, source.weights);
    // Elevation keeps the storage periodic.
    let elevated = edit_periodic_surface(&source, Axis::U, "elevate", 0., 3, 10., None).unwrap();
    assert_eq!(
        elevated["certificate"]["operation"].as_str(),
        Some("periodic-surface-elevate")
    );
    let elevated_surface: Surface = value_codec::from_value(elevated["surface"].clone()).unwrap();
    elevated_surface.validate().unwrap();
    assert!(elevated_surface.periodic_u);
    // Malformed operations, axes and parameters are refused.
    assert!(edit_periodic_surface(&source, Axis::U, "twist", 3., 0, 10., None).is_err());
    assert!(edit_periodic_surface(&source, Axis::U, "insert", 1., 0, 10., None).is_err());
    match edit_periodic_surface(&source, Axis::U, "insert", 3., 0, f64::NAN, None) {
        Err(_) => {}
        Ok(value) => {
            // A NaN error budget can never certify the edit.
            assert_eq!(value["certificate"]["accepted"].as_bool(), Some(false));
        }
    }
}

#[test]
fn projection_evidence_exposes_affine_and_curved_classifications() {
    // Affine XY plate: the Gram proof certifies the unique affine projection.
    let plate = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 1.], vec![0., 1., 1.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    plate.validate().unwrap();
    let value = project_surface(&plate, [0.4, 0.6, 2.], None).unwrap();
    assert_eq!(value["version"].as_str(), Some("nurbs-foundation/4"));
    assert!(value["status"].is_string());
    assert!((value["globalDistanceUpper"].as_f64().unwrap() - 1.).abs() <= 1e-9);
    let candidates = value["candidates"].as_array().unwrap();
    assert!(!candidates.is_empty());
    for candidate in candidates {
        assert_eq!(candidate["parameterBox"].as_array().unwrap().len(), 4);
        assert_eq!(candidate["point"].as_array().unwrap().len(), 3);
        let classification = candidate["classification"].as_str().unwrap();
        assert!(
            [
                "certified_unique_affine_projection",
                "certified_unique_krawczyk_or_separated",
                "certified_global_candidate_box",
            ]
            .contains(&classification)
        );
    }
    assert_eq!(
        value["uniquenessProof"]["method"].as_str(),
        Some("strict-convex-affine-Gram")
    );
    assert_eq!(value["coverage"]["complete"].as_bool(), Some(true));
    assert!(value["coverage"]["subdivisions"].as_u64().is_some());
    assert_eq!(value["evidence"]["maxEntityErrorMm"].as_f64(), Some(1e-6));
    // Curved quadratic patch: the affine proof no longer applies.
    let patch = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0.5, 0.25], vec![0., 1., 1.]],
            vec![
                vec![0.5, 0., 0.25],
                vec![0.5, 0.5, 0.5],
                vec![0.5, 1., 1.25],
            ],
            vec![vec![1., 0., 1.], vec![1., 0.5, 1.25], vec![1., 1., 2.]],
        ],
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    patch.validate().unwrap();
    let value = project_surface(&patch, [0.5, 0.5, 2.], None).unwrap();
    let candidates = value["candidates"].as_array().unwrap();
    assert!(!candidates.is_empty());
    assert!(value["globalDistanceUpper"].as_f64().unwrap() >= 0.5);
    if let Some(method) = value["uniquenessProof"]["method"].as_str() {
        assert!(
            method.contains("Krawczyk") || method.contains("distance") || method.contains("affine"),
            "unexpected proof method {method}"
        );
    }
    // Non-finite query points and invalid surfaces are refused.
    assert!(project_surface(&plate, [f64::NAN, 0., 0.], None).is_err());
    let mut invalid = plate.clone();
    invalid.weights[0][0] = -1.;
    assert!(project_surface_report(&invalid, [0., 0., 0.], None).is_err());
}

#[test]
fn curve_surface_distance_covers_tangent_and_multispan_curves() {
    let plate = Surface {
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
    plate.validate().unwrap();
    // A straight line half a unit above the plate.
    let tangent = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.2, 0.2, 0.5], vec![0.8, 0.8, 0.5]],
        weights: vec![1., 1.],
        periodic: false,
    };
    tangent.validate().unwrap();
    let report = curve_surface_distance::distance(&tangent, &plate, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[0] <= 0.5);
    assert!(report.distance_interval[1] >= 0.5);
    // A two-span curve still produces a certified interval.
    let multispan = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![vec![0.1, 0.1, 2.], vec![0.5, 0.5, 2.], vec![0.9, 0.9, 2.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    multispan.validate().unwrap();
    let report = curve_surface_distance::distance(&multispan, &plate, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[0] <= 2.);
    assert!(report.distance_interval[1] >= 2.);
    // A tiny budget yields a conservative non-converged report, not a lie.
    let limited = curve_surface_distance::distance(&tangent, &plate, 1e-12, 1).unwrap();
    assert!(limited.distance_interval[0] <= limited.distance_interval[1]);
    // Invalid curves and surfaces are refused.
    let mut invalid = tangent.clone();
    invalid.weights[0] = -1.;
    assert!(curve_surface_distance::distance(&invalid, &plate, 1e-6, 100).is_err());
    let mut invalid_plate = plate.clone();
    invalid_plate.weights[0][0] = f64::NAN;
    assert!(curve_surface_distance::distance(&tangent, &invalid_plate, 1e-6, 100).is_err());
}
