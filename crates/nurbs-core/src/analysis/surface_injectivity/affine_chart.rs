//! Finite affine charts with exact inverses on the original binary64 leaves.
//! Used by the NURBS intersection and B-rep finite cutting paths. Only the
//! final published geometric values are converted back to floating point.
use super::certify_affine_parameterization;
use crate::surface::Surface;
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};

type Point = [Q; 2];
type Vector = [Q; 3];

fn vector(p: &[f64]) -> Option<Vector> {
    Some([
        Q::from_float(p[0])?,
        Q::from_float(p[1])?,
        Q::from_float(p[2])?,
    ])
}

fn sub(a: &Vector, b: &Vector) -> Vector {
    std::array::from_fn(|i| &a[i] - &b[i])
}

fn dot(a: &Vector, b: &Vector) -> Q {
    (0..3).map(|i| &a[i] * &b[i]).sum()
}

fn cross(a: &Vector, b: &Vector) -> Vector {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}

/// An injective affine plane, parameterized on the source knot rectangle.
#[derive(Debug, Clone)]
pub struct ExactAffineChart {
    origin: Vector,
    u: Vector,
    v: Vector,
    normal: Vector,
    domain: [[Q; 2]; 2],
}

impl ExactAffineChart {
    /// Certify the whole net, including homogeneous denominators and knot spacing.
    pub fn new(surface: &Surface) -> Option<Self> {
        let chart = certify_affine_parameterization(surface)?;
        let points = &chart.control_points;
        let origin = vector(&points[0][0])?;
        let u = sub(&vector(&points[1][0])?, &origin);
        let v = sub(&vector(&points[0][1])?, &origin);
        let normal = cross(&u, &v);
        if normal.iter().all(Zero::is_zero) {
            return None;
        }
        let [u_range, v_range] = [&chart.knots_u, &chart.knots_v]
            .map(|knots| Some([Q::from_float(knots[1])?, Q::from_float(knots[2])?]));
        Some(Self {
            origin,
            u,
            v,
            normal,
            domain: [u_range?, v_range?],
        })
    }

    pub fn domain(&self) -> &[[Q; 2]; 2] {
        &self.domain
    }

    /// Signed plane equation, deliberately not divided by a rounded length.
    pub fn height(&self, p: &Vector) -> Q {
        dot(&sub(p, &self.origin), &self.normal)
    }

    /// Convert to a finite equation with the largest normal component ±1.
    pub fn scaled_equation(&self) -> Option<([f64; 3], f64)> {
        let scale = self.normal.iter().map(Signed::abs).max()?;
        let [x, y, z] = self.normal.each_ref().map(|q| (q / &scale).to_f64());
        let offset = (dot(&self.normal, &self.origin) / scale).to_f64()?;
        offset.is_finite().then_some(([x?, y?, z?], offset))
    }

    pub fn lift(&self, uv: &Point) -> Vector {
        let [a, b] = [0, 1].map(|k| {
            let [lo, hi] = &self.domain[k];
            (&uv[k] - lo) / (hi - lo)
        });
        std::array::from_fn(|k| &self.origin[k] + &self.u[k] * &a + &self.v[k] * &b)
    }

    /// Orthogonal projection in the original UV clock, also outside the patch.
    pub fn project(&self, p: &Vector) -> Point {
        let delta = sub(p, &self.origin);
        let n = &self.normal;
        let denominator = dot(n, n);
        let s = [
            dot(&cross(&delta, &self.v), n),
            dot(&cross(&self.u, &delta), n),
        ];
        std::array::from_fn(|i| {
            let [a, b] = &self.domain[i];
            a + (b - a) * &s[i] / &denominator
        })
    }
}
