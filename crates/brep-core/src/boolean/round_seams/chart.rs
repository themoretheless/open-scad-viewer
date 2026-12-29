//! A part of a sphere seen from the pole across: circles stay circles and the trim curve
//! of every rational curve is exact, also through the pole in the middle.
use super::*;
use nurbs_core::curve_surface_agreement::{Status, verify};
use nurbs_core::surface::Surface;

/// How far from the middle a chart goes; the equator lies at one.
const FAR: f64 = 4.;

/// The share of the tolerance by which an edge may miss the border of its chart.
pub(super) const CLOSE: f64 = 0.01;

/// The rectangle of a chart with parameters from zero to one.
pub(super) struct Chart {
    center: V3,
    radius: f64,
    /// Along both parameters and out of the sphere in the middle.
    axes: [V3; 3],
    /// From the first to the last parameter; the first runs back for a normal inwards.
    ranges: [[f64; 2]; 2],
}

/// The middle of the chart that a patch was made from.
pub(super) fn middle(surface: &Surface, center: V3) -> Option<V3> {
    let (net, w) = (&surface.control_points, &surface.weights);
    if net.len() != 3 || net[0].len() != 3 || surface.degree_u != 2 || surface.degree_v != 2 {
        return None;
    }
    // Every line of a chart meets the pole across at its infinite parameter.
    let far = |at: &dyn Fn(usize) -> [usize; 2]| -> Option<V3> {
        let mut sum = [0.; 4];
        for (k, share) in [1., -2., 1.].into_iter().enumerate() {
            let [i, j] = at(k);
            let p = xyz(&net[i][j]);
            for (axis, x) in p.into_iter().chain([1.]).enumerate() {
                sum[axis] += share * x * w[i][j];
            }
        }
        (sum[3].abs() > 1e-9 * w[0][0]).then(|| [0, 1, 2].map(|k| sum[k] / sum[3]))
    };
    let all = [
        far(&|k| [k, 0]),
        far(&|k| [k, 2]),
        far(&|k| [0, k]),
        far(&|k| [2, k]),
    ];
    let [Some(a), Some(b), Some(c), Some(d)] = all else {
        return None;
    };
    let near = 1e-6 * norm(sub(a, center));
    ([b, c, d].iter().all(|p| norm(sub(*p, a)) <= near)).then(|| unit(sub(center, a)))?
}

