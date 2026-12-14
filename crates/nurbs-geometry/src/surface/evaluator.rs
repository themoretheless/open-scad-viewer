//! Validate-once evaluation and immutable sampling. Public paths remain in surface.
use super::*;
use crate::curve::{
    CompensatedSum, StackBasis, find_span_hinted, rounding_bound, stack_basis_at_span_validated,
};

/// Validate-once surface evaluator with cached U/V span hints and compensated
/// local-basis accumulation. The borrowed definition is never copied.
/// Accumulate the point and derivative homogeneous sums of one evaluation.
///
/// Only the point and its homogeneous weight feed the public rounding bound, so
/// they keep compensated accumulation; the five derivative accumulators use
/// plain f64 sums (the validated fast path does the same for every accumulator).
fn accumulate_homogeneous(
    surface: &Surface,
    scale: f64,
    uniform_weights: bool,
    origin: &[f64],
    bu: &StackBasis,
    bv: &StackBasis,
) -> ([CompensatedSum; 4], [[f64; 4]; 5]) {
    let derivatives = [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)];
    let uj = [&bu.basis[..bu.len], &bu.d1[..bu.len], &bu.d2[..bu.len]];
    let vj = [&bv.basis[..bv.len], &bv.d1[..bv.len], &bv.d2[..bv.len]];
    let mut point_h: [CompensatedSum; 4] = std::array::from_fn(|_| CompensatedSum::new());
    let mut derivative_h = [[0.; 4]; 5];
    // Hoist the weight ratio out of the per-derivative loop: it depends only on
    // the control index, not on which derivative is accumulated. The per-output
    // accumulation order stays row-major, so the sums are bitwise unchanged.
    for (j, _) in bu.basis[..bu.len].iter().enumerate() {
        let iu = bu.base + j;
        for (k, _) in bv.basis[..bv.len].iter().enumerate() {
            let iv = bv.base + k;
            let weight = if uniform_weights {
                1.
            } else {
                surface.weights[iu][iv] / scale
            };
            // The origin-relative control offset is shared by all six
            // derivative accumulators; precompute it once per term.
            let control = &surface.control_points[iu][iv];
            let delta = [
                control[0] - origin[0],
                control[1] - origin[1],
                control[2] - origin[2],
            ];
            for (slot, (ou, ov)) in derivatives.iter().enumerate() {
                let coefficient = uj[*ou][j] * vj[*ov][k] * weight;
                if coefficient == 0. {
                    continue;
                }
                if slot == 0 {
                    point_h[3].add(coefficient);
                    for d in 0..3 {
                        point_h[d].add(coefficient * delta[d]);
                    }
                } else {
                    let out = &mut derivative_h[slot - 1];
                    out[3] += coefficient;
                    for d in 0..3 {
                        out[d] += coefficient * delta[d];
                    }
                }
            }
        }
    }
    (point_h, derivative_h)
}

