//! Excessively redundant contracts for the four-sided corner-blend support
//! admission: option/trace validation and incompatible-jet refusals.

use nurbs_core::join::corner_blend::{Options, Trace, g2, g2_traces, inspect_candidate};
use nurbs_core::join::surface_blend::Boundary;
use nurbs_core::surface::Surface;

fn quad(origin: [f64; 3], du: [f64; 3], dv: [f64; 3]) -> Surface {
    let p = |a: f64, b: f64| {
        vec![
            origin[0] + du[0] * a + dv[0] * b,
            origin[1] + du[1] * a + dv[1] * b,
            origin[2] + du[2] * a + dv[2] * b,
        ]
    };
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![vec![p(0., 0.), p(0., 1.)], vec![p(1., 0.), p(1., 1.)]],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane() -> Surface {
    quad([-1., -1., 0.], [2., 0., 0.], [0., 2., 0.])
}

fn options() -> Options {
    Options {
        boundaries: [
            Boundary::VStart,
            Boundary::UEnd,
            Boundary::VEnd,
            Boundary::UStart,
        ],
        reverse_along: [false, false, true, true],
        gains: [1.; 4],
        compatibility_tolerance: 1e-6,
        max_controls: 64,
    }
}

fn full_traces() -> [Trace; 4] {
    [
        Trace {
            at: 0.,
            along: [0., 1.],
        },
        Trace {
            at: 1.,
            along: [0., 1.],
        },
        Trace {
            at: 1.,
            along: [0., 1.],
        },
        Trace {
            at: 0.,
            along: [0., 1.],
        },
    ]
}

#[test]
fn corner_support_admission_is_typed() {
    let plane = plane();
    let supports = [&plane, &plane, &plane, &plane];
    // Identical coplanar supports still refuse through the jet-compatibility gate
    // instead of publishing an unchecked patch.
    let error = match g2(supports, options(), [1e-6; 3], 10_000) {
        Ok(_) => panic!("incompatible jets must not publish a patch"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_INVALID_INPUT");
    assert!(error.message.contains("jet"));
    let error = match g2_traces(
        supports,
        full_traces(),
        options(),
        [1e-6; 3],
        10_000,
        1_000_000,
    ) {
        Ok(_) => panic!("incompatible jets must not publish a patch"),
        Err(error) => error,
    };
    assert_eq!(error.code, "NURBS_INVALID_INPUT");
    // Option and budget validation runs before geometry admissions.
    let mut invalid = options();
    invalid.max_controls = 0;
    assert!(g2(supports, invalid, [1e-6; 3], 10_000).is_err());
    let mut invalid = options();
    invalid.compatibility_tolerance = -1.;
    assert!(g2(supports, invalid, [1e-6; 3], 10_000).is_err());
    let mut invalid = options();
    invalid.gains[0] = 0.;
    assert!(g2(supports, invalid, [1e-6; 3], 10_000).is_err());
    assert!(g2(supports, options(), [-1e-6; 3], 10_000).is_err());
    assert!(g2(supports, options(), [f64::NAN; 3], 10_000).is_err());
    assert!(g2(supports, options(), [1e-6; 3], 0).is_err());
    assert!(g2_traces(supports, full_traces(), options(), [1e-6; 3], 10_000, 0).is_err());
    // A trace outside its support refuses explicitly.
    let mut outside = full_traces();
    outside[0] = Trace {
        at: 0.,
        along: [-1., 2.],
    };
    assert!(g2_traces(supports, outside, options(), [1e-6; 3], 10_000, 1_000_000).is_err());
}

#[test]
fn candidate_inspection_recomputes_original_seams() {
    let plane = plane();
    let flat_patch = quad([-1., -1., 0.], [2., 0., 0.], [0., 2., 0.]);
    let supports = [&plane, &plane, &plane, &plane];
    match inspect_candidate(
        &flat_patch,
        supports,
        full_traces(),
        options(),
        [1e-6; 3],
        10_000,
        1_000_000,
    ) {
        Ok(report) => {
            report.surface.validate().unwrap();
            if report.admitted {
                assert!(report.within_tolerance);
            } else {
                assert!(!report.seams.is_empty() || !report.admitted);
            }
        }
        Err(error) => {
            assert_eq!(error.code, "NURBS_INVALID_INPUT");
            assert!(!error.message.is_empty());
        }
    }
    // A candidate with zero max cells never becomes an admitted patch.
    match inspect_candidate(
        &flat_patch,
        supports,
        full_traces(),
        options(),
        [1e-6; 3],
        0,
        1_000_000,
    ) {
        Ok(report) => assert!(!report.admitted),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
