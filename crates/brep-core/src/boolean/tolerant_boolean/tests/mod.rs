//! Candidates of pairs outside the exact matrix.
use super::*;
use crate::{cuboid, cylinder, sphere, transform};

fn placed(model: Model, at: [f64; 3]) -> Model {
    transform::affine(
        &model,
        [
            [1., 0., 0., at[0]],
            [0., 1., 0., at[1]],
            [0., 0., 1., at[2]],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn rotated_x(model: Model, degrees: f64) -> Model {
    let (s, c) = degrees.to_radians().sin_cos();
    transform::affine(
        &model,
        [
            [1., 0., 0., 0.],
            [0., c, -s, 0.],
            [0., s, c, 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

#[test]
fn off_axis_sphere_through_a_cylinder_wall() {
    let c = cylinder(3., 10.).unwrap();
    let s = placed(sphere(2.).unwrap(), [2.5, 0.4, 5.]);
    for op in ["union", "difference", "intersection"] {
        let model = boolean(&c, &s, op).unwrap();
        model.validate().unwrap();
        assert!(model.tolerance_mm <= CEILING, "{op}");
        assert_eq!(model.bodies.len(), 1, "{op}");
    }
}

#[test]
fn crossing_cylinders() {
    let a = cylinder(2., 12.).unwrap();
    let b = placed(rotated_x(cylinder(1.2, 12.).unwrap(), 90.), [0.3, 6., 6.]);
    for op in ["union", "difference", "intersection"] {
        let model = boolean(&a, &b, op).unwrap();
        model.validate().unwrap();
        assert_eq!(model.bodies.len(), 1, "{op}");
    }
}

#[test]
fn box_corner_into_a_sphere_off_axis_is_not_needed_but_works() {
    let b = cuboid([-4., -4., -4.], [4., 4., 4.]).unwrap();
    let s = placed(sphere(3.).unwrap(), [3.1, 2.7, 2.9]);
    let model = boolean(&b, &s, "difference").unwrap();
    model.validate().unwrap();
}

#[test]
fn public_boolean_uses_qualified_retained_curves_for_the_off_axis_sphere() {
    let c = cylinder(3., 10.).unwrap();
    let s = placed(sphere(2.).unwrap(), [2.5, 0.4, 5.]);
    let retained = crate::boolean(&c, &s, "difference").unwrap();
    assert!(retained.tolerance_mm <= 1e-6);
    assert_eq!(retained.bodies.len(), 1);
    assert!(retained.shells.iter().all(|shell| shell.closed));
    retained.validate_continuous(4096).unwrap();
    let candidate = boolean(&c, &s, "difference").unwrap();
    assert!(candidate.tolerance_mm <= CEILING);
    // Exact pairs stay exact: the axial sphere keeps the kernel tolerance.
    let axial = placed(sphere(4.).unwrap(), [0., 0., 5.]);
    let exact = crate::boolean(&c, &axial, "difference").unwrap();
    assert!(exact.tolerance_mm <= 1e-6);
    // The retained network assembles both differences for XOR. Neither
    // body may weld its rim to the other and create a four-use edge.
    let xor = crate::boolean(&c, &s, "xor").unwrap();
    assert_eq!(xor.bodies.len(), 2);
    assert!(xor.shells.iter().all(|shell| shell.closed));
    assert!(xor.tolerance_mm <= 1e-6);
    xor.validate_continuous(4096).unwrap();
    // Hard errors are not masked by the fallback.
    let err = crate::boolean(&c, &s, "unsupported").unwrap_err();
    assert_eq!(err.code, "BREP_INVALID_OPERATION");
}

#[test]
fn torus_through_a_box_corner_region() {
    let b = cuboid([0., 0., 0.], [10., 10., 10.]).unwrap();
    let t = placed(crate::torus(4., 1.).unwrap(), [0.3, 0.7, 0.4]);
    for op in ["union", "difference", "intersection"] {
        let model = boolean(&b, &t, op).unwrap();
        model.validate().unwrap();
        assert!(model.tolerance_mm <= CEILING, "{op}");
    }
    // The public route uses the original seam graph without numerical SSI.
    let seam = crate::torus(4., 1.).unwrap();
    let exact = crate::boolean(&b, &seam, "union").unwrap();
    assert_eq!(exact.tolerance_mm, b.tolerance_mm);
    exact.validate_continuous(100_000).unwrap();
    assert!(exact.shells.iter().all(|shell| shell.closed));
}

#[test]
fn disjoint_pairs_resolve_by_empty_algebra() {
    let c = cylinder(3., 10.).unwrap();
    let s = placed(sphere(2.).unwrap(), [20., 0., 5.]);
    assert_eq!(boolean(&c, &s, "union").unwrap().bodies.len(), 2);
    assert!(boolean(&c, &s, "intersection").unwrap().is_empty());

    let torus = crate::torus(4., 1.).unwrap();
    let central_box = cuboid([-1., -1., -1.], [1., 1., 1.]).unwrap();
    assert_eq!(
        boolean(&torus, &central_box, "union").unwrap().bodies.len(),
        2
    );
    assert!(
        boolean(&torus, &central_box, "intersection")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        crate::boolean(&torus, &central_box, "union")
            .unwrap()
            .bodies
            .len(),
        2
    );
    assert!(
        crate::boolean(&torus, &central_box, "intersection")
            .unwrap()
            .is_empty()
    );
}

#[cfg(feature = "codec")]
#[test]
fn independent_nurbs_candidate_has_continuous_boundary_evidence() {
    let c = cylinder(3., 10.).unwrap();
    let s = placed(sphere(2.).unwrap(), [2.5, 0.4, 5.]);
    let r = nurbs_boolean_continuous_candidate(&c, &s, "difference", 1e-3, 200000).unwrap();
    assert!(
        r.model().faces.len() > c.faces.len(),
        "the crossing must author new retained faces"
    );
    assert_eq!(r.model().tolerance_mm, 1e-3);
    assert_eq!(r.evidence().scope, EvidenceScope::BoundaryAgreementOnly);
    assert!(r.evidence().uses.iter().all(|n| *n > 0));
    verify_nurbs_boolean_boundary_candidate(&c, &s, r.model(), "difference", r.evidence()).unwrap();
    let mut forged = r.evidence().clone();
    forged.cells[2] += 1;
    assert!(
        verify_nurbs_boolean_boundary_candidate(&c, &s, r.model(), "difference", &forged).is_err()
    );
    assert!(
        verify_nurbs_boolean_boundary_candidate(&c, &s, r.model(), "union", r.evidence()).is_err()
    );
    let mut tiny = r.evidence().clone();
    tiny.max_cells_per_model = 1;
    assert_eq!(
        verify_nurbs_boolean_boundary_candidate(&c, &s, r.model(), "difference", &tiny)
            .unwrap_err()
            .code,
        "BREP_NURBS_BOUNDARY_UNRESOLVED"
    );
    let mut changed = r.model().clone();
    changed.faces[0].surface.control_points[0][0][0] += 0.25;
    assert!(
        verify_nurbs_boolean_boundary_candidate(&c, &s, &changed, "difference", r.evidence())
            .is_err()
    );
}

#[cfg(feature = "codec")]
#[test]
fn independent_nurbs_candidate_rejects_unproved_requested_tolerance() {
    let c = cylinder(3., 10.).unwrap();
    let s = placed(sphere(2.).unwrap(), [2.5, 0.4, 5.]);
    assert_eq!(
        nurbs_boolean_continuous_candidate(&c, &s, "difference", f64::NAN, 1)
            .unwrap_err()
            .code,
        "BREP_NURBS_BOUNDARY_TOLERANCE"
    );
    assert_eq!(
        nurbs_boolean_continuous_candidate(&c, &s, "difference", 1e-3, 0)
            .unwrap_err()
            .code,
        "BREP_NURBS_BOUNDARY_BUDGET"
    );
}

#[cfg(feature = "codec")]
#[test]
fn independent_affine_nurbs_carriers_need_no_common_quadratic_chart() {
    let c = transform::affine(
        &cylinder(3., 10.).unwrap(),
        [
            [1., 0.15, 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let s = transform::affine(
        &sphere(2.).unwrap(),
        [
            [1., 0., 0., 2.5],
            [0., 0.8, 0., 0.4],
            [0., 0., 1.2, 5.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    assert!(
        crate::minkowski3d::curved::try_common_quadratic_boolean(&c, &s, "difference")
            .unwrap()
            .is_none()
    );
    let r = nurbs_boolean_continuous_candidate(&c, &s, "difference", 1e-3, 200000).unwrap();
    assert!(!r.model().bodies.is_empty());
    assert!(
        r.model().faces.len() > c.faces.len(),
        "the independent crossing must author new retained faces"
    );
    assert_eq!(r.evidence().scope, EvidenceScope::BoundaryAgreementOnly);
    verify_nurbs_boolean_boundary_candidate(&c, &s, r.model(), "difference", r.evidence()).unwrap();
}

#[test]
fn faces_beside_and_on_each_other_stay_what_they_are() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    let gap = 2. * a.tolerance_mm;
    let b = cuboid([1. + gap, 0., 0.], [2., 1., 1.]).unwrap();
    let near = boolean(&a, &b, "difference").unwrap();
    assert_eq!(near.vertices, a.vertices);
    assert_eq!(boolean(&a, &b, "union").unwrap().bodies.len(), 2);
    assert_eq!(boolean(&a, &a, "union").unwrap().faces.len(), 6);
    assert_eq!(crate::boolean(&a, &a, "union").unwrap().faces.len(), 6);
}

#[test]
fn operands_that_cannot_accept_a_traced_result_go_the_other_way() {
    // The public Boolean lets a result reach ten times the operand tolerance.
    // At the default 1e-7 mm that is below the floor of every traced result;
    // edges followed on the surfaces themselves keep within it.
    let a = cuboid([0.; 3], [10.; 3]).unwrap();
    let b = transform::affine(
        &crate::analytic::torus(4., 1.).unwrap(),
        [
            [1., 0., 0., 0.3],
            [0., 1., 0., 0.7],
            [0., 0., 1., 0.4],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let volume = |m: &Model| {
        let found = crate::analysis::mass_properties(m, 1e-6, 20_000_000).unwrap();
        found.signed_volume_mm3
    };
    let [all, common] = ["union", "intersection"].map(|op| {
        let out = crate::operations::boolean(&a, &b, op).unwrap();
        assert!(out.tolerance_mm <= 1.000_001e-6, "{}", out.tolerance_mm);
        volume(&out)
    });
    let sum = volume(&a) + volume(&b);
    assert!((all + common - sum).abs() < 1e-4, "{all} + {common} is not {sum}");
}