pub struct SurfaceEvaluator<'a> {
    surface: &'a Surface,
    domain_u: [f64; 2],
    domain_v: [f64; 2],
    scale: f64,
    span_u: usize,
    span_v: usize,
    /// All authored weights are equal, so the per-term `weight / scale` factor
    /// is exactly one and can skip the division in the hot accumulation loop.
    uniform_weights: bool,
}
impl<'a> SurfaceEvaluator<'a> {
    pub fn new(surface: &'a Surface) -> Result<Self> {
        surface.validate()?;
        Ok(Self {
            surface,
            domain_u: [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            domain_v: [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
            scale: surface.weights.iter().flatten().copied().fold(0., f64::max),
            span_u: surface.degree_u,
            span_v: surface.degree_v,
            uniform_weights: {
                let first = surface.weights[0][0];
                surface
                    .weights
                    .iter()
                    .flatten()
                    .all(|weight| *weight == first)
            },
        })
    }
    pub fn definition(&self) -> &Surface {
        self.surface
    }
    pub fn evaluate(&mut self, u: f64, v: f64) -> Result<Evaluation> {
        check(
            u.is_finite()
                && u >= self.domain_u[0]
                && u <= self.domain_u[1]
                && v.is_finite()
                && v >= self.domain_v[0]
                && v <= self.domain_v[1],
            "Parameter is outside the active knot domain",
        )?;
        let pu = self.surface.degree_u;
        let pv = self.surface.degree_v;
        let nu = self.surface.control_points.len();
        let nv = self.surface.control_points[0].len();
        let span_u = find_span_hinted(pu, &self.surface.knots_u, nu, u, &mut self.span_u)?;
        let span_v = find_span_hinted(pv, &self.surface.knots_v, nv, v, &mut self.span_v)?;
        let bu = stack_basis_at_span_validated(
            pu,
            &self.surface.knots_u,
            span_u,
            u,
            self.surface.periodic_u,
        )?;
        let bv = stack_basis_at_span_validated(
            pv,
            &self.surface.knots_v,
            span_v,
            v,
            self.surface.periodic_v,
        )?;
        let first_u = bu.basis[..bu.len]
            .iter()
            .position(|value| *value > 0.)
            .ok_or_else(|| crate::numeric_err("Empty basis support"))?;
        let first_v = bv.basis[..bv.len]
            .iter()
            .position(|value| *value > 0.)
            .ok_or_else(|| crate::numeric_err("Empty basis support"))?;
        let origin = &self.surface.control_points[bu.base + first_u][bv.base + first_v];
        let (point_h, derivative_h) = accumulate_homogeneous(
            self.surface,
            self.scale,
            self.uniform_weights,
            origin,
            &bu,
            &bv,
        );
        let h: [[f64; 4]; 6] = [
            std::array::from_fn(|i| point_h[i].value()),
            derivative_h[0],
            derivative_h[1],
            derivative_h[2],
            derivative_h[3],
            derivative_h[4],
        ];
        let [h, hu, hv, huu, huv, hvv] = h;
        numeric(
            h[3].is_finite() && h[3] > 0.,
            "NURBS surface has an invalid rational denominator.",
        )?;
        let rounding = rounding_bound(&point_h[..3], h[3]);
        let relative: [f64; 3] = std::array::from_fn(|i| h[i] / h[3]);
        let point = std::array::from_fn(|i| relative[i] + origin[i]);
        let du: [f64; 3] = std::array::from_fn(|i| (hu[i] - hu[3] * relative[i]) / h[3]);
        let dv: [f64; 3] = std::array::from_fn(|i| (hv[i] - hv[3] * relative[i]) / h[3]);
        let duu =
            std::array::from_fn(|i| (huu[i] - 2. * hu[3] * du[i] - huu[3] * relative[i]) / h[3]);
        let duv = std::array::from_fn(|i| {
            (huv[i] - hu[3] * dv[i] - hv[3] * du[i] - huv[3] * relative[i]) / h[3]
        });
        let dvv =
            std::array::from_fn(|i| (hvv[i] - 2. * hv[3] * dv[i] - hvv[3] * relative[i]) / h[3]);
        numeric(
            [point, du, dv, duu, duv, dvv]
                .iter()
                .flatten()
                .all(|value| value.is_finite()),
            "NURBS surface evaluation exceeded finite numeric bounds.",
        )?;
        let side_u = bu.derivative_side;
        let side_v = bv.derivative_side;
        let su = bu.continuity.unwrap_or(2);
        let sv = bv.continuity.unwrap_or(2);
        let first = su >= 1 && sv >= 1;
        let second = su >= 2 && sv >= 2;
        let (mut normal, mut gaussian, mut mean) = (None, None, None);
        if first {
            let direction = cross(du, dv);
            let magnitude = norm(direction);
            let speed_u = norm(du);
            let speed_v = norm(dv);
            if magnitude > 1e-12 * speed_u * speed_v && speed_u > 0. && speed_v > 0. {
                let n = direction.map(|value| value / magnitude);
                normal = Some(n);
                if second {
                    let e = dot(du, du);
                    let f = dot(du, dv);
                    let g = dot(dv, dv);
                    let l = dot(n, duu);
                    let m = dot(n, duv);
                    let nn = dot(n, dvv);
                    let determinant = magnitude * magnitude;
                    let k = (l * nn - m * m) / determinant;
                    let h = (e * nn - 2. * f * m + g * l) / (2. * determinant);
                    gaussian = k.is_finite().then_some(k);
                    mean = h.is_finite().then_some(h);
                }
            }
        }
        Ok(Evaluation {
            point,
            du: (su >= 1).then_some(du),
            dv: (sv >= 1).then_some(dv),
            duu: (su >= 2).then_some(duu),
            duv: first.then_some(duv),
            dvv: (sv >= 2).then_some(dvv),
            normal,
            gaussian_curvature: gaussian,
            mean_curvature: mean,
            derivative_status: if !first || !second {
                "insufficient_continuity"
            } else if normal.is_none() {
                "singular"
            } else {
                "available"
            },
            derivative_side_u: side_u,
            derivative_side_v: side_v,
            domain_u: self.domain_u,
            domain_v: self.domain_v,
            rounding_bound: Some(rounding),
        })
    }
}

/// Validated immutable snapshot for repeated sampling by any downstream adapter.
#[derive(Clone)]
pub struct SurfaceSampler {
    surface: Surface,
    domain_u: [f64; 2],
    domain_v: [f64; 2],
    scale: f64,
}
impl SurfaceSampler {
    pub fn new(surface: &Surface) -> Result<Self> {
        let borrowed = SurfaceRefSampler::new(surface)?;
        Ok(Self {
            surface: surface.clone(),
            domain_u: borrowed.domain_u,
            domain_v: borrowed.domain_v,
            scale: borrowed.scale,
        })
    }
    pub fn evaluate(&self, u: f64, v: f64) -> Result<Evaluation> {
        self.surface
            .evaluate_validated_with(self.domain_u, self.domain_v, self.scale, u, v)
    }
    pub fn point(&self, u: f64, v: f64) -> Result<[f64; 3]> {
        self.surface
            .evaluate_point_validated_with(self.domain_u, self.domain_v, self.scale, u, v)
    }
    pub fn definition(&self) -> &Surface {
        &self.surface
    }
}

/// Borrowed validate-once surface sampler that avoids cloning the control net.
#[derive(Clone, Copy)]
pub struct SurfaceRefSampler<'a> {
    surface: &'a Surface,
    domain_u: [f64; 2],
    domain_v: [f64; 2],
    scale: f64,
}
impl<'a> SurfaceRefSampler<'a> {
    pub fn new(surface: &'a Surface) -> Result<Self> {
        surface.validate()?;
        Ok(Self {
            surface,
            domain_u: [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            domain_v: [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
            scale: surface.weights.iter().flatten().copied().fold(0., f64::max),
        })
    }
    pub fn evaluate(&self, u: f64, v: f64) -> Result<Evaluation> {
        self.surface
            .evaluate_validated_with(self.domain_u, self.domain_v, self.scale, u, v)
    }

    /// Validate-once point and first derivatives without the full jet.
    pub fn evaluate_first(&self, u: f64, v: f64) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
        self.surface
            .evaluate_first_validated_with(self.domain_u, self.domain_v, self.scale, u, v)
    }
    /// Normal of the selected one-sided chart. A singular tangent pair has
    /// no normal. Scale each tangent separately before taking the cross.
    pub fn unit_normal_sided(
        &self,
        u: f64,
        v: f64,
        sides: [crate::derivatives::Side; 2],
    ) -> Result<Option<[f64; 3]>> {
        let (_, tu, tv) = self.surface.first_with_sides(
            self.domain_u,
            self.domain_v,
            self.scale,
            [u, v],
            sides,
        )?;
        let unit = |x: [f64; 3]| {
            let scale = x.iter().map(|c| c.abs()).fold(0., f64::max);
            if scale == 0. {
                return None;
            }
            let y = x.map(|c| c / scale);
            let len = norm(y);
            Some(y.map(|c| c / len))
        };
        let (Some(a), Some(b)) = (unit(tu), unit(tv)) else {
            return Ok(None);
        };
        let direction = cross(a, b);
        let length = norm(direction);
        Ok((length > 1e-12).then(|| direction.map(|c| c / length)))
    }
    pub fn point(&self, u: f64, v: f64) -> Result<[f64; 3]> {
        self.surface
            .evaluate_point_validated_with(self.domain_u, self.domain_v, self.scale, u, v)
    }
    pub fn definition(&self) -> &'a Surface {
        self.surface
    }
}
