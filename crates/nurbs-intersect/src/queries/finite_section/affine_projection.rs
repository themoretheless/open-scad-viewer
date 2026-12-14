//! An affine map between the source parameters and the target UV plane
//! can survive even when the spatial pcurve has degree far beyond the
//! single-curve representation. Check the control identity in Q, then
//! transform every pole with unchanged weights, knots and parameter clock.
use super::*;
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::surface_injectivity::ExactAffineChart;

fn coordinates(knots: &[f64], p: usize) -> Option<Vec<Q>> {
    if p == 0 {
        return None;
    }
    let weight = Q::from_integer(p.into());
    knots[1..knots.len() - 1]
        .windows(p)
        .map(|k| {
            let sum = k
                .iter()
                .try_fold(Q::zero(), |s, &x| Some(s + Q::from_float(x)?))?;
            Some(sum / &weight)
        })
        .collect()
}

pub(super) struct Map {
    start: [Q; 2],
    origin: [Q; 2],
    u: [Q; 2],
    v: [Q; 2],
}

impl Map {
    fn at(&self, u: &Q, v: &Q) -> [Q; 2] {
        std::array::from_fn(|k| {
            &self.origin[k] + (u - &self.start[0]) * &self.u[k] + (v - &self.start[1]) * &self.v[k]
        })
    }
    pub(super) fn prove(source: &Surface, target: &Surface) -> Option<Self> {
        if source.periodic_u
            || source.periodic_v
            || !source
                .weights
                .iter()
                .flatten()
                .all(|&w| w == source.weights[0][0])
        {
            return None;
        }
        let chart = ExactAffineChart::new(target)?;
        let project = |p: &[f64]| {
            Some(chart.project(&[
                Q::from_float(p[0])?,
                Q::from_float(p[1])?,
                Q::from_float(p[2])?,
            ]))
        };
        let us = coordinates(&source.knots_u, source.degree_u)?;
        let vs = coordinates(&source.knots_v, source.degree_v)?;
        let cp = &source.control_points;
        if us.len() != cp.len() || vs.len() != cp[0].len() {
            return None;
        }
        let origin = project(&cp[0][0])?;
        let slope = |p: &[f64], row: &[Q]| {
            let h = row.last()? - &row[0];
            if h.is_zero() {
                return None;
            }
            let last = project(p)?;
            Some(std::array::from_fn(|k| (&last[k] - &origin[k]) / &h))
        };
        let u = slope(&cp.last()?[0], &us)?;
        let v = slope(cp[0].last()?, &vs)?;
        let map = Self {
            origin,
            start: [us[0].clone(), vs[0].clone()],
            u,
            v,
        };
        // Marsden's identity gives the original knot coordinate as the
        // B-spline with Greville coefficients, including nonuniform spans.
        for (row, u) in cp.iter().zip(&us) {
            for (p, v) in row.iter().zip(&vs) {
                if map.at(u, v) != project(p)? {
                    return None;
                }
            }
        }
        Some(map)
    }
    pub(super) fn apply(&self, path: &Curve) -> Option<Curve> {
        let mut uv = path.clone();
        for p in &mut uv.control_points {
            let [a, b] = self.at(&Q::from_float(p[0])?, &Q::from_float(p[1])?);
            *p = vec![a.to_f64()?, b.to_f64()?, 0.];
        }
        uv.validate().ok()?;
        Some(uv)
    }
}
