//! Excessively redundant contracts for localized control-net displacement,
//! plane flattening, bridging chains/rows, surface mirroring and oriented
//! revolution sectors.
//!
//! The smooth-support edits are checked at their center (full displacement),
//! outside their support (zero) and at endpoints; sectors are checked against
//! their analytic radii and height laws.

use nurbs_core::core::curve::Curve;
use nurbs_core::practical_operations::{
    bridge_curve_chain_cubic, bridge_surface_row_ruled, flatten_surface_toward_plane,
    localized_curve_displacement, localized_surface_displacement, mirror_surface_about_plane,
    oriented_cone_frustum_sector, oriented_cylinder_sector,
};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate(x0: f64, x1: f64, z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([x0, 0., z]), p([x0, 1., z])],
            vec![p([x1, 0., z]), p([x1, 1., z])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn slope() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 2.]), p([1., 1., 2.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn localized_edits_hit_their_center_and_leave_the_support_outside() {
    // A quadratic has a center Greville control at the support center.
    let quadratic = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([0.5, 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    quadratic.validate().unwrap();
    let edited = localized_curve_displacement(&quadratic, 0.5, 0.3, &[0., 0., 1.]).unwrap();
    edited.validate().unwrap();
    assert!(
        (edited.control_points[1][2] - 1.).abs() <= 1e-9,
        "center control"
    );
    for index in [0, 2] {
        assert!(edited.control_points[index][2].abs() <= 1e-12);
    }
    // Midpoint blends the displaced center control with zero end controls.
    let center = edited.evaluate(0.5).unwrap().point;
    assert!((center[2] - 0.5).abs() <= 1e-9, "center {center:?}");
    // Surface displacement follows an elliptical smooth support.
    // A quadratic patch has a center Greville control at (0.5, 0.5).
    let surface =
        nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [0., 0., 0., 0., 0., 0.])
            .unwrap();
    let edited =
        localized_surface_displacement(&surface, [0.5, 0.5], [0.3, 0.3], [0., 0., 1.]).unwrap();
    edited.validate().unwrap();
    assert!((edited.control_points[1][1][2] - 1.).abs() <= 1e-9);
    for uv in [[0., 0.], [1., 1.], [0., 1.], [1., 0.], [0.5, 0.], [0., 0.5]] {
        let point = edited.evaluate(uv[0], uv[1]).unwrap().point;
        assert!(point[2].abs() <= 1e-12, "boundary {uv:?}: {point:?}");
    }
    assert!(edited.evaluate(0.5, 0.5).unwrap().point[2] > 0.1);
    // Refusals: centers outside the domain, non-positive radii.
    assert!(localized_curve_displacement(&quadratic, 1.5, 0.2, &[0., 0., 1.]).is_err());
    assert!(localized_curve_displacement(&quadratic, 0.5, 0., &[0., 0., 1.]).is_err());
    assert!(localized_surface_displacement(&surface, [0.5, 0.5], [0., 0.3], [0., 0., 1.]).is_err());
}

#[test]
fn flattening_bridging_and_mirroring_follow_the_authored_planes() {
    // Flatten the slope patch toward the plane z = 0 along its normal.
    let flat = flatten_surface_toward_plane(
        &slope(),
        [0.5, 0.5],
        [1., 1.],
        1.,
        [0., 0., 0.],
        [0., 0., 1.],
    )
    .unwrap();
    flat.validate().unwrap();
    for uv in [[0.5, 0.5], [1., 0.5], [0.25, 0.75]] {
        let original = slope().evaluate(uv[0], uv[1]).unwrap().point;
        let point = flat.evaluate(uv[0], uv[1]).unwrap().point;
        assert!(
            point[2].abs() <= original[2].abs() + 1e-12,
            "flattening must not increase the plane distance at {uv:?}"
        );
    }
    // The strength-1 edit reduces the maximum distance to the plane.
    let mut before = 0_f64;
    let mut after = 0_f64;
    for step in 0..=8 {
        let t = step as f64 / 8.;
        before = before.max(slope().evaluate(t, 0.5).unwrap().point[2].abs());
        after = after.max(flat.evaluate(t, 0.5).unwrap().point[2].abs());
    }
    assert!(
        after < before,
        "flattening reduced max distance: {after} < {before}"
    );
    // Strength zero leaves the source unchanged.
    let unchanged = flatten_surface_toward_plane(
        &slope(),
        [0.5, 0.5],
        [1., 1.],
        0.,
        [0., 0., 0.],
        [0., 0., 1.],
    )
    .unwrap();
    let point = unchanged.evaluate(1., 0.5).unwrap().point;
    assert!((point[2] - 2.).abs() <= 1e-12);
    // Bridging two curves inserts one cubic bridge between clones.
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([2., 0., 0.], [3., 0., 0.]);
    let bridged = bridge_curve_chain_cubic(&[first, second]).unwrap();
    assert_eq!(bridged.len(), 3);
    for curve in &bridged {
        curve.validate().unwrap();
    }
    let bridge = &bridged[1];
    assert_eq!(bridge.degree, 3);
    assert!(distance(&bridge.evaluate(0.).unwrap().point, &[1., 0., 0.]) <= 1e-12);
    assert!(distance(&bridge.evaluate(1.).unwrap().point, &[2., 0., 0.]) <= 1e-12);
    // Bridging two rows inserts one ruled surface.
    let row = bridge_surface_row_ruled(
        &[plate(0., 1., 0.), plate(2., 3., 1.)],
        nurbs_core::surface::Axis::U,
    )
    .unwrap();
    assert_eq!(row.len(), 3);
    for surface in &row {
        surface.validate().unwrap();
    }
    row[1].validate().unwrap();
    // Mirroring about z = 0 flips the Z control coordinate sign.
    let mirrored =
        mirror_surface_about_plane(&plate(0., 1., 0.5), [0., 0., 0.], [0., 0., 1.]).unwrap();
    mirrored.validate().unwrap();
    let point = mirrored.evaluate(0.5, 0.5).unwrap().point;
    assert!((point[2] + 0.5).abs() <= 1e-12, "{point:?}");
}

#[test]
fn oriented_sectors_keep_their_radial_laws() {
    let cylinder = oriented_cylinder_sector([0., 0., 0.], [0., 0., 1.], 2., 3., 0., 90.).unwrap();
    cylinder.validate().unwrap();
    for (u, v) in [(0.5, 0.), (0.5, 1.), (0.25, 0.5)] {
        let point = cylinder.evaluate(u, v).unwrap().point;
        let radius = (point[0] * point[0] + point[1] * point[1]).sqrt();
        assert!((radius - 2.).abs() <= 1e-9, "cylinder radius {radius}");
        assert!(point[2] >= -1e-12 && point[2] <= 3. + 1e-12);
    }
    let cone =
        oriented_cone_frustum_sector([0., 0., 0.], [0., 0., 1.], 2., 1., 3., 0., 90.).unwrap();
    cone.validate().unwrap();
    let bottom = cone.evaluate(0.5, 0.).unwrap().point;
    let top = cone.evaluate(0.5, 1.).unwrap().point;
    let bottom_radius = (bottom[0] * bottom[0] + bottom[1] * bottom[1]).sqrt();
    let top_radius = (top[0] * top[0] + top[1] * top[1]).sqrt();
    assert!(
        (bottom_radius - 2.).abs() <= 1e-9,
        "bottom radius {bottom_radius}"
    );
    assert!((top_radius - 1.).abs() <= 1e-9, "top radius {top_radius}");
    let middle = cone.evaluate(0.5, 0.5).unwrap().point;
    let middle_radius = (middle[0] * middle[0] + middle[1] * middle[1]).sqrt();
    assert!(
        (middle_radius - 1.5).abs() <= 1e-6,
        "middle radius {middle_radius}"
    );
    // Refusals: zero radius, zero height and zero sweep.
    assert!(oriented_cylinder_sector([0.; 3], [0., 0., 1.], 0., 3., 0., 90.).is_err());
    assert!(oriented_cylinder_sector([0.; 3], [0., 0., 1.], 2., 0., 0., 90.).is_err());
    assert!(oriented_cone_frustum_sector([0.; 3], [0., 0., 1.], 0., 0., 3., 0., 90.).is_err());
}
