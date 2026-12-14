//! Derivatives of arbitrary order for rational curves and surfaces, per The
//! NURBS Book: A2.3 for the basis, A3.2 with A4.2 for curves and A3.6 with
//! A4.4 for surfaces.
//!
//! [`Curve::evaluate`] and [`Surface::evaluate`] stay the entry points for
//! positions with first and second derivatives, continuity metadata and
//! rounding evidence. The functions here answer the remaining question: the
//! derivative of any order at a parameter.
//!
//! # Knots
//! A spline of degree `p` is only `C^(p-m)` at a knot of multiplicity `m`.
//! At such a parameter the result is the one-sided derivative of the span to
//! the right, and of the last span at the end of the domain. Away from knots
//! every order is two-sided.
use crate::curve::Curve;
use crate::surface::Surface;
use crate::{Result, check, numeric};

/// Highest order accepted by [`Curve::derivatives`] and
/// [`Surface::derivatives`]. Each further order multiplies rounding error by
/// roughly `degree / span length`, so far higher orders carry no digits.
pub const MAX_DERIVATIVE_ORDER: usize = 16;

/// Direction of approach in the increasing parameter coordinate.
/// The default uses the right polynomial except at the upper endpoint.
/// An explicit outward limit is meaningful only on a periodic axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Auto,
    Left,
    Right,
}

impl Side {
    pub(crate) fn coordinate(
        self,
        mut u: f64,
        domain: [f64; 2],
        periodic: bool,
    ) -> Result<(f64, bool)> {
        let [lo, hi] = domain;
        check(
            u.is_finite() && u >= lo && u <= hi,
            "Parameter is outside the active knot domain",
        )?;
        let left = match self {
            Self::Auto => u == hi,
            Self::Left => true,
            Self::Right => false,
        };
        if left && u == lo || !left && u == hi {
            check(
                periodic,
                "Requested derivative lies outside a nonperiodic domain",
            )?;
            u = if left { hi } else { lo };
        }
        Ok((u, left))
    }

    /// Evaluate at the knot itself, even when the neighbouring span has
    /// no representable interior number.
    fn span(
        self,
        degree: usize,
        knots: &[f64],
        controls: usize,
        u: f64,
        periodic: bool,
    ) -> Result<(usize, f64)> {
        let (u, left) = self.coordinate(u, [knots[degree], knots[controls]], periodic)?;
        let span = degree
            + knots[degree + 1..=controls].partition_point(|&k| if left { k < u } else { k <= u });
        Ok((span, u))
    }
}

