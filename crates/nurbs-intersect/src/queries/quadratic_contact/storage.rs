//! Exact-to-binary64 error on the whole saved parameterization. All intermediate
//! homogeneous coordinates are normalized to the unit chart. This avoids a
//! spurious error proportional to a large model or knot origin.
use super::*;

type Pole = [Q; 3];
mod pieces;
pub(super) use pieces::{Piece, publish};

#[derive(Clone)]
struct ChartMetric {
    domain: [[Q; 2]; 2],
    width: Q,
    speed: Q,
}

impl ChartMetric {
    fn new(s: &Surface) -> Option<Self> {
        let [a, b, c, d] = surface_domain(s);
        let domain = [[q(a)?, q(b)?], [q(c)?, q(d)?]];
        let width = (&domain[0][1] - &domain[0][0]).max(&domain[1][1] - &domain[1][0]);
        let mut diameter = Q::zero();
        for k in 0..3 {
            let p = s.control_points.iter().flatten().map(|p| p[k]);
            diameter += q(p.clone().fold(f64::NEG_INFINITY, f64::max))?
                - q(p.fold(f64::INFINITY, f64::min))?;
        }
        let weights = s.weights.iter().flatten().copied();
        let low = q(weights.clone().fold(f64::INFINITY, f64::min))?;
        let high = q(weights.fold(f64::NEG_INFINITY, f64::max))?;
        // S' = sum_i B_i' w_i (P_i-S)/W. Bound the absolute derivative
        // sum by 2p times the number of shortest positive spans that fit
        // in the normalized domain. Also covers a path through C0 seams.
        let rate = |knots: &[f64], p: usize| -> Option<Q> {
            let k = &knots[p..knots.len() - p];
            let step = k
                .windows(2)
                .filter(|w| w[0] < w[1])
                .map(|w| Some(q(w[1])? - q(w[0])?))
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .min()?;
            Some(Q::from_integer((2 * p).into()) * (q(*k.last()?)? - q(k[0])?) / step)
        };
        let speed =
            diameter * high * (rate(&s.knots_u, s.degree_u)? + rate(&s.knots_v, s.degree_v)?) / low;
        Some(Self {
            domain,
            width,
            speed,
        })
    }
    fn store(&self, poles: &[Pole], clock: &Q) -> Option<(Curve, Q, Q)> {
        let degree = poles.len() - 1;
        let mut weights = Vec::with_capacity(poles.len());
        let mut control_points = Vec::with_capacity(poles.len());
        let max = poles.iter().map(|p| &p[2]).max()?;
        let min = poles.iter().map(|p| &p[2]).min()?;
        if !min.is_positive() {
            return None;
        }
        let mut residual = Q::zero();
        let mut weight_error = Q::zero();
        for pole in poles {
            let w = &pole[2];
            let binary = (w / max).to_f64()?;
            if binary <= 0. {
                return None;
            }
            let stored = q(binary)? * max;
            weight_error = weight_error.max((&stored - w).abs());
            weights.push(binary);
            let mut point = Vec::with_capacity(2);
            for (x, [lo, hi]) in pole.iter().zip(&self.domain) {
                // This is a proposal. A large clamp anywhere on the hull
                // is rejected by the coefficient error test below.
                let value = (lo + (hi - lo) * (x / w).clamp(Q::zero(), Q::one())).to_f64()?;
                let normalized = (q(value)? - lo) / (hi - lo);
                if normalized.is_negative() || normalized > Q::one() {
                    return None;
                }
                residual = residual.max((x - normalized * &stored).abs());
                point.push(value);
            }
            control_points.push(point);
        }
        // |X/W-X'/W'| <= (|X-X'|+|W-W'|)/min(W), since 0<=X'/W'<=1.
        let error = clock + (residual + weight_error) / min;
        let mut knots = vec![0.; degree + 1];
        knots.resize(2 * degree + 2, 1.);
        Some((
            Curve {
                degree,
                knots,
                weights,
                control_points,
                periodic: false,
            },
            &error * &self.width,
            error * &self.speed,
        ))
    }
}

#[derive(Clone)]
pub(super) struct Storage {
    window: Option<[[Q; 2]; 2]>,
    first: ChartMetric,
    second: Option<(ChartMetric, UvEquivalence)>,
    options: Options,
}

