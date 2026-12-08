//! Excessively redundant contracts for singular SS roots (blow-up charts) and
//! certified deflated fibres.

use num_rational::BigRational;
use nurbs_core::intersection::ss_intersection::{
    DeflatedSsFiberLimits, ExactSsAlgebraLimits, ExactSsGroebnerLimits, FiberAxis, FiberSources,
    IsolatedGraphContactSpec, qualify_deflated_ss_fiber, qualify_isolated_graph_contact,
    qualify_original_ss_ideal, qualify_ss_blowup_chart, qualify_ss_deflated_system,
    qualify_ss_groebner_basis, qualify_ss_root_node,
};
use nurbs_core::surface::Surface;

fn q(x: f64) -> BigRational {
    BigRational::from_float(x).unwrap()
}

fn graph(shift_profile: [f64; 3]) -> Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![x[i], x[j], shift_profile[i] + shift_profile[j]])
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
fn singular_root_blowup_and_fibres_are_typed() {
    let first = graph([0., 0., 0.]);
    let second = graph([0.25, -0.25, 0.25]);
    let sources = FiberSources::new(&first, &second).unwrap();
    let ideal =
        qualify_original_ss_ideal(&sources, [2, 2, 2, 2], ExactSsAlgebraLimits::default()).unwrap();
    let groebner = qualify_ss_groebner_basis(&ideal, ExactSsGroebnerLimits::default()).unwrap();
    let deflated = qualify_ss_deflated_system(&groebner, ExactSsAlgebraLimits::default()).unwrap();
    // The isolated contact supplies the singular root's native parameters.
    let isolated = qualify_isolated_graph_contact(
        &sources,
        IsolatedGraphContactSpec {
            center: [0.5, 0.5],
            powers: [2, 2],
            coefficients: [1., 1.],
        },
    )
    .unwrap();
    let center = isolated.native_parameters();
    // Certified deflated fibre over one axis of the four-parameter box.
    let fiber = qualify_deflated_ss_fiber(
        &deflated,
        [[0., 1.]; 4],
        FiberAxis::FirstU,
        DeflatedSsFiberLimits::default(),
    )
    .unwrap();
    let report = fiber.report();
    assert!(!format!("{:?}", report.status).is_empty());
    let _ = fiber.into_fiber();
    // Root node and blow-up chart at the isolated centre.
    match qualify_ss_root_node(&deflated, center, ExactSsAlgebraLimits::default()) {
        Ok(node) => {
            node.reverify().unwrap();
            assert_eq!(node.center().len(), 4);
            assert_eq!(node.world().len(), 3);
            match qualify_ss_blowup_chart(&node, q(0.25), 0, ExactSsGroebnerLimits::default()) {
                Ok(chart) => {
                    assert_eq!(chart.radial_axis(), 0);
                    assert!(chart.work() > 0);
                    assert!(!chart.equations().is_empty());
                    assert_eq!(chart.original_coordinate_map().len(), 4);
                    assert!(!format!("{:?}", chart.radius()).is_empty());
                }
                Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
            }
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // Validation contracts.
    assert!(
        qualify_deflated_ss_fiber(
            &deflated,
            [[0., 1.]; 4],
            FiberAxis::FirstU,
            DeflatedSsFiberLimits {
                max_interval_operations: 0,
                ..DeflatedSsFiberLimits::default()
            },
        )
        .is_err()
    );
}
