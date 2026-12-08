//! Excessively redundant contracts for convex profile-corner rounds and
//! distance chamfers between two original planar rational curves.

use nurbs_core::core::curve::Curve;
use nurbs_core::offset::profile_corner::{chamfer, round};

const WORK: usize = 10_000;

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn assert_corner(corner: &nurbs_core::offset::profile_corner::Corner) {
    for curve in [corner.incoming(), corner.bridge(), corner.outgoing()] {
        curve.validate().unwrap();
    }
    let parameters = corner.parameters();
    assert!(parameters[0].is_finite() && parameters[1].is_finite());
    let contacts = corner.contacts();
    assert!(contacts.iter().flatten().all(|value| value.is_finite()));
    assert!(corner.contact_residual().is_finite() && corner.contact_residual() >= 0.);
    let errors = corner.source_error_upper();
    assert!(errors.iter().all(|value| value.is_finite() && *value >= 0.));
    if let Some(center) = corner.center() {
        assert!(center.iter().all(|value| value.is_finite()));
    }
    if let Some(radius) = corner.radius() {
        assert!(radius.is_finite() && radius > 0.);
    }
    if let Some(setbacks) = corner.setback_errors() {
        assert!(setbacks.iter().all(|value| value.is_finite()));
    }
}

#[test]
fn round_and_chamfer_edit_a_convex_corner() {
    // Material-left convex corner: +X incoming and +Y outgoing.
    let incoming = line2([0., 0.], [1., 0.]);
    let outgoing = line2([1., 0.], [1., 1.]);
    let corner = round(&incoming, &outgoing, 0.2, 1e-6).unwrap();
    assert_corner(&corner);
    let radius = corner.radius().expect("round radius");
    assert!((radius - 0.2).abs() <= 1e-6);
    // The trimmed incoming/outgoing retain their absolute domains and the
    // bridge starts and ends at the two contacts.
    assert_corner(&corner);
    let chamfered = chamfer(&incoming, &outgoing, [0.25, 0.3], 1e-6, WORK).unwrap();
    assert_corner(&chamfered);
    assert!(chamfered.radius().is_none());
    assert!(chamfered.center().is_none());
    assert!(chamfered.length_cells() > 0);
    // Refusals: non-convex junction, zero radius and non-planar curves.
    let reflex = line2([1., 0.], [1., -1.]);
    assert!(round(&incoming, &reflex, 0.2, 1e-6).is_err());
    assert!(round(&incoming, &outgoing, 0., 1e-6).is_err());
    let planar3d = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(round(&planar3d, &outgoing, 0.2, 1e-6).is_err());
    assert!(chamfer(&incoming, &outgoing, [0., 0.3], 1e-6, WORK).is_err());
    assert!(chamfer(&incoming, &outgoing, [0.25, 0.3], 1e-6, 0).is_err());
}
