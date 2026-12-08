//! Excessively redundant contracts for the `nurbs-intersect` host codec.
//!
//! Every reachable component/report type is produced through its real query,
//! serialized with the compatibility codec and checked for its stable `kind`
//! discriminator and numeric fields. Surface traces must additionally
//! round-trip through `Deserialize` and keep sampling the same geometry after
//! the round-trip; malformed or unknown trace kinds are typed refusals.

#![cfg(feature = "codec")]

use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Contact, Coverage, CurvePlaneComponent, CurveSegmentComponent, CurveSurfaceComponent, Options,
    Plane, SurfacePlaneComponent, SurfaceSurfaceComponent, SurfaceTrace, curve_curve, curve_plane,
    curve_segment, curve_surface, surface_plane, surface_surface,
};
use value_codec::{Deserialize, Serialize};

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

fn horizontal_patch(z: f64) -> Surface {
    bezier_patch(vec![
        vec![[0., 0., z], [0., 1., z]],
        vec![[1., 0., z], [1., 1., z]],
    ])
}

fn sloped_patch() -> Surface {
    bezier_patch(vec![
        vec![[0., 0., 0.], [0., 1., 0.5]],
        vec![[1., 0., 0.5], [1., 1., 1.]],
    ])
}

fn vertical_patch(x: f64) -> Surface {
    bezier_patch(vec![
        vec![[x, 0., 0.], [x, 0., 1.]],
        vec![[x, 1., 0.], [x, 1., 1.]],
    ])
}

fn z_plane(offset: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset,
    }
}

