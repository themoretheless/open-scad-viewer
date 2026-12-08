//! Excessively redundant contracts for the original-graph transition patch:
//! self-contained polynomial graph supports, authored scalar width Bezier and
//! the three qualified profile builders.

use nurbs_core::construct::surfaces::original_graph_transition::{
    Budget, Patch, build, build_convex_g2, build_quadratic_core_g2,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

/// Linear graph support: x = [0,1], v=0 row at y=0, v=1 row at y=side.
fn graph(side: f64) -> Surface {
    let q = [0., 1.];
    let h = [1., 1.];
    let mut rows = Vec::new();
    for i in 0..2 {
        rows.push(vec![p([q[i], 0., 0.]), p([q[i] - h[i] * 0., side, 0.])]);
    }
    // rows are (u, v): u = [row][v?]. Control grid is [u][v].
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., side, 0.]],
            vec![vec![1., 0., 0.], vec![1., side, 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn width() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5, 0., 0.], vec![0.5, 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn check_patch(patch: &Patch) {
    assert_eq!(patch.sources().len(), 2);
    for source in patch.sources() {
        source.validate().unwrap();
    }
    patch.width().validate().unwrap();
    assert!(!patch.coefficients().is_empty());
    assert!(!patch.profile_coefficients().is_empty());
    let mut budget = Budget::new(1_000_000).unwrap();
    let (surface, error) = patch.preview(&mut budget).unwrap();
    surface.validate().unwrap();
    assert!(error.is_finite() && error >= 0.);
    let _ = patch.contact_jets();
}

#[test]
fn graph_transition_builders_publish_valid_patches() {
    let left = graph(-1.);
    let right = graph(1.);
    for built in [
        build(
            [&left, &right],
            &width(),
            &mut Budget::new(1_000_000).unwrap(),
        ),
        build_quadratic_core_g2(
            [&left, &right],
            &width(),
            &mut Budget::new(1_000_000).unwrap(),
        ),
        build_convex_g2(
            [&left, &right],
            &width(),
            &mut Budget::new(1_000_000).unwrap(),
        ),
    ] {
        let patch = built.unwrap();
        check_patch(&patch);
    }
    // Boundary data is exported independently of the patch preview.
    let patch = build(
        [&left, &right],
        &width(),
        &mut Budget::new(1_000_000).unwrap(),
    )
    .unwrap();
    let mut budget = Budget::new(1_000_000).unwrap();
    let boundary = patch
        .boundary_definition(nurbs_core::surface_join::Boundary::UMin, &mut budget)
        .unwrap();
    assert!(!boundary.points.is_empty());
    // Mismatched supports (same side) are refused.
    let both_left = graph(-1.);
    assert!(
        build(
            [&left, &both_left],
            &width(),
            &mut Budget::new(1_000_000).unwrap()
        )
        .is_err()
    );
    // Non-positive width controls are refused.
    let bad_width = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(
        build(
            [&left, &right],
            &bad_width,
            &mut Budget::new(1_000_000).unwrap()
        )
        .is_err()
    );
}
