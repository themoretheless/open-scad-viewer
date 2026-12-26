//! Convex hulls of faces, from the trim curves where the face is plane.
use crate::{Model, Result};
use nurbs_core::interval_eval::Interval;

/// Points whose convex hull holds the face, for a plane those of its trim curves.
pub(super) struct Hull {
    pub points: Vec<[Interval; 3]>,
    pub plane: Option<Plane>,
}
pub(super) struct Plane {
    origin: [f64; 3],
    axes: [[f64; 3]; 2],
    knots: [[f64; 2]; 2],
    /// Middle of the trim curve controls.
    middle: [f64; 2],
}
/// Larger control nets are replaced by their bounding box.
const HULL_CONTROLS: usize = 256;

pub(super) fn hull(m: &Model, face: &crate::Face, bounds: &[[f64; 2]], tolerance_uv: f64) -> Result<Hull> {
    let s = &face.surface;
    let single = |knots: &[f64]| knots.len() == 4 && knots[0] == knots[1] && knots[2] == knots[3];
    let controls = s.control_points.iter().flatten();
    if s.degree_u != 1
        || s.degree_v != 1
        || !single(&s.knots_u)
        || !single(&s.knots_v)
        || s.periodic_u
        || s.periodic_v
        || s.weights.iter().flatten().any(|&w| w != s.weights[0][0])
    {
        let points = if controls.clone().count() <= HULL_CONTROLS {
            controls.map(|p| std::array::from_fn(|k| Interval::point(p[k]))).collect()
        } else {
            (0..8)
                .map(|c| std::array::from_fn(|k| Interval::point(bounds[k][c >> k & 1])))
                .collect()
        };
        return Ok(Hull { points, plane: None });
    }
    // S = P + u U + v V + uv D with u and v in [0, 1]. Every filled region lies in the
    // hull of its boundary controls, widened by the join tolerance; D is zero up to rounding
    // for a plane and widens every point otherwise.
    let p = &s.control_points;
    let point = |i: usize, j: usize, k: usize| Interval::point(p[i][j][k]);
    let knots = [[s.knots_u[1], s.knots_u[2]], [s.knots_v[1], s.knots_v[2]]];
    let mut axes = [[Interval::point(0.); 3]; 2];
    let mut twist = [Interval::point(0.); 3];
    for k in 0..3 {
        axes[0][k] = point(1, 0, k).sub(point(0, 0, k))?;
        axes[1][k] = point(0, 1, k).sub(point(0, 0, k))?;
        let d = point(1, 1, k).sub(point(0, 1, k))?.sub(axes[0][k])?;
        twist[k] = Interval::new(d.lo.min(0.), d.hi.max(0.))?;
    }
    let mut points = Vec::new();
    let mut middle = [0.; 2];
    for &wire in std::iter::once(&face.outer).chain(&face.holes) {
        for coedge in &m.loops[wire].coedges {
            for curve in crate::face_domain::active_coedge_pcurves(s, coedge)? {
                for c in &curve.control_points {
                    let mut at = [Interval::point(0.); 2];
                    for axis in 0..2 {
                        let [first, last] = knots[axis].map(Interval::point);
                        at[axis] = Interval::new(
                            (c[axis] - tolerance_uv).next_down(),
                            (c[axis] + tolerance_uv).next_up(),
                        )?
                        .sub(first)?
                        .div(last.sub(first)?)?;
                        middle[axis] += c[axis];
                    }
                    let mut x = [Interval::point(0.); 3];
                    for k in 0..3 {
                        x[k] = point(0, 0, k)
                            .add(axes[0][k].mul(at[0])?)?
                            .add(axes[1][k].mul(at[1])?)?
                            .add(twist[k])?;
                    }
                    points.push(x);
                }
            }
        }
    }
    let count = points.len() as f64;
    Ok(Hull {
        points,
        plane: Some(Plane {
            origin: std::array::from_fn(|k| p[0][0][k]),
            axes: [
                std::array::from_fn(|k| p[1][0][k] - p[0][0][k]),
                std::array::from_fn(|k| p[0][1][k] - p[0][0][k]),
            ],
            knots,
            middle: middle.map(|x| x / count),
        }),
    })
}
impl Plane {
    /// Parameters of a point of the plane, moved by `inward` towards the middle of the face.
    pub fn parameters(&self, point: [f64; 3], inward: f64) -> [f64; 2] {
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let [u, v] = self.axes;
        let d = std::array::from_fn(|k| point[k] - self.origin[k]);
        let (uu, uv, vv, du, dv) = (dot(u, u), dot(u, v), dot(v, v), dot(d, u), dot(d, v));
        let det = uu * vv - uv * uv;
        let local = [(du * vv - dv * uv) / det, (dv * uu - du * uv) / det];
        std::array::from_fn(|axis| {
            let [first, last] = self.knots[axis];
            let x = first + local[axis].clamp(0., 1.) * (last - first);
            x + (self.middle[axis] - x) * inward
        })
    }
}