impl Chart {
    /// The chart of loops given by angles around an axis and angles above its equator.
    pub(super) fn around(
        center: V3,
        radius: f64,
        [x, y, axis]: [V3; 3],
        outward: bool,
        loops: &[Vec<Step>],
        near: f64,
    ) -> Option<Self> {
        let all = || loops.iter().flatten().flat_map(|s| &s.track);
        let (low, high) = all().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p[1]), b.max(p[1]))
        });
        let axes = if low + high < 0. {
            [x, scale(y, -1.), scale(axis, -1.)]
        } else {
            [x, y, axis]
        };
        let mut out = Self {
            center,
            radius,
            axes,
            ranges: [[0., 1.]; 2],
        };
        let mut ranges = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        let mut corners = ranges;
        for step in loops.iter().flatten() {
            let last = step.track.len() - 1;
            for (i, &[angle, h]) in step.track.iter().enumerate() {
                let ray = add(scale(x, angle.cos()), scale(y, angle.sin()));
                let at = add(scale(ray, h.cos()), scale(axis, h.sin()));
                let at = out.flat(at)?;
                for k in 0..2 {
                    let wider = |[a, b]: [f64; 2]| [a.min(at[k]), b.max(at[k])];
                    ranges[k] = wider(ranges[k]);
                    if i == 0 || i == last {
                        corners[k] = wider(corners[k]);
                    }
                }
            }
        }
        // A curve that bulges past the corners may go on between the places seen.
        for k in 0..2 {
            let ([a, b], [c, d]) = (ranges[k], corners[k]);
            let (more, small) = (0.05 * (b - a), 1e-9 * (b - a));
            let whole = |x: f64| {
                if (x - x.round()).abs() * radius < near {
                    x.round()
                } else {
                    x
                }
            };
            out.ranges[k] = [
                if a < c - small { a - more } else { whole(c) },
                if b > d + small { b + more } else { whole(d) },
            ];
            let [a, b] = out.ranges[k];
            if b - a < 1e-6 || a < -FAR || b > FAR {
                return None;
            }
        }
        if !outward {
            out.ranges[0].reverse();
        }
        Some(out)
    }

    /// The place of a direction in the chart.
    fn flat(&self, d: V3) -> Option<[f64; 2]> {
        let [x, y, z] = self.axes.map(|a| dot(a, d));
        (z > -0.999).then_some([x / (1. + z), y / (1. + z)])
    }

    /// The trim curve of a curve on the sphere, proven on the whole edge.
    pub(super) fn trim(
        &self,
        curve: &Curve,
        surface: &Surface,
        tolerance: f64,
    ) -> Result<Option<Curve>> {
        let small = CLOSE * tolerance / self.radius;
        let mut out = curve.clone();
        for (p, w) in out.control_points.iter_mut().zip(&mut out.weights) {
            let d = scale(sub(xyz(p), self.center), 1. / self.radius);
            let [x, y, z] = self.axes.map(|a| dot(a, d));
            if 1. + z <= 1e-3 {
                return Ok(None);
            }
            *w *= 1. + z;
            let at = [x / (1. + z), y / (1. + z)];
            *p = [0, 1]
                .map(|k| {
                    let [a, b] = self.ranges[k];
                    let u = (at[k] - a) / (b - a);
                    // Rounding does not take a trim curve over the edge of its surface.
                    let end = u.clamp(0., 1.).round();
                    if (u - end).abs() * (b - a).abs() < small {
                        end
                    } else {
                        u
                    }
                })
                .to_vec();
        }
        let proof = verify(curve, &out, surface, false, 0.5 * tolerance, 4096)?;
        Ok((proof.status == Status::WithinTolerance).then_some(out))
    }

    pub(super) fn surface(&self) -> Surface {
        // Two spans where the middle lies inside keep every weight at one or more.
        let ranges = self.ranges.map(|[a, b]| {
            if a * b < 0. {
                vec![[a, 0.], [0., b]]
            } else {
                vec![[a, b]]
            }
        });
        // Factors of 1, x and x x over all spans.
        let factors = [0, 1].map(|k: usize| {
            let mut out: Vec<[f64; 2]> = Vec::new();
            for [a, b] in &ranges[k] {
                let start = usize::from(!out.is_empty());
                let three = [[*a, a * a], [0.5 * (a + b), a * b], [*b, b * b]];
                out.extend(&three[start..]);
            }
            out
        });
        let knots = [0, 1].map(|k| {
            let [a, b] = self.ranges[k];
            let inner = if ranges[k].len() == 2 {
                vec![-a / (b - a); 2]
            } else {
                Vec::new()
            };
            [vec![0.; 3], inner, vec![1.; 3]].concat()
        });
        let mut control_points = Vec::new();
        let mut weights = Vec::new();
        for [x, xx] in &factors[0] {
            let (mut row, mut own) = (Vec::new(), Vec::new());
            for [y, yy] in &factors[1] {
                let w = 1. + xx + yy;
                let d = [2. * x, 2. * y, 1. - xx - yy].map(|c| self.radius * c / w);
                let p = (0..3).fold(self.center, |p, k| add(p, scale(self.axes[k], d[k])));
                row.push(p.map(|x| x + 0.).to_vec());
                own.push(w);
            }
            control_points.push(row);
            weights.push(own);
        }
        let [knots_u, knots_v] = knots;
        Surface {
            degree_u: 2,
            degree_v: 2,
            knots_u,
            knots_v,
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        }
    }
}
