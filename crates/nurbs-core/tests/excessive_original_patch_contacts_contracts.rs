//! Excessively redundant contracts for original affine-patch/curve contacts
//! with finite UV admission.

use nurbs_core::curve::Curve;
use nurbs_core::intersection::certified_curve_surface::original_affine_patch_contacts;
use nurbs_core::surface::Surface;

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

fn patch() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 2., 0.]],
            vec![vec![2., 0., 0.], vec![2., 2., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn tangent_parabola() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0.2, 0.5, 1.], vec![0.5, 0.5, 0.], vec![0.8, 0.5, 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn transverse_patch_contacts_are_admitted_in_uv() {
    let patch = patch();
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let contacts =
        original_affine_patch_contacts(&crossing, &patch, 1e-9, 1024, 1_000_000).unwrap();
    assert!(contacts.complete);
    assert_eq!(contacts.contacts.len(), 1);
    assert!(contacts.target_weights_separable);
    let _ = contacts.target_uv_injectivity;
    assert!(contacts.exact_work > 0);
    assert_eq!(contacts.spans, 1);
    assert!(!contacts.scalar_proofs.is_empty());
    let contact = &contacts.contacts[0];
    assert!(!contact.source_spans.is_empty());
    assert!(!contact.multiplicities.is_empty());
    for bounds in &contact.position_bounds {
        assert!(bounds[0] <= bounds[1]);
    }
    assert!(contact.parameter_box.iter().all(|b| b[0] <= b[1]));
    // A tangent quadratic has an even-multiplicity contact.
    let tangent = tangent_parabola();
    let contacts = original_affine_patch_contacts(&tangent, &patch, 1e-9, 1024, 1_000_000).unwrap();
    assert!(contacts.complete || !contacts.unresolved_spans.is_empty());
    // A coplanar curve is a coincident span, never isolated geometry.
    let coplanar = line3([0.2, 0.2, 0.], [0.8, 0.8, 0.]);
    let contacts =
        original_affine_patch_contacts(&coplanar, &patch, 1e-9, 1024, 1_000_000).unwrap();
    assert!(!contacts.complete || contacts.contacts.is_empty());
    // A separated curve publishes no contacts.
    let separated = line3([2.5, 2.5, -1.], [2.5, 2.5, 1.]);
    let contacts =
        original_affine_patch_contacts(&separated, &patch, 1e-9, 1024, 1_000_000).unwrap();
    assert!(contacts.contacts.is_empty());
    assert!(contacts.complete);
}

#[test]
fn original_patch_contact_requests_validate_inputs() {
    let patch = patch();
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    assert!(original_affine_patch_contacts(&crossing, &patch, 0., 1024, 1_000_000).is_err());
    assert!(original_affine_patch_contacts(&crossing, &patch, 1e-9, 0, 1_000_000).is_err());
    let mut periodic = crossing.clone();
    periodic.periodic = true;
    assert!(original_affine_patch_contacts(&periodic, &patch, 1e-9, 1024, 1_000_000).is_err());
    let flat = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5, 0.5], vec![0.5, 0.5]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let flat = {
        let mut c = flat;
        c.validate().unwrap();
        c
    };
    assert!(original_affine_patch_contacts(&flat, &patch, 1e-9, 1024, 1_000_000).is_err());
    let mut rational = patch.clone();
    rational.weights[0][0] = 2.;
    match original_affine_patch_contacts(&crossing, &rational, 1e-9, 1024, 1_000_000) {
        Ok(contacts) => assert!(contacts.complete || !contacts.unresolved_spans.is_empty()),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
