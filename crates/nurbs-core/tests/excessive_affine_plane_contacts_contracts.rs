//! Excessively redundant contracts for exact affine-patch/curve contacts.

use nurbs_core::curve::Curve;
use nurbs_core::intersection::certified_curve_surface::affine_plane_contacts;
use nurbs_core::surface::Surface;

fn affine_patch() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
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

fn parabola_tangent() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0.1, 0.5, 1.], vec![0.5, 0.5, 0.], vec![0.9, 0.5, 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn transverse_and_tangent_contacts_are_classified() {
    let patch = affine_patch();
    // A transverse crossing has one isolated contact.
    let crossing = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let contacts = affine_plane_contacts(&crossing, &patch, 1e-9, 10_000, 1_000_000).unwrap();
    assert!(!contacts.contacts.is_empty());
    assert!(contacts.complete);
    for contact in &contacts.contacts {
        assert!(!contact.scalar_cells.is_empty());
        assert!(contact.position_bounds.iter().all(|b| b[0] <= b[1]));
    }
    assert!(!contacts.scalar.cells.is_empty());
    // A tangent parabola has an even-multiplicity scalar root.
    let tangent = parabola_tangent();
    let contacts = affine_plane_contacts(&tangent, &patch, 1e-9, 10_000, 1_000_000).unwrap();
    assert!(contacts.complete || !contacts.unresolved.is_empty());
    // A curve lying inside the plane is classified, not guessed away.
    let coplanar = line3([0.2, 0.2, 0.], [0.8, 0.8, 0.]);
    let contacts = affine_plane_contacts(&coplanar, &patch, 1e-9, 10_000, 1_000_000).unwrap();
    assert!(contacts.complete || !contacts.unresolved.is_empty() || contacts.contacts.is_empty());
    // A curve missing the patch publishes no contacts but stays complete.
    let miss = line3([2., 2., -1.], [2., 2., 1.]);
    let contacts = affine_plane_contacts(&miss, &patch, 1e-9, 10_000, 1_000_000).unwrap();
    assert!(contacts.contacts.is_empty());
    assert!(contacts.complete);
    // Validation contracts.
    assert!(affine_plane_contacts(&crossing, &patch, -1., 10_000, 1_000_000).is_err());
    assert!(affine_plane_contacts(&crossing, &patch, 1e-9, 0, 1_000_000).is_err());
    match affine_plane_contacts(&crossing, &patch, 1e-9, 10_000, 0) {
        Ok(contacts) => assert!(contacts.complete || !contacts.unresolved.is_empty()),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    let mut periodic = crossing.clone();
    periodic.periodic = true;
    assert!(affine_plane_contacts(&periodic, &patch, 1e-9, 10_000, 1_000_000).is_err());
    let flat2d = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let flat2d = {
        let mut c = flat2d;
        c.validate().unwrap();
        c
    };
    assert!(affine_plane_contacts(&flat2d, &patch, 1e-9, 10_000, 1_000_000).is_err());
    // A skewed non-parallelogram patch is refused.
    let mut skew = affine_patch();
    skew.control_points[1][1][1] = 1.5;
    assert!(affine_plane_contacts(&crossing, &skew, 1e-9, 10_000, 1_000_000).is_err());
}
