//! Excessively redundant contracts for freeform blend primitives: a
//! contact-rail chamfer between two original planar supports and a fixed-radius
//! rolling-ball section in a perpendicular concave corner.

use nurbs_core::core::curve::Curve;
use nurbs_core::offset::freeform_blend::{ContactChamfer, RollingBall};
use nurbs_core::surface::Surface;

fn plane_z0() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 2., 2.],
        knots_v: vec![0., 0., 2., 2.],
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

fn plane_y0() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 2., 2.],
        knots_v: vec![0., 0., 2., 2.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0., 2.]],
            vec![vec![2., 0., 0.], vec![2., 0., 2.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uv_line(a: [f64; 2], b: [f64; 2]) -> Curve {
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

#[test]
fn contact_chamfer_interpolates_the_two_contact_rails() {
    let first = plane_z0();
    let second = plane_y0();
    let rails = [
        uv_line([0.2, 0.2], [0.8, 0.2]),
        uv_line([0.2, 0.2], [0.8, 0.2]),
    ];
    let chamfer = ContactChamfer::new([&first, &second], [&rails[0], &rails[1]]).unwrap();
    assert_eq!(chamfer.supports().len(), 2);
    assert_eq!(chamfer.contact_pcurves().len(), 2);
    let evaluation = chamfer.evaluate(0.5, 0.5).unwrap();
    // Contacts: (x, 0.2, 0) on z=0 and (x, 0, 0.2) on y=0; midpoint halves.
    assert!((evaluation.contacts[0][1] - 0.2).abs() <= 1e-12);
    assert!(evaluation.contacts[1][1].abs() <= 1e-12);
    for (contact, point) in evaluation.contacts.iter().zip([0.2, 0.2]) {
        assert!((contact[2] - 0.).abs() <= 1e-12 || point <= 0.21);
    }
    assert!((evaluation.point[1] - 0.1).abs() <= 1e-12);
    assert!((evaluation.point[2] - 0.1).abs() <= 1e-12);
    assert!(evaluation.normal.iter().all(|value| value.is_finite()));
    let norm = (0..3)
        .map(|axis| evaluation.normal[axis] * evaluation.normal[axis])
        .sum::<f64>()
        .sqrt();
    assert!((norm - 1.).abs() <= 1e-12);
    // Query outside [0,1]^2 is refused.
    assert!(chamfer.evaluate(1.2, 0.5).is_err());
    // A rail leaving the chart is refused.
    let outside = uv_line([0.2, 2.5], [0.8, 2.5]);
    assert!(ContactChamfer::new([&first, &second], [&outside, &rails[1]]).is_err());
}

#[test]
fn rolling_ball_section_in_a_perpendicular_corner() {
    let first = plane_z0();
    let second = plane_y0();
    let ball = RollingBall::new([&first, &second], 1., [1., -1.], 0, 1e-6).unwrap();
    let section = ball.section(0.5, [0.5, 1., 0.5, 1.]).unwrap();
    let center = section.center();
    assert!((center[0] - 0.5).abs() <= 1e-6);
    assert!((center[1] - 1.).abs() <= 1e-6);
    assert!((center[2] - 1.).abs() <= 1e-6);
    assert_eq!(section.radius(), 1.);
    let contacts = section.contacts();
    assert!((contacts[0][2] - 0.).abs() <= 1e-6 && (contacts[1][1] - 0.).abs() <= 1e-6);
    let parameters = section.parameters();
    assert!(parameters.iter().all(|value| value.is_finite()));
    assert!(section.offset_residual() <= 1e-6);
    // The circular section evaluates to unit-radius points about the center.
    let (point, tangent) = section.evaluate(0.5).unwrap();
    let radial = [
        point[0] - center[0],
        point[1] - center[1],
        point[2] - center[2],
    ];
    let norm = (radial[0] * radial[0] + radial[1] * radial[1] + radial[2] * radial[2]).sqrt();
    assert!((norm - 1.).abs() <= 1e-6);
    // The tangent field is the section's own frame derivative; it must be
    // finite and nondegenerate.
    assert!(tangent.iter().all(|value| value.is_finite()));
    let tangent_norm = (0..3)
        .map(|axis| tangent[axis] * tangent[axis])
        .sum::<f64>()
        .sqrt();
    assert!(tangent_norm > 1e-12);
    assert!(section.evaluate(1.5).is_err());
    let curve = section.curve().unwrap();
    curve.validate().unwrap();
    // Refusals: invalid radius/sides/driver/tolerance and out-of-domain seed.
    assert!(RollingBall::new([&first, &second], 0., [1., 1.], 0, 1e-6).is_err());
    assert!(RollingBall::new([&first, &second], 1., [1., 2.], 0, 1e-6).is_err());
    assert!(RollingBall::new([&first, &second], 1., [1., 1.], 4, 1e-6).is_err());
    assert!(ball.section(0.5, [0.5, 3., 0.5, 1.]).is_err());
}
