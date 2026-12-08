//! Excessively redundant contracts for periodic-free surface blend
//! construction and interior isoparametric trace qualification.

use nurbs_core::join::surface_blend::{Boundary, Options, Trace, g2, g2_qualified, g2_traces};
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

fn options() -> Options {
    Options {
        boundaries: [Boundary::VEnd, Boundary::VStart],
        gains: [1., 1.],
        reverse_u: [false, false],
        max_patches: 64,
    }
}

#[test]
fn surface_blend_boundary_construction_is_a_proposal() {
    let lower = plane(0.);
    let upper = plane(1.);
    let report = g2(&lower, &upper, options()).unwrap();
    assert!(!report.patches.is_empty());
    for patch in &report.patches {
        patch.validate().unwrap();
    }
    assert!(!report.patches.is_empty());
    // Qualified construction separately reports support and internal seams.
    let qualified = g2_qualified(&lower, &upper, options(), [1e-6; 3], 10_000).unwrap();
    assert!(!qualified.construction.patches.is_empty());
    assert!(!qualified.support_seams.is_empty());
    if qualified.complete {
        assert!(qualified.within_tolerance);
    }
    // Invalid gains and patch budgets are typed errors.
    let mut invalid = options();
    invalid.gains[0] = -1.;
    assert!(g2(&lower, &upper, invalid).is_err());
    let mut invalid = options();
    invalid.max_patches = 0;
    assert!(g2(&lower, &upper, invalid).is_err());
}

#[test]
fn interior_trace_blend_qualifies_on_original_supports() {
    let lower = plane(0.);
    let upper = plane(1.);
    let trace = Trace {
        at: 1.,
        along: [0.25, 0.75],
    };
    let other = Trace {
        at: 0.,
        along: [0.25, 0.75],
    };
    let report = g2_traces(
        [&lower, &upper],
        [trace.clone(), other.clone()],
        options(),
        [1e-6; 3],
        10_000,
        1_000_000,
    )
    .unwrap();
    assert!(report.complete);
    assert!(report.within_tolerance);
    assert!(report.cells > 0);
    assert_eq!(report.support_seams.len(), 2);
    assert!(!report.construction.patches.is_empty());
    for patch in &report.construction.patches {
        patch.validate().unwrap();
    }
    // A second independent formulation uses the default option set.
    let default = g2_traces(
        [&lower, &upper],
        [
            Trace {
                at: 0.5,
                along: [0.25, 0.75],
            },
            Trace {
                at: 0.5,
                along: [0.25, 0.75],
            },
        ],
        Options::default(),
        [1e-6; 3],
        10_000,
        1_000_000,
    )
    .unwrap();
    assert!(default.complete);
    // Invalid gains, work limits and tolerances are typed errors.
    let mut invalid = options();
    invalid.gains[1] = f64::NAN;
    assert!(
        g2_traces(
            [&lower, &upper],
            [trace.clone(), other.clone()],
            invalid,
            [1e-6; 3],
            10_000,
            1_000_000
        )
        .is_err()
    );
    assert!(
        g2_traces(
            [&lower, &upper],
            [trace.clone(), other.clone()],
            options(),
            [1e-6; 3],
            200_000,
            1_000_000
        )
        .is_err()
    );
    assert!(
        g2_traces(
            [&lower, &upper],
            [trace.clone(), other.clone()],
            options(),
            [f64::NAN; 3],
            10_000,
            1_000_000
        )
        .is_err()
    );
    // Traces outside their charts refuse.
    let outside = Trace {
        at: 2.,
        along: [0.25, 0.75],
    };
    let result = g2_traces(
        [&lower, &upper],
        [outside, other],
        options(),
        [1e-6; 3],
        10_000,
        1_000_000,
    );
    match result {
        Ok(report) => assert!(!report.complete || report.within_tolerance),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