#[test]
fn curve_plane_components_serialize_with_kind_and_contact() {
    let crossing = line_curve([0., 0., -1.], [0., 0., 1.]);
    let report = curve_plane(&crossing, z_plane(0.), Options::default()).unwrap();
    let value = report.to_value();
    assert_eq!(value["coverage"].as_str(), Some("numerically_resolved"));
    assert_eq!(value["permitsTopologyChange"].as_bool(), Some(false));
    let components = value["components"].as_array().unwrap();
    assert_eq!(components[0]["kind"].as_str(), Some("point"));
    assert!(components[0]["curve"]["parameter"].as_f64().is_some());
    assert!(components[0]["curve"]["parameterInterval"].is_array());
    assert_eq!(components[0]["curve"]["multiplicity"].as_u64(), Some(1));
    let contact = components[0]["curve"]["contact"].as_str().unwrap();
    assert!(contact == "transverse" || contact == "boundary");

    // The coplanar line publishes an overlap component with its own fields.
    let coplanar = line_curve([0., 0., 0.], [1., 0., 0.]);
    let report = curve_plane(&coplanar, z_plane(0.), Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    let value = report.to_value();
    let overlap = &value["components"].as_array().unwrap()[0];
    assert_eq!(overlap["kind"].as_str(), Some("overlap"));
    assert_eq!(overlap["parameterInterval"].as_array().unwrap().len(), 2);
    assert!(overlap["controlResidual"].as_f64().is_some());
}

#[test]
fn curve_curve_components_serialize_points_and_overlaps() {
    let first = line_curve([0., 0., 0.], [1., 1., 0.]);
    let second = line_curve([0., 1., 0.], [1., 0., 0.]);
    let report = curve_curve(&first, &second, Options::default()).unwrap();
    let value = report.to_value();
    let point = &value["components"].as_array().unwrap()[0];
    assert_eq!(point["kind"].as_str(), Some("point"));
    assert!(point["first"].as_f64().is_some());
    assert!(point["second"].as_f64().is_some());
    assert!(point["firstInterval"].is_array());
    assert!(point["point"].is_array());
    assert!(point["residual"].as_f64().is_some());
    assert!(point["contact"].as_str().is_some());

    // Coincident collinear lines publish the paired overlap intervals.
    let short = line_curve([0., 0., 0.], [0.5, 0., 0.]);
    let long = line_curve([0., 0., 0.], [1., 0., 0.]);
    let report = curve_curve(&short, &long, Options::default()).unwrap();
    let value = report.to_value();
    let overlap = &value["components"].as_array().unwrap()[0];
    assert_eq!(overlap["kind"].as_str(), Some("overlap"));
    assert!(overlap["firstInterval"].is_array());
    assert!(overlap["secondInterval"].is_array());
    assert!(overlap["reversed"].as_bool().is_some());
    assert!(overlap["maxControlResidual"].as_f64().is_some());
}

#[test]
fn curve_segment_and_curve_surface_components_serialize_nested_correspondence() {
    let curve = line_curve([0., 0., 0.], [1., 1., 0.]);
    let report = curve_segment(&curve, [0.5, -1., 0.], [0.5, 1., 0.], Options::default()).unwrap();
    let component = &report.components[0];
    assert!(matches!(component, CurveSegmentComponent::Point { .. }));
    let value = component.to_value();
    assert_eq!(value["kind"].as_str(), Some("point"));
    assert!(value["curve"]["parameter"].as_f64().is_some());
    assert!(value["segmentParameter"].as_f64().is_some());
    assert!(value["lineResidual"].as_f64().is_some());

    let surface = horizontal_patch(0.);
    let crossing = line_curve([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let report = curve_surface(&crossing, &surface, Options::default()).unwrap();
    assert!(!report.components.is_empty());
    let value = report.components[0].to_value();
    assert_eq!(value["kind"].as_str(), Some("point"));
    assert!(value["curve"]["parameter"].as_f64().is_some());
    assert_eq!(value["uv"].as_array().unwrap().len(), 2);
    assert!(value["surfaceResidual"].as_f64().is_some());
    // The coplanar curve over the whole patch is an explicit overlap.
    let inside = line_curve([0., 0., 0.], [1., 0., 0.]);
    let report = curve_surface(&inside, &surface, Options::default()).unwrap();
    let overlap = &report.components[0];
    assert!(matches!(overlap, CurveSurfaceComponent::Overlap { .. }));
    let value = overlap.to_value();
    assert_eq!(value["kind"].as_str(), Some("overlap"));
    assert_eq!(value["curveInterval"].as_array().unwrap().len(), 2);
}

#[test]
fn surface_plane_components_and_traces_round_trip_through_the_codec() {
    // Overlap component on a coplanar patch.
    let coplanar = horizontal_patch(0.);
    let report = surface_plane(&coplanar, z_plane(0.), Options::default()).unwrap();
    let overlap = &report.components[0];
    assert!(matches!(overlap, SurfacePlaneComponent::Overlap { .. }));
    let value = overlap.to_value();
    assert_eq!(value["kind"].as_str(), Some("overlap"));
    assert_eq!(value["parameterBox"].as_array().unwrap().len(), 4);
    assert!(value["controlResidual"].as_f64().is_some());

    // Procedural trace component plus its reversible host encoding.
    let report = surface_plane(&sloped_patch(), z_plane(0.5), Options::default()).unwrap();
    let component = report
        .components
        .iter()
        .find(|component| matches!(component, SurfacePlaneComponent::Curve { .. }))
        .expect("the sloped patch must retain a trace");
    let value = component.to_value();
    assert_eq!(value["kind"].as_str(), Some("curve"));
    assert_eq!(value["parameterBox"].as_array().unwrap().len(), 4);
    assert!(!value["samples"].as_array().unwrap().is_empty());
    assert!(value["maxSampleResidual"].as_f64().is_some());
    let samples = value["samples"].as_array().unwrap();
    assert_eq!(samples[0]["uv"].as_array().unwrap().len(), 2);
    assert!(samples[0]["planeResidual"].as_f64().is_some());

    // Serialize → Deserialize → Serialize must be a fixed point, and the
    // decoded trace must still reproduce the same geometry.
    let trace_value = value["trace"].clone();
    let trace: SurfaceTrace = SurfaceTrace::from_value(trace_value.clone()).unwrap();
    let round_trip = trace.to_value();
    assert_eq!(round_trip, trace_value);
    let curve = trace.to_curve().unwrap();
    curve.validate().unwrap();
    for step in 0..=8 {
        let point = curve.evaluate(step as f64 / 8.).unwrap().point;
        assert!((point[2] - 0.5).abs() <= 1e-7);
    }
    // Unknown or malformed trace payloads are typed refusals.
    assert!(SurfaceTrace::from_value(value_codec::json!({})).is_err());
    assert!(SurfaceTrace::from_value(value_codec::json!({"kind": "spiral"})).is_err());
    assert!(
        SurfaceTrace::from_value(value_codec::json!({
            "kind": "line",
            "surface": {"degreeU": 1},
            "plane": {"normal": [0., 0., 1.], "offset": 0.}
        }))
        .is_err()
    );
}

#[test]
fn surface_surface_components_serialize_their_boundaries_and_traces() {
    let coplanar = surface_surface(
        &horizontal_patch(0.),
        &horizontal_patch(0.),
        Options::default(),
    )
    .unwrap();
    let overlap_value = coplanar
        .components
        .iter()
        .find(|component| matches!(component, SurfaceSurfaceComponent::Overlap { .. }))
        .expect("coplanar patches must overlap");
    let value = overlap_value.to_value();
    assert_eq!(value["kind"].as_str(), Some("overlap"));
    assert!(!value["firstBoundary"].as_array().unwrap().is_empty());
    assert!(!value["secondBoundary"].as_array().unwrap().is_empty());
    assert!(!value["points"].as_array().unwrap().is_empty());
    assert!(value["maxSampleResidual"].as_f64().is_some());

    let crossing = surface_surface(
        &horizontal_patch(0.),
        &vertical_patch(0.5),
        Options::default(),
    )
    .unwrap();
    for component in &crossing.components {
        match component {
            SurfaceSurfaceComponent::Curve { .. } => {
                let value = component.to_value();
                assert_eq!(value["kind"].as_str(), Some("curve"));
                assert!(value["first"]["surface"].is_object());
                assert!(value["second"]["surface"].is_object());
                assert!(value["maxSampleResidual"].as_f64().is_some());
            }
            SurfaceSurfaceComponent::Point { .. } => {
                let value = component.to_value();
                assert_eq!(value["kind"].as_str(), Some("point"));
                assert!(value["residual"].as_f64().is_some());
            }
            SurfaceSurfaceComponent::Overlap { .. } => {
                let value = component.to_value();
                assert_eq!(value["kind"].as_str(), Some("overlap"));
            }
        }
    }
}

#[test]
fn component_contact_and_coverage_labels_are_stable() {
    // Contact labels: transverse, boundary and tangent all own a stable label
    // plus a numeric multiplicity.
    let crossing = line_curve([0., 0., -1.], [0., 0., 1.]);
    let point = match &curve_plane(&crossing, z_plane(0.), Options::default())
        .unwrap()
        .components[0]
    {
        CurvePlaneComponent::Point(point) => point.clone(),
        other => panic!("expected a point, got {other:?}"),
    };
    assert_eq!(point.contact.multiplicity(), 1);
    let value = point.to_value();
    let label = value["contact"].as_str().unwrap();
    assert!(label == "transverse" || label == "boundary");
    assert_eq!(value["multiplicity"].as_u64(), Some(1));
    assert!(matches!(
        point.contact,
        Contact::Transverse | Contact::Boundary
    ));

    // An empty query still reports the uncertified numerical coverage.
    let disjoint = line_curve([0., 0., 5.], [1., 0., 5.]);
    let report = curve_curve(
        &line_curve([0., 0., 0.], [1., 0., 0.]),
        &disjoint,
        Options::default(),
    )
    .unwrap();
    assert!(report.components.is_empty());
    let value = report.to_value();
    assert_eq!(value["coverage"].as_str(), Some("numerically_resolved"));
    assert_eq!(value["evidence"].as_str(), Some("numerical_uncertified"));
    assert_eq!(value["permitsTopologyChange"].as_bool(), Some(false));
}

#[test]
fn ruled_surface_components_and_correspondence_encode_their_discriminators() {
    use nurbs_intersect::{
        Contact, Coverage, CurveRuledSurfaceComponent, CurveSegmentComponent,
        CurveSurfaceComponent, OverlapCorrespondence, OverlapCorrespondenceKind, Report,
    };
    let point = CurveRuledSurfaceComponent::Point {
        t: 0.25,
        t_interval: [0.25, 0.25],
        uv: [0.2, 0.3],
        uv_box: [0., 0.5, 0.25, 0.5],
        point: [1., 2., 3.],
        residual: 1e-12,
        contact: Contact::Transverse,
    };
    let value = point.to_value();
    assert_eq!(value["kind"].as_str(), Some("point"));
    assert_eq!(value["t"].as_f64(), Some(0.25));
    assert_eq!(value["tInterval"].as_array().unwrap().len(), 2);
    assert_eq!(value["uvBox"].as_array().unwrap().len(), 4);
    assert_eq!(value["residual"].as_f64(), Some(1e-12));
    assert_eq!(value["contact"].as_str(), Some("transverse"));

    for (kind, label) in [
        (OverlapCorrespondenceKind::MobiusV, "mobius_v"),
        (OverlapCorrespondenceKind::AffineU, "affine_u"),
    ] {
        let correspondence = OverlapCorrespondence {
            kind,
            samples: [[0., 0.2, 0.], [0.5, 0.2, 0.5], [1., 0.2, 1.]],
        };
        let overlap = CurveRuledSurfaceComponent::Overlap {
            curve_interval: [0., 1.],
            uv_start: [0.2, 0.],
            uv_end: [0.2, 1.],
            max_control_residual: 1e-12,
            seam_wrap: false,
            correspondence: Some(correspondence),
        };
        let value = overlap.to_value();
        assert_eq!(value["kind"].as_str(), Some("overlap"));
        assert_eq!(value["curveInterval"].as_array().unwrap().len(), 2);
        assert_eq!(value["uvStart"].as_array().unwrap().len(), 2);
        assert_eq!(value["uvEnd"].as_array().unwrap().len(), 2);
        assert_eq!(value["seamWrap"].as_bool(), Some(false));
        assert_eq!(value["correspondence"]["kind"].as_str(), Some(label));
        assert_eq!(
            value["correspondence"]["samples"].as_array().unwrap().len(),
            3
        );
    }
    // Absent correspondence is encoded as null.
    let overlap = CurveRuledSurfaceComponent::Overlap {
        curve_interval: [0., 1.],
        uv_start: [0.5, 0.],
        uv_end: [0.5, 1.],
        max_control_residual: 0.,
        seam_wrap: true,
        correspondence: None,
    };
    let value = overlap.to_value();
    assert!(value["correspondence"].is_null());
    assert_eq!(value["seamWrap"].as_bool(), Some(true));
    // The report wrapper keeps the uncertified contract.
    let report: Report<CurveRuledSurfaceComponent> = Report {
        components: vec![point],
        unresolved: Vec::new(),
        boxes_visited: 4,
        bernstein_excluded: 3,
        coverage: Coverage::NumericallyResolved,
    };
    let value = report.to_value();
    assert_eq!(value["coverage"].as_str(), Some("numerically_resolved"));
    assert_eq!(value["permitsTopologyChange"].as_bool(), Some(false));
    assert_eq!(value["components"].as_array().unwrap().len(), 1);

    // The remaining component types keep their overlap discriminators.
    let surface_curve = CurveSurfaceComponent::Overlap {
        curve_interval: [0.1, 0.9],
    };
    let value = surface_curve.to_value();
    assert_eq!(value["kind"].as_str(), Some("overlap"));
    assert_eq!(value["curveInterval"].as_array().unwrap().len(), 2);
    let segment = CurveSegmentComponent::Overlap {
        curve_interval: [0.2, 0.8],
    };
    let value = segment.to_value();
    assert_eq!(value["kind"].as_str(), Some("overlap"));
    assert_eq!(value["curveInterval"].as_array().unwrap().len(), 2);
}

#[test]
fn ruled_and_ruled_u_surface_traces_round_trip_through_the_codec() {
    let surface = sloped_patch();
    let trace = SurfaceTrace::RuledU {
        surface: surface.clone(),
        plane: z_plane(0.5),
        v_interval: [0.1, 0.9],
    };
    let value = trace.to_value();
    assert_eq!(value["kind"].as_str(), Some("ruled_u"));
    assert_eq!(value["vInterval"].as_array().unwrap().len(), 2);
    let decoded = SurfaceTrace::from_value(value.clone()).unwrap();
    assert_eq!(decoded.to_value(), value);
    match decoded {
        SurfaceTrace::RuledU { v_interval, .. } => assert_eq!(v_interval, [0.1, 0.9]),
        _ => panic!("expected a ruled-u trace"),
    }
    let trace = SurfaceTrace::Ruled {
        surface: surface.clone(),
        plane: z_plane(0.5),
        u_interval: [0.25, 0.75],
    };
    let value = trace.to_value();
    assert_eq!(value["kind"].as_str(), Some("ruled"));
    assert_eq!(value["uInterval"].as_array().unwrap().len(), 2);
    let decoded = SurfaceTrace::from_value(value.clone()).unwrap();
    assert_eq!(decoded.to_value(), value);
    match decoded {
        SurfaceTrace::Ruled { u_interval, .. } => assert_eq!(u_interval, [0.25, 0.75]),
        _ => panic!("expected a ruled trace"),
    }
    // A malformed ruled trace without the interval payload is refused.
    assert!(
        SurfaceTrace::from_value(value_codec::json!({
            "kind": "ruled",
            "surface": surface.to_value(),
            "plane": z_plane(0.5).to_value()
        }))
        .is_err()
    );
}