fn upper(value: Q) -> Option<f64> {
    let x = value.to_f64()?;
    let up = if q(x)? < value { x.next_up() } else { x };
    up.is_finite().then_some(up)
}
impl Storage {
    pub fn new(
        a: &Surface,
        b: Option<(&Surface, UvEquivalence)>,
        options: Options,
    ) -> Option<Self> {
        let second = if let Some((s, map)) = b {
            Some((ChartMetric::new(s)?, map))
        } else {
            None
        };
        Some(Self {
            window: None,
            first: ChartMetric::new(a)?,
            second,
            options,
        })
    }
    pub fn restricted(&self, rect: &[[Q; 2]; 2]) -> Self {
        Self {
            window: Some(rect.clone()),
            ..self.clone()
        }
    }
    pub fn materialize(
        &self,
        mut poles: Vec<Pole>,
        clock: Q,
        axis: usize,
        multiplicity: u32,
    ) -> Option<QuadraticBranch> {
        if axis == 0 {
            for p in &mut poles {
                p.swap(0, 1)
            }
        }
        // Embed the local solution in the full chart *before* binary64
        // conversion. A unit subinterval has norm at most one, so the
        // global speed bound still covers both clock and storage error.
        if let Some(rect) = &self.window {
            for pole in &mut poles {
                for (i, [lo, hi]) in rect.iter().enumerate() {
                    pole[i] = lo * &pole[2] + (hi - lo) * &pole[i];
                }
            }
        }
        let (first, mut uv, mut image) = self.first.store(&poles, &clock)?;
        let second = if let Some((ref metric, map)) = self.second {
            for p in &mut poles {
                for (i, reverse) in [map.reverse_u, map.reverse_v].into_iter().enumerate() {
                    if reverse {
                        p[i] = &p[2] - &p[i];
                    }
                }
                if map.transpose {
                    p.swap(0, 1);
                }
            }
            let (curve, u, d) = metric.store(&poles, &clock)?;
            uv = uv.max(u);
            // The two exact images agree. Sum their individual deviations.
            image += d;
            Some(curve)
        } else {
            None
        };
        let uv_error_upper = upper(uv)?;
        let image_error_upper = upper(image)?;
        if uv_error_upper > self.options.parameter_tolerance
            || image_error_upper > self.options.distance_tolerance
        {
            return None;
        }
        Some(QuadraticBranch {
            axis,
            first,
            second,
            multiplicity,
            uv_error_upper,
            image_error_upper,
        })
    }
}

// The restriction of a positive Bernstein polynomial to a subinterval
// preserves positivity. The two blossom diagonals have a shared clock.
fn restrict(mut row: Poly, lo: &Q, hi: &Q) -> Poly {
    if lo.is_zero() && hi.is_one() {
        return row;
    }
    let mut left = vec![row[0].clone()];
    for n in (1..row.len()).rev() {
        for i in 0..n {
            row[i] = &row[i] + hi * (&row[i + 1] - &row[i]);
        }
        left.push(row[0].clone())
    }
    if lo.is_zero() {
        return left;
    }
    let cut = lo / hi;
    for end in (1..left.len()).rev() {
        for j in 0..end {
            left[j] = &left[j] + &cut * (&left[j + 1] - &left[j]);
        }
    }
    left
}

/// Represent (x, N(x)/W(x)) by a single rational Bezier curve on [lo,hi].
/// Multiplication by linear x increases the homogeneous degree by one.
pub(super) fn curve(w: &Poly, num: &Poly, lo: &Q, hi: &Q) -> Vec<Pole> {
    let den = restrict(w.clone(), lo, hi);
    let num = restrict(num.clone(), lo, hi);
    let n = den.len();
    // Constant denominator: the free coordinate is already linear. Drop
    // exactly vanishing powers rather than degree-elevating the graph. Keep
    // the scale n used by the denominator bound in events::Builder::arc.
    if n > 1 && !den[0].is_zero() && den.iter().all(|w| w == &den[0]) {
        let p = equation::power(num.clone());
        let degree = p.iter().rposition(|v| !v.is_zero()).unwrap_or(0).max(1);
        let y = equation::bernstein(&p, degree);
        if y.iter()
            .all(|v| (Q::zero()..=Q::one()).contains(&(v / &den[0])))
        {
            let scale = Q::from_integer(n.into());
            let w = &scale * &den[0];
            let increment = (hi - lo) / Q::from_integer(degree.into());
            return y
                .into_iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = lo + &increment * Q::from_integer(i.into());
                    [x * &w, v * &scale, w.clone()]
                })
                .collect();
        }
    }
    (0..=n)
        .map(|i| {
            let l = Q::from_integer((n - i).into());
            let r = Q::from_integer(i.into());
            let a = i.min(n - 1);
            let b = i.saturating_sub(1);
            let start = &l * &den[a];
            let end = &r * &den[b];
            [
                &start * lo + &end * hi,
                &l * &num[a] + &r * &num[b],
                start + end,
            ]
        })
        .collect()
}
