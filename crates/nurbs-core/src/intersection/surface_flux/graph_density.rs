//! For a polynomial height over two affine coordinates, the projected
//! Jacobian is constant. Its flux density has the height's Bernstein basis.
use super::*;
use crate::surface_injectivity::exact_affine_xy::frame_on;
use num_rational::BigRational;
use num_traits::ToPrimitive;

pub struct GraphDensity {
    chart: [[f64; 2]; 2],
    net: Vec<Vec<I>>,
}

impl GraphDensity {
    pub fn from_surface(s: &Surface, axis: usize, origin: f64) -> Option<Self> {
        Self::with_height(s, axis, FluxHeight::constant(origin))
    }
    pub fn with_height(s: &Surface, axis: usize, height: FluxHeight) -> Option<Self> {
        let origin = height.origin;
        if axis >= 3
            || !origin.is_finite()
            || s.validate().is_err()
            || !s.weights.iter().flatten().all(|w| *w == s.weights[0][0])
        {
            return None;
        }
        let axes = [(axis + 1) % 3, (axis + 2) % 3];
        let slope = [axes, [axes[1], axes[0]]]
            .into_iter()
            .enumerate()
            .find_map(|(side, projection)| {
                let [_, _, a, b] = frame_on(s, projection).ok()?;
                Some(if side == 0 { a * b } else { -(a * b) })
            })?;
        let chart = [
            [s.knots_u[s.degree_u], s.knots_u[s.degree_u + 1]],
            [s.knots_v[s.degree_v], s.knots_v[s.degree_v + 1]],
        ];
        let mut jacobian = slope;
        for [a, b] in chart {
            jacobian /= BigRational::from_float(b)? - BigRational::from_float(a)?;
        }
        let j = jacobian.to_f64()?;
        let exact = BigRational::from_float(j)?;
        let factor = I::new(
            if exact > jacobian { j.next_down() } else { j },
            if exact < jacobian { j.next_up() } else { j },
        )
        .ok()?;
        let net = s
            .control_points
            .iter()
            .map(|row| {
                row.iter()
                    .map(|p| {
                        // The verified frame separates x and y into independent
                        // parameters, so the xy Bernstein coefficient is x_i*y_j.
                        let shift = height.shift(I::point(p[axes[0]]), I::point(p[axes[1]]))?;
                        I::point(p[axis])
                            .sub(I::point(origin))?
                            .sub(shift)?
                            .mul(factor)
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()
            .ok()?;
        Some(Self { chart, net })
    }

    pub fn bound(&self, rect: [[f64; 2]; 2]) -> Result<Bound> {
        Ok(self.bound_trimmed(rect)?.0)
    }

    /// Enclose the full integral and the integral over any measurable subset.
    /// Each restricted Bernstein basis is nonnegative and has the same integral.
    pub fn bound_trimmed(&self, rect: [[f64; 2]; 2]) -> Result<(Bound, [f64; 2])> {
        let mut cuts = [[I::point(0.); 2]; 2];
        let mut area = I::point(1.);
        for k in 0..2 {
            let [lo, hi] = rect[k];
            let [a, b] = self.chart[k];
            check(
                a <= lo && lo < hi && hi <= b,
                "Flux rectangle outside the graph chart",
            )?;
            let high = I::point(hi).sub(I::point(a))?;
            cuts[k] = [
                if hi == b {
                    I::point(1.)
                } else {
                    high.div(I::point(b).sub(I::point(a))?)?
                },
                if lo == a {
                    I::point(0.)
                } else {
                    I::point(lo).sub(I::point(a))?.div(high)?
                },
            ];
            area = area.mul(I::point(hi).sub(I::point(lo))?)?;
        }
        let rows = self
            .net
            .iter()
            .map(|row| restrict(row, cuts[1]))
            .collect::<Result<Vec<_>>>()?;
        let mut sum = I::point(0.);
        let mut trimmed_sum = I::point(0.);
        let mut density = [f64::INFINITY, f64::NEG_INFINITY];
        for j in 0..rows[0].len() {
            let column = rows.iter().map(|r| r[j]).collect::<Vec<_>>();
            for v in restrict(&column, cuts[0])? {
                density[0] = density[0].min(v.lo);
                density[1] = density[1].max(v.hi);
                sum = sum.add(v)?;
                trimmed_sum = trimmed_sum.add(I::new(v.lo.min(0.), v.hi.max(0.))?)?;
            }
        }
        let count = (rows.len() * rows[0].len()) as f64;
        let integral = sum.div(I::point(count))?.mul(area)?;
        let trimmed = trimmed_sum.div(I::point(count))?.mul(area)?;
        Ok((
            Bound {
                density,
                integral: [integral.lo, integral.hi],
            },
            [trimmed.lo, trimmed.hi],
        ))
    }
}

// Restrict to [lo,hi] by keeping the left part at hi, then the right part
// at lo/hi. Both splits enclose the exact parameter by outward arithmetic.
fn restrict(line: &[I], [high, low]: [I; 2]) -> Result<Vec<I>> {
    let mut values = line.to_vec();
    for (t, left) in [(high, true), (low, false)] {
        if (left && t.lo == 1. && t.hi == 1.) || (!left && t.lo == 0. && t.hi == 0.) {
            continue;
        }
        let complement = I::point(1.).sub(t)?;
        let mut result = Vec::with_capacity(values.len());
        while !values.is_empty() {
            result.push(if left {
                values[0]
            } else {
                *values.last().unwrap()
            });
            for i in 1..values.len() {
                values[i - 1] = values[i - 1].mul(complement)?.add(values[i].mul(t)?)?;
            }
            values.pop();
        }
        if !left {
            result.reverse();
        }
        values = result;
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimmed_bound_keeps_both_signs_on_a_crossing_graph() {
        let surface = crate::patches::bilinear([
            [[0., 0., -0.5], [0., 1., -0.5]],
            [[1., 0., 0.5], [1., 1., 0.5]],
        ])
        .unwrap();
        let graph = GraphDensity::from_surface(&surface, 2, 0.).unwrap();
        let (full, trimmed) = graph.bound_trimmed([[0., 1.]; 2]).unwrap();
        assert!(full.integral[0] <= 0. && full.integral[1] >= 0.);
        // Selecting just one half of the chart yields +/-1/8.
        assert!(trimmed[0] <= -0.125 && trimmed[1] >= 0.125);
        assert!(trimmed[0] > -0.251 && trimmed[1] < 0.251);
    }

    #[test]
    fn reversed_projection_on_nonunit_chart_encloses_subrectangle_integral() {
        let mut s =
            crate::patches::bilinear([[[0., 0., 0.], [1., 0., 0.]], [[0., 1., 0.], [1., 1., 1.]]])
                .unwrap();
        s.knots_u = vec![2., 2., 4., 4.];
        s.knots_v = vec![1., 1., 5., 5.];
        let g = GraphDensity::from_surface(&s, 2, 0.5).unwrap();
        let bound = g.bound([[2., 3.], [2., 4.]]).unwrap();
        let (_, partial) = g.bound_trimmed([[2., 3.], [2., 4.]]).unwrap();
        assert!(partial[0] <= 0. && partial[1] >= bound.integral[1]);
        assert!(partial[1] < 0.094);
        assert!(bound.density[0] <= 0.125 / 8. && bound.density[1] >= 0.5 / 8.);
        assert!(bound.integral[0] <= 0.09375 && bound.integral[1] >= 0.09375);
        assert!(bound.integral[1] - bound.integral[0] < 1e-12);
        s.weights[1][1] = 2.;
        assert!(GraphDensity::from_surface(&s, 2, 0.5).is_none());
    }
}
