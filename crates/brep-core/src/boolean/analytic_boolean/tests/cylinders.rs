use super::*;
use std::f64::consts::PI;

fn tilt(m: &Model) -> Model {
    crate::transform::affine(
        m,
        [
            [0.48, -0.64, 0.6, 17.],
            [0.8, 0.6, 0., -2.],
            [-0.36, 0.48, 0.8, 19.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn spin(m: &Model) -> Model {
    crate::transform::affine(
        m,
        [
            [0.6, -0.8, 0., 0.],
            [0.8, 0.6, 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn checked(a: &Model, b: &Model, op: &str, expected: f64) -> (Model, BooleanCertificate) {
    let (result, cert) = analytic_boolean(a, b, op).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(cert.all_complete() && cert.no_prism_authorship);
    result.validate().unwrap();
    assert_eq!(result.bodies.len(), cert.body_count);
    if expected == 0. {
        assert!(result.faces.is_empty());
    } else {
        assert!(result.shells.iter().all(|s| s.closed));
        let mass = crate::analysis::mass_properties(&result, 1e-6, 2_000_000).unwrap();
        assert!(
            (mass.signed_volume_mm3 - expected).abs() < 1e-5,
            "{op}: {} expected {expected}",
            mass.signed_volume_mm3
        );
    }
    (result, cert)
}

#[test]
fn independent_seams_tilted_axes_and_shifted_cap_planes() {
    let a = tilt(&cylinder(2., 4.).unwrap());
    let b = tilt(&shifted(&spin(&cylinder(2., 4.).unwrap()), [3., 0., 1.]));
    let common = (8. * 0.75_f64.acos() - 1.5 * 7_f64.sqrt()) * 3.;
    for (op, volume) in [
        ("intersection", common),
        ("union", 32. * PI - common),
        ("difference", 16. * PI - common),
    ] {
        let (_, cert) = checked(&a, &b, op, volume);
        assert_eq!(cert.intersection_coverages.len(), 5);
        assert_eq!(
            cert.classification
                .cells
                .iter()
                .map(|c| c.2)
                .collect::<Vec<_>>(),
            [CellLabel::Outside, CellLabel::Inside, CellLabel::Outside]
        );
        let [lo, hi] = [0, 1].map(|i| cert.classification.events[i].parameter);
        assert!((hi - lo - 0.75_f64.acos() / PI).abs() < 1e-12);
    }
    checked(&b, &a, "difference", 16. * PI - common);
}

#[test]
fn through_blind_and_submerged_cuts_have_distinct_shells_and_cap_loops() {
    let a = cylinder(4., 6.).unwrap();
    for (bottom, height, removed, holes, shells) in [
        (0., 6., 6., 2, 1),
        (-1., 8., 6., 2, 1),
        (2., 4., 4., 1, 1),
        (0., 3., 3., 1, 1),
        (2., 2., 2., 0, 2),
    ] {
        let b = shifted(&cylinder(1., height).unwrap(), [1.25, -0.5, bottom]);
        let (body, _) = checked(&a, &b, "difference", (96. - removed) * PI);
        assert_eq!(body.bodies.len(), 1);
        assert_eq!(body.shells.len(), shells);
        assert_eq!(body.bodies[0].inner_shells.len(), shells - 1);
        assert_eq!(
            body.faces.iter().map(|f| f.holes.len()).sum::<usize>(),
            holes
        );
    }
}

#[test]
fn reversed_axis_and_coincident_walls_have_regularized_cap_algebra() {
    let a = cylinder(2., 6.).unwrap();
    let b = crate::transform::affine(
        &cylinder(2., 2.).unwrap(),
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., -1., 4.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    checked(&a, &b, "union", 24. * PI);
    checked(&a, &b, "intersection", 8. * PI);
    for op in ["difference", "xor"] {
        let (body, _) = checked(&a, &b, op, 16. * PI);
        assert_eq!(body.bodies.len(), 2);
    }
    checked(&b, &a, "difference", 0.);
}

#[test]
fn end_contact_has_no_common_volume_and_axial_separation_is_not_containment() {
    let a = tilt(&cylinder(3., 2.).unwrap());
    let b = |z| tilt(&shifted(&cylinder(1., 2.).unwrap(), [0.5, 0., z]));
    checked(&a, &b(2.), "intersection", 0.);
    let (fused, _) = checked(&a, &b(2.), "union", 20. * PI);
    assert_eq!(fused.bodies.len(), 1);
    checked(&a, &b(2.2), "intersection", 0.);
    checked(&a, &b(2.2), "difference", 18. * PI);
}

#[test]
fn skew_shear_and_unresolved_cap_planes_cannot_authorize_circular_imprints() {
    let a = cylinder(2., 4.).unwrap();
    let bad = crate::transform::affine(
        &a,
        [
            [1., 0.2, 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let skew = shifted(&tilt(&a), [-17., 2., -19.]);
    for b in [
        bad,
        skew,
        shifted(&a, [1., 0., 1e-10]),
        shifted(&a, [1e-10, 0., 0.]),
    ] {
        assert!(analytic_boolean(&a, &b, "union").is_err());
    }
}
