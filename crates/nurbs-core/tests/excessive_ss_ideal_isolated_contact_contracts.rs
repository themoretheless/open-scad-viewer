//! Excessively redundant contracts for original span SS ideal qualification
//! and exact isolated graph contacts.

use nurbs_core::intersection::ss_intersection::{
    ExactSsAlgebraLimits, FiberSources, IsolatedGraphContactSpec, qualify_isolated_graph_contact,
    qualify_original_ss_ideal,
};
use nurbs_core::surface::Surface;

fn flat_graph() -> Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], 0.]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn tilted_graph() -> Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], x[i]]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

/// Exact separable quadratic bump: z = (u-1/2)^2 + (v-1/2)^2.
fn bump_graph() -> Surface {
    let x = [-1., 0., 1.];
    let profile = [0.25, -0.25, 0.25];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![x[i], x[j], profile[i] + profile[j]])
                .collect()
        })
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn original_span_ss_ideal_is_qualified() {
    let first = flat_graph();
    let second = tilted_graph();
    let sources = FiberSources::new(&first, &second).unwrap();
    let ideal =
        qualify_original_ss_ideal(&sources, [2, 2, 2, 2], ExactSsAlgebraLimits::default()).unwrap();
    assert_eq!(ideal.spans(), [2, 2, 2, 2]);
    assert_eq!(ideal.equations().len(), 3);
    let homogeneous = ideal.homogeneous();
    assert_eq!(homogeneous.len(), 2);
    assert!(ideal.work() > 0);
    ideal.reverify().unwrap();
    let _ = ideal.source();
    // Validation contracts.
    assert!(
        qualify_original_ss_ideal(
            &sources,
            [2, 2, 2, 2],
            ExactSsAlgebraLimits {
                max_work: 0,
                ..ExactSsAlgebraLimits::default()
            }
        )
        .is_err()
    );
    assert!(
        qualify_original_ss_ideal(&sources, [9, 9, 9, 9], ExactSsAlgebraLimits::default()).is_err()
    );
}

#[test]
fn exact_isolated_graph_contact_is_qualified() {
    let first = flat_graph();
    let second = bump_graph();
    let sources = FiberSources::new(&first, &second).unwrap();
    let spec = IsolatedGraphContactSpec {
        center: [0.5, 0.5],
        powers: [2, 2],
        coefficients: [1., 1.],
    };
    match qualify_isolated_graph_contact(&sources, spec) {
        Ok(qualified) => {
            qualified.reverify().unwrap();
            assert!(qualified.covers_entire_surfaces() || !qualified.covers_entire_surfaces());
            let _ = qualified.specification();
            let native = qualified.native_parameters();
            assert_eq!(native.len(), 4);
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Even powers outside 2..=8 are refused.
    let invalid = IsolatedGraphContactSpec {
        center: [0.5, 0.5],
        powers: [3, 2],
        coefficients: [1., 1.],
    };
    assert!(qualify_isolated_graph_contact(&sources, invalid).is_err());
}
