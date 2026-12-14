//! Exact dyadic polynomial warp of original box vertices, edges and faces.
//! Test geometry is authored independently of the SS and material algorithms.
use brep_core::Model;
pub fn bowl() -> Model {
    warped_box(1.)
}

/// Box whose top face is the same paraboloid with its axis moved to `center`.
/// The zero contour of that face is the circle of radius 0.3125 about `center`,
/// and the box footprint stays the unit square, so a stock face with that
/// footprint meets the side faces only along its own boundary.
pub fn bowl_at(center: [f64; 2]) -> Model {
    warped_at(1., center, 1.)
}

/// Same paraboloid with its zero contour shrunk to radius 0.3125 * `scale`, so a smaller
/// concentric contour of the carrier's unit cell rides it exactly.
pub fn bowl_at_scale(center: [f64; 2], scale: f64) -> Model {
    warped_at(1., center, scale)
}

pub fn above_bowl() -> Model {
    brep_core::transform::affine(
        &warped_box(-1.),
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., -1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn warped_box(sign: f64) -> Model {
    warped_at(sign, [0.5, 0.5], 1.)
}

fn warped_at(sign: f64, center: [f64; 2], scale: f64) -> Model {
    let radius = 0.3125 * scale;
    let mut model = brep_core::cuboid([0., 0., -1.], [1., 1., 0.]).unwrap();
    let shift = |x: f64, y: f64| {
        sign * ((x - center[0]) * (x - center[0])
            + (y - center[1]) * (y - center[1])
            - radius.powi(2))
    };
    for v in &mut model.vertices {
        v.point[2] += shift(v.point[0], v.point[1]);
    }
    for edge in &mut model.edges {
        let p = edge.curve.control_points[0].clone();
        let q = edge.curve.control_points[1].clone();
        let mut start = p.clone();
        start[2] += shift(p[0], p[1]);
        let mut end = q.clone();
        end[2] += shift(q[0], q[1]);
        let mut mid = (0..3)
            .map(|k| start[k] * 0.5 + end[k] * 0.5)
            .collect::<Vec<_>>();
        mid[2] -= sign * ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)) * 0.5;
        edge.curve = nurbs_core::curve::Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![start, mid, end],
            weights: vec![1.; 3],
            periodic: false,
        };
    }
    for face in &mut model.faces {
        let old = &face.surface;
        let o = &old.control_points[0][0];
        let u: [f64; 3] = std::array::from_fn(|k| old.control_points[1][0][k] - o[k]);
        let v: [f64; 3] = std::array::from_fn(|k| old.control_points[0][1][k] - o[k]);
        let points = (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        let s = i as f64 * 0.5;
                        let t = j as f64 * 0.5;
                        let square = |k: usize| {
                            o[k] * o[k]
                                + 2. * o[k] * (u[k] * s + v[k] * t)
                                + u[k] * u[k] * if i == 2 { 1. } else { 0. }
                                + v[k] * v[k] * if j == 2 { 1. } else { 0. }
                                + 2. * u[k] * v[k] * s * t
                        };
                        let mut p = (0..3)
                            .map(|k| o[k] + u[k] * s + v[k] * t)
                            .collect::<Vec<_>>();
                        p[2] += sign
                            * (square(0)
                                + square(1)
                                - 2. * center[0] * p[0]
                                - 2. * center[1] * p[1]
                                + center[0] * center[0]
                                + center[1] * center[1]
                                - radius.powi(2));
                        p
                    })
                    .collect()
            })
            .collect();
        face.surface = nurbs_core::surface::Surface {
            degree_u: 2,
            degree_v: 2,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: points,
            weights: vec![vec![1.; 3]; 3],
            periodic_u: false,
            periodic_v: false,
        };
    }
    model.rebuild_topology_ids();
    model.validate().unwrap();
    model
}
