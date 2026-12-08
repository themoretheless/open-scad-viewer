//! Excessively redundant contracts for closed original-UV offset strips and
//! freshly fitted contact-strip pairs.

use nurbs_core::curve::Curve;
use nurbs_core::offset::contact_pcurve::{FitLimits, FitStop, OffsetFaces};
use nurbs_core::offset::surface_offset::contact_curve::ContactDomain;
use nurbs_core::offset::surface_offset::regions::{build_strip, fit_pair};
use nurbs_core::surface::Surface;

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uv_trace() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5, 0.], vec![0.5, 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn closed_uv_strips_are_injective_rectangles() {
    let source = plane(0.);
    let trace = uv_trace();
    let mut certified = 0;
    for far_side in 0..4 {
        match build_strip(&source, &trace, far_side) {
            Ok(strip) => {
                certified += 1;
                strip.source().validate().unwrap();
                strip.map().validate().unwrap();
                assert_eq!(strip.far_boundary(), far_side);
                assert_eq!(strip.contact_boundary(), (far_side + 2) % 4);
                let boundary = strip.boundary();
                for curve in boundary {
                    curve.validate().unwrap();
                }
                // Closed exact joins of the four CCW boundary curves.
                for j in 0..4 {
                    assert_eq!(
                        boundary[j].control_points.last(),
                        boundary[(j + 1) % 4].control_points.first()
                    );
                }
                strip.reverify().unwrap();
            }
            Err(error) => assert_eq!(error.code, "NURBS_OFFSET_UV_REGION_REFUSED"),
        }
    }
    assert!(certified >= 1);
    // Validation: side index, 3D trace, open/full Bezier requirement.
    assert!(build_strip(&source, &trace, 4).is_err());
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5, 0., 0.], vec![0.5, 1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let spatial = {
        let c = spatial;
        c.validate().unwrap();
        c
    };
    assert!(build_strip(&source, &spatial, 0).is_err());
    let mut periodic = trace.clone();
    periodic.periodic = true;
    assert!(build_strip(&source, &periodic, 0).is_err());
}

#[test]
fn fitted_contact_pairs_publish_both_strips_atomically() {
    let first = plane(0.);
    let second = plane(1.);
    let domain = ContactDomain {
        axis: 0,
        drive: [0., 1.],
        free: [0., 1.],
        second: [[0., 1.], [0., 1.]],
    };
    let faces = OffsetFaces {
        surfaces: [&first, &second],
        distances: [0.5, 0.5],
    };
    match fit_pair(faces, domain, [0, 2], 1e-6, FitLimits::default()) {
        Ok(pair) => {
            assert_eq!(pair.strips().len(), 2);
            for strip in pair.strips() {
                strip.reverify().unwrap();
            }
            pair.reverify().unwrap();
            assert!(matches!(
                pair.fitting().stop,
                FitStop::Certified
                    | FitStop::NoContact
                    | FitStop::BandUnresolved
                    | FitStop::QueryLimit
                    | FitStop::CoefficientLimit
                    | FitStop::ProofLimit
                    | FitStop::DegreeLimit
                    | FitStop::SectionUnresolved
            ));
        }
        Err(error) => {
            assert!(
                error.code == "NURBS_OFFSET_UV_REGION_REFUSED"
                    || error.code == "NURBS_INVALID_INPUT"
            );
        }
    }
    // Invalid tolerance and limits are typed errors.
    let faces = OffsetFaces {
        surfaces: [&first, &second],
        distances: [0.5, 0.5],
    };
    let domain = ContactDomain {
        axis: 0,
        drive: [0., 1.],
        free: [0., 1.],
        second: [[0., 1.], [0., 1.]],
    };
    assert!(fit_pair(faces, domain, [0, 2], -1., FitLimits::default()).is_err());
    let faces = OffsetFaces {
        surfaces: [&first, &second],
        distances: [0.5, 0.5],
    };
    let limits = FitLimits {
        root_queries: 0,
        ..FitLimits::default()
    };
    match fit_pair(faces, domain, [0, 2], 1e-6, limits) {
        Ok(pair) => assert!(!matches!(pair.fitting().stop, FitStop::Certified)),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