/// Derivatives of the `degree + 1` basis functions that are nonzero on
/// `span`, for orders `0..=order`. `result[k][j]` is the `k`-th derivative of
/// the basis function of control index `span - degree + j`. Rows above the
/// degree are zero, as the piece is a polynomial of that degree.
pub fn basis_derivatives(
    degree: usize,
    knots: &[f64],
    span: usize,
    u: f64,
    order: usize,
) -> Result<Vec<Vec<f64>>> {
    let p = degree;
    check(
        (1..=25).contains(&p),
        "Degree must be an integer in [1, 25]",
    )?;
    check(
        order <= MAX_DERIVATIVE_ORDER,
        "Derivative order must not exceed 16",
    )?;
    check(
        span >= p && span < knots.len().saturating_sub(p),
        "Span is outside the valid knot range",
    )?;
    check(
        u.is_finite() && knots[span] < knots[span + 1] && u >= knots[span] && u <= knots[span + 1],
        "Parameter is outside the given span",
    )?;
    // ndu[j][r] for r < j holds knot differences, ndu[r][j] basis values.
    let mut ndu = vec![vec![0.; p + 1]; p + 1];
    let mut left = vec![0.; p + 1];
    let mut right = vec![0.; p + 1];
    ndu[0][0] = 1.;
    for j in 1..=p {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            // 0/0 terms are defined as 0.
            let temp = if ndu[j][r] == 0. {
                0.
            } else {
                ndu[r][j - 1] / ndu[j][r]
            };
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let mut ders = vec![vec![0.; p + 1]; order + 1];
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    let top = order.min(p);
    let mut a = [vec![0.; p + 1], vec![0.; p + 1]];
    for r in 0..=p {
        let (mut s1, mut s2) = (0, 1);
        a[0][0] = 1.;
        for k in 1..=top {
            let mut d = 0.;
            let pk = p - k;
            if r >= k {
                let den = ndu[pk + 1][r - k];
                a[s2][0] = if den == 0. { 0. } else { a[s1][0] / den };
                d = a[s2][0] * ndu[r - k][pk];
            }
            let j1 = if r + 1 >= k { 1 } else { k - r };
            let j2 = if r <= pk + 1 { k - 1 } else { p - r };
            for j in j1..=j2 {
                // j >= k - r here, so the control offset is not negative.
                let index = r + j - k;
                let den = ndu[pk + 1][index];
                a[s2][j] = if den == 0. {
                    0.
                } else {
                    (a[s1][j] - a[s1][j - 1]) / den
                };
                d += a[s2][j] * ndu[index][pk];
            }
            if r <= pk {
                let den = ndu[pk + 1][r];
                a[s2][k] = if den == 0. { 0. } else { -a[s1][k - 1] / den };
                d += a[s2][k] * ndu[r][pk];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = p as f64;
    for (k, row) in ders.iter_mut().enumerate().take(top + 1).skip(1) {
        for value in row {
            *value *= factor;
        }
        factor *= (p - k) as f64;
    }
    numeric(
        ders.iter().flatten().all(|v| v.is_finite()),
        "Knot scale exhausted finite derivative precision",
    )?;
    Ok(ders)
}

/// Pascal's triangle up to `order`; exact in binary64 for the admitted orders.
fn binomials(order: usize) -> Vec<Vec<f64>> {
    let mut rows = vec![vec![1.]];
    for n in 1..=order {
        let previous = &rows[n - 1];
        let mut row = vec![1.; n + 1];
        for k in 1..n {
            row[k] = previous[k - 1] + previous[k];
        }
        rows.push(row);
    }
    rows
}

fn check_order(order: usize) -> Result<()> {
    check(
        order <= MAX_DERIVATIVE_ORDER,
        "Derivative order must not exceed 16",
    )
}

impl Curve {
    /// The point and its derivatives with respect to the curve parameter:
    /// `result[k]` is the `k`-th derivative at `u` for `k` in `0..=order`,
    /// with as many coordinates as the control points. See the module notes
    /// for the meaning at knots.
    pub fn derivatives(&self, u: f64, order: usize) -> Result<Vec<Vec<f64>>> {
        self.derivatives_sided(u, order, Side::Auto)
    }

    /// Evaluate the indicated one-sided polynomial limit through order 16.
    pub fn derivatives_sided(&self, u: f64, order: usize, side: Side) -> Result<Vec<Vec<f64>>> {
        check_order(order)?;
        self.validate()?;
        let p = self.degree;
        let (span, u) = side.span(p, &self.knots, self.control_points.len(), u, self.periodic)?;
        let basis = basis_derivatives(p, &self.knots, span, u, order)?;
        let dim = self.control_points[0].len();
        let first = span - p;
        // Same conditioning as `evaluate`: weights relative to the largest
        // one, coordinates relative to a control point of the active window.
        // Neither changes the quotient, and the shift only enters order zero.
        let scale = self.weights.iter().copied().fold(0., f64::max);
        let origin = &self.control_points[first];
        let mut numerator = vec![vec![0.; dim]; order + 1];
        let mut weight = vec![0.; order + 1];
        for k in 0..=order {
            for j in 0..=p {
                let w = basis[k][j] * (self.weights[first + j] / scale);
                weight[k] += w;
                for axis in 0..dim {
                    numerator[k][axis] += w * (self.control_points[first + j][axis] - origin[axis]);
                }
            }
        }
        numeric(
            weight[0] > 0. && weight[0].is_finite(),
            "Rational denominator lost its positive finite value",
        )?;
        let binomial = binomials(order);
        let mut result: Vec<Vec<f64>> = Vec::with_capacity(order + 1);
        for k in 0..=order {
            let mut value = numerator[k].clone();
            for i in 1..=k {
                for axis in 0..dim {
                    value[axis] -= binomial[k][i] * weight[i] * result[k - i][axis];
                }
            }
            for coordinate in &mut value {
                *coordinate /= weight[0];
            }
            result.push(value);
        }
        for axis in 0..dim {
            result[0][axis] += origin[axis];
        }
        numeric(
            result.iter().flatten().all(|v| v.is_finite()),
            "Curve derivatives exceeded finite precision",
        )?;
        Ok(result)
    }
}

impl Surface {
    /// The point and its mixed partial derivatives up to total order `order`:
    /// `result[k][l]` is the derivative `k` times in `u` and `l` times in `v`
    /// for `k + l <= order`, so row `k` has `order - k + 1` entries. See the
    /// module notes for the meaning at knots.
    pub fn derivatives(&self, u: f64, v: f64, order: usize) -> Result<Vec<Vec<[f64; 3]>>> {
        self.derivatives_sided(u, v, order, [Side::Auto; 2])
    }

    /// Choose a separate limiting span on each axis, including the four
    /// quadrants at the intersection of two repeated knot lines.
    pub fn derivatives_sided(
        &self,
        u: f64,
        v: f64,
        order: usize,
        sides: [Side; 2],
    ) -> Result<Vec<Vec<[f64; 3]>>> {
        check_order(order)?;
        self.validate()?;
        let (p, q) = (self.degree_u, self.degree_v);
        let (span_u, u) = sides[0].span(
            p,
            &self.knots_u,
            self.control_points.len(),
            u,
            self.periodic_u,
        )?;
        let (span_v, v) = sides[1].span(
            q,
            &self.knots_v,
            self.control_points[0].len(),
            v,
            self.periodic_v,
        )?;
        let basis_u = basis_derivatives(p, &self.knots_u, span_u, u, order)?;
        let basis_v = basis_derivatives(q, &self.knots_v, span_v, v, order)?;
        let (first_u, first_v) = (span_u - p, span_v - q);
        let scale = self.weights.iter().flatten().copied().fold(0., f64::max);
        let origin: [f64; 3] = std::array::from_fn(|k| self.control_points[first_u][first_v][k]);
        let mut numerator = vec![vec![[0.; 3]; order + 1]; order + 1];
        let mut weight = vec![vec![0.; order + 1]; order + 1];
        for k in 0..=order {
            // Contract the V direction once per U basis row and V order.
            for l in 0..=order - k {
                for i in 0..=p {
                    let row = &self.control_points[first_u + i];
                    let weights = &self.weights[first_u + i];
                    for j in 0..=q {
                        let w = basis_u[k][i] * basis_v[l][j] * (weights[first_v + j] / scale);
                        weight[k][l] += w;
                        for axis in 0..3 {
                            numerator[k][l][axis] += w * (row[first_v + j][axis] - origin[axis]);
                        }
                    }
                }
            }
        }
        numeric(
            weight[0][0] > 0. && weight[0][0].is_finite(),
            "Rational denominator lost its positive finite value",
        )?;
        let binomial = binomials(order);
        let mut result = vec![vec![[0.; 3]; order + 1]; order + 1];
        for k in 0..=order {
            for l in 0..=order - k {
                let mut value = numerator[k][l];
                for j in 1..=l {
                    for axis in 0..3 {
                        value[axis] -= binomial[l][j] * weight[0][j] * result[k][l - j][axis];
                    }
                }
                for i in 1..=k {
                    for axis in 0..3 {
                        value[axis] -= binomial[k][i] * weight[i][0] * result[k - i][l][axis];
                    }
                    let mut inner = [0.; 3];
                    for j in 1..=l {
                        for axis in 0..3 {
                            inner[axis] +=
                                binomial[l][j] * weight[i][j] * result[k - i][l - j][axis];
                        }
                    }
                    for axis in 0..3 {
                        value[axis] -= binomial[k][i] * inner[axis];
                    }
                }
                result[k][l] = value.map(|c| c / weight[0][0]);
            }
        }
        for axis in 0..3 {
            result[0][0][axis] += origin[axis];
        }
        for (k, row) in result.iter_mut().enumerate() {
            row.truncate(order - k + 1);
        }
        numeric(
            result.iter().flatten().flatten().all(|v| v.is_finite()),
            "Surface derivatives exceeded finite precision",
        )?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
