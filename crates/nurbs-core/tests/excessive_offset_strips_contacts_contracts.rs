//! Excessively redundant contracts for offset UV strips, world contact
//! curves and natural-boundary contact tubes.

use nurbs_core::curve::Curve;
use nurbs_core::offset::contact_pcurve::OffsetFaces;
use nurbs_core::offset::surface_offset::boundary_contact::{Boundary, Limits as BoundaryLimits};
use nurbs_core::offset::surface_offset::contact_curve::{
    ContactDomain, Limits as ContactLimits, certify as certify_contact_curve,
};
use nurbs_core::offset::surface_offset::regions::build_strip;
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

fn vertical_plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0., 1.]],
            vec![vec![0., 1., 0.], vec![0., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn uv_contact_strips_are_qualified() {
    let source = plane(0.);
    let trace = line2([0.2, 0.5], [0.8, 0.5]);
    for far_side in [2usize, 3] {
        match build_strip(&source, &trace, far_side) {
            Ok(strip) => {
                strip.reverify().unwrap();
                assert_eq!(strip.far_boundary().max(0), far_side.max(0));
                assert!(!strip.boundary().is_empty());
                strip.map().validate().unwrap();
                strip.contact_trace().validate().unwrap();
                assert!(strip.contact_boundary() < 4);
                let _ = strip.clock_reversed();
            }
            Err(error) => assert_eq!(error.code, "NURBS_OFFSET_UV_REGION_REFUSED"),
        }
    }
    // A world trace is not a UV trace.
    let world = line3([0., 0.5, 0.], [1., 0.5, 0.]);
    assert!(build_strip(&source, &world, 2).is_err() || build_strip(&source, &world, 2).is_err());
    assert!(build_strip(&source, &trace, 9).is_err());
}

#[test]
fn world_contact_curve_certification_is_typed() {
    let first = vertical_plane();
    let second = plane(0.);
    let candidate = line3([0.5, 0., 0.5], [0.5, 1., 0.5]);
    let domain = ContactDomain {
        axis: 0,
        drive: [0., 1.],
        free: [0., 1.],
        second: [[0., 1.], [0., 1.]],
    };
    let limits = ContactLimits {
        cells: 10_000,
        spans: 128,
        section_refinements: 128,
        band_refinements: 128,
    };
    match certify_contact_curve(
        &candidate,
        OffsetFaces {
            surfaces: [&first, &second],
            distances: [0.5, 0.5],
        },
        domain,
        1e-6,
        limits,
    ) {
        Ok(report) => {
            assert!(!report.reason.is_empty());
            assert!(report.visited > 0 || !report.cells.is_empty());
            let _ = report.world_correspondence_proven;
            let _ = report.error_upper_mm;
            let _ = report.band_queries;
            let _ = report.section_queries;
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Validation contracts.
    assert!(
        certify_contact_curve(
            &candidate,
            OffsetFaces {
                surfaces: [&first, &second],
                distances: [0.5, 0.5],
            },
            domain,
            0.,
            limits,
        )
        .is_err()
    );
}

#[test]
fn boundary_contact_tubes_are_typed() {
    let first = plane(0.);
    let second = plane(0.);
    for boundary in [
        Boundary {
            source: 0,
            axis: 0,
            high: false,
        },
        Boundary {
            source: 1,
            axis: 1,
            high: true,
        },
    ] {
        match nurbs_core::offset::surface_offset::boundary_contact::certify(
            [&first, &second],
            [0.5, -0.5],
            boundary,
            [[[0., 1.], [0., 1.]], [[0., 1.], [0., 1.]]],
            BoundaryLimits {
                spans: 32,
                inward_fraction: 0.01,
            },
        ) {
            Ok(proof) => {
                assert!(proof.original_tube()[0][0][0] <= proof.original_tube()[0][0][1]);
                let _ = proof.verdict();
                let _ = proof.witness();
                let _ = proof.boundary();
            }
            Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
        }
    }
    // Invalid owner/axis are typed.
    assert!(
        nurbs_core::offset::surface_offset::boundary_contact::certify(
            [&first, &second],
            [0.5, -0.5],
            Boundary {
                source: 2,
                axis: 0,
                high: false,
            },
            [[[0., 1.], [0., 1.]], [[0., 1.], [0., 1.]]],
            BoundaryLimits::default(),
        )
        .is_err()
    );
}
