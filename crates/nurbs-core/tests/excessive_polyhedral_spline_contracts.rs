//! Excessively redundant contracts for retained polyhedral spline geometry and
//! boundary reconciliation.

use nurbs_core::editing::polyhedral_spline::{
    Boundary, Continuity, PolyhedralSpline, from_uniform_patch, reconcile,
};

fn grid(offset: f64) -> Vec<Vec<[f64; 3]>> {
    (0..4)
        .map(|i| (0..4).map(|j| [i as f64 + offset, j as f64, 0.]).collect())
        .collect()
}

#[test]
fn regular_cages_retain_spline_geometry() {
    let spline = PolyhedralSpline::from_regular_grid(grid(0.)).unwrap();
    spline.surface().validate().unwrap();
    assert_eq!(spline.control_point(0, 0), Some([0., 0., 0.]));
    assert_eq!(spline.control_point(9, 9), None);
    let edited = spline.with_control_point(1, 1, [1., 1., 0.5]).unwrap();
    assert_eq!(edited.control_point(1, 1), Some([1., 1., 0.5]));
    edited.surface().validate().unwrap();
    assert!(spline.with_control_point(9, 9, [0., 0., 0.]).is_err());
    // Exact rational Bezier decomposition of the retained definition.
    let patches = spline.patches().unwrap();
    assert!(!patches.is_empty());
    for patch in &patches {
        patch.validate().unwrap();
    }
    // A uniform (non-clamped) Catmull-Clark patch keeps its authored basis.
    let controls: [[[f64; 3]; 4]; 4] =
        std::array::from_fn(|i| std::array::from_fn(|j| [i as f64, j as f64, 0.]));
    let uniform = from_uniform_patch(controls).unwrap();
    uniform.validate().unwrap();
    assert_eq!(uniform.degree_u, 3);
    assert_eq!(uniform.degree_v, 3);
    assert_eq!(uniform.knots_u[0], -3.);
    // Validation contracts.
    assert!(PolyhedralSpline::from_regular_grid(grid(0.)[..3].to_vec()).is_err());
    let rag = vec![vec![[0., 0., 0.]; 3]; 4];
    assert!(PolyhedralSpline::from_regular_grid(rag).is_err());
}

#[test]
fn boundary_reconciliation_publishes_matching_seams() {
    let first = PolyhedralSpline::from_regular_grid(grid(0.)).unwrap();
    let second = PolyhedralSpline::from_regular_grid(grid(3.)).unwrap();
    for continuity in [Continuity::G0, Continuity::ParametricC1] {
        let reconciled = reconcile(
            &first,
            Boundary::UMax,
            &second,
            Boundary::UMin,
            false,
            continuity,
        )
        .unwrap();
        reconciled.first.surface().validate().unwrap();
        reconciled.second.surface().validate().unwrap();
        assert!(reconciled.max_control_displacement >= 0.);
        assert_eq!(reconciled.regularity_certified, false);
        // Shared boundary controls are identical after reconciliation.
        for j in 0..4 {
            assert_eq!(
                reconciled.first.control_point(3, j),
                reconciled.second.control_point(0, j)
            );
        }
    }
    // Reversed orientation still matches the boundary controls pointwise.
    let reconciled = reconcile(
        &first,
        Boundary::UMax,
        &second,
        Boundary::UMin,
        true,
        Continuity::G0,
    )
    .unwrap();
    for j in 0..4 {
        assert_eq!(
            reconciled.first.control_point(3, j),
            reconciled.second.control_point(0, 3 - j)
        );
    }
    // Mismatched boundary control counts are typed errors.
    let wide = PolyhedralSpline::from_regular_grid(
        (0..5)
            .map(|i| (0..5).map(|j| [i as f64, j as f64, 0.]).collect())
            .collect(),
    )
    .unwrap();
    assert!(
        reconcile(
            &first,
            Boundary::VMax,
            &wide,
            Boundary::UMax,
            false,
            Continuity::G0
        )
        .is_err()
    );
}
