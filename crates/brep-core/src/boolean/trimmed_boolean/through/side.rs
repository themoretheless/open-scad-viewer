//! On which side of a whole sphere, cylinder, cone or torus a patch lies. The equation of
//! the figure along a rational patch is a polynomial, and its Bernstein coefficients bound
//! it: a patch that joins the figure smoothly is told from one that goes through it.
use super::super::patches::Patch;
use super::*;

const DEEPEST: usize = 10;
const PIECES: usize = 512;

/// Coefficients of a polynomial in two parameters.
#[derive(Clone)]
struct Form(Vec<Vec<f64>>);

fn binomials(n: usize) -> Vec<f64> {
    let mut row = vec![1.];
    for k in 0..n {
        row.push(row[k] * (n - k) as f64 / (k + 1) as f64);
    }
    row
}

impl Form {
    fn of(net: &[Vec<[f64; 4]>], by: V3, own: f64) -> Self {
        let at = |p: &[f64; 4]| by[0] * p[0] + by[1] * p[1] + by[2] * p[2] + own * p[3];
        Self(net.iter().map(|r| r.iter().map(at).collect()).collect())
    }

    fn times(&self, other: &Self) -> Self {
        let size = |f: &Self| [f.0.len() - 1, f.0[0].len() - 1];
        let ([a, b], [c, d]) = (size(self), size(other));
        let [ka, kb, kc, kd] = [a, b, c, d].map(binomials);
        let [all_u, all_v] = [a + c, b + d].map(binomials);
        let mut out = vec![vec![0.; b + d + 1]; a + c + 1];
        for i in 0..=a {
            for j in 0..=b {
                let own = self.0[i][j] * ka[i] * kb[j];
                for k in 0..=c {
                    for l in 0..=d {
                        out[i + k][j + l] += own * other.0[k][l] * kc[k] * kd[l];
                    }
                }
            }
        }
        for (row, by) in out.iter_mut().zip(&all_u) {
            for (x, also) in row.iter_mut().zip(&all_v) {
                *x /= by * also;
            }
        }
        Self(out)
    }

    fn plus(&self, other: &Self, by: f64) -> Self {
        let rows = self.0.iter().zip(&other.0);
        Self(
            rows.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a + by * b).collect())
                .collect(),
        )
    }

    fn turned(&self) -> Self {
        let columns = 0..self.0[0].len();
        Self((columns.map(|j| self.0.iter().map(|r| r[j]).collect())).collect())
    }

    fn halves(&self) -> [Self; 2] {
        let parts: Vec<[Vec<f64>; 2]> = (self.0.iter())
            .map(|r| {
                let mut row = r.clone();
                let (mut first, mut second) = (vec![row[0]], vec![row[row.len() - 1]]);
                while row.len() > 1 {
                    row = row.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
                    first.push(row[0]);
                    second.push(row[row.len() - 1]);
                }
                second.reverse();
                [first, second]
            })
            .collect();
        [0, 1].map(|k| Self(parts.iter().map(|p| p[k].clone()).collect()))
    }

    /// Whether a value beyond the slack is taken on the negative and on the positive side,
    /// and whether no value can be.
    fn signs(&self, slack: f64) -> ([bool; 2], [bool; 2]) {
        let (n, m) = (self.0.len() - 1, self.0[0].len() - 1);
        let corners = [self.0[0][0], self.0[0][m], self.0[n][0], self.0[n][m]];
        let all = || self.0.iter().flatten();
        (
            [
                corners.iter().any(|x| *x < -slack),
                corners.iter().any(|x| *x > slack),
            ],
            [all().all(|x| *x >= -slack), all().all(|x| *x <= slack)],
        )
    }
}

/// The equation of a figure along a patch, and the change of it over a millimetre.
fn equation(figure: &AnalyticPrimitive, net: &[Vec<[f64; 4]>]) -> Option<(Form, f64)> {
    let weight = Form::of(net, [0.; 3], 1.);
    let square = weight.times(&weight);
    let from = |c: &V3, way: V3| Form::of(net, way, -dot(way, *c));
    let far = |c: &V3| {
        let [x, y, z] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|w| {
            let along = from(c, w);
            along.times(&along)
        });
        x.plus(&y, 1.).plus(&z, 1.)
    };
    let aside = |c: &V3, axis: &V3| {
        let along = from(c, *axis);
        far(c).plus(&along.times(&along), -1.)
    };
    Some(match figure {
        AnalyticPrimitive::Plane { .. } => return None,
        AnalyticPrimitive::Sphere { center, radius } => {
            (far(center).plus(&square, -radius * radius), 2. * radius)
        }
        AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius,
        } => (
            aside(point, axis).plus(&square, -radius * radius),
            2. * radius,
        ),
        AnalyticPrimitive::Cone {
            apex,
            axis,
            half_angle,
        } => {
            let along = from(apex, *axis);
            // The other nappe is not a part of the face.
            if along.signs(0.).0[0] {
                return None;
            }
            let steep = half_angle.tan().powi(2);
            let form = aside(apex, axis).plus(&along.times(&along), -steep);
            (form, 0.)
        }
        AnalyticPrimitive::Torus {
            center,
            axis,
            major_radius: major,
            minor_radius: minor,
        } => {
            if minor >= major {
                return None;
            }
            let sum = far(center).plus(&square, major * major - minor * minor);
            let wide = aside(center, axis).times(&square);
            let form = sum.times(&sum).plus(&wide, -4. * major * major);
            (form, 8. * major * minor * (major - minor))
        }
    })
}

/// Whether all patches lie on one side of a figure, up to the tolerance.
pub(super) fn one_sided(figure: &AnalyticPrimitive, patches: &[Patch], tolerance: f64) -> bool {
    let mut open = Vec::new();
    for patch in patches {
        let net = patch.net();
        let least = net.iter().flatten().fold(f64::INFINITY, |m, p| m.min(p[3]));
        let Some((form, slope)) = equation(figure, net) else {
            return false;
        };
        let power = if matches!(figure, AnalyticPrimitive::Torus { .. }) {
            4
        } else {
            2
        };
        let slack = (tolerance * slope).max(tolerance * tolerance) * least.powi(power);
        open.push((form, slack, 0));
    }
    let (mut taken, mut seen) = ([false; 2], 0);
    let mut sides = [true; 2];
    while let Some((form, slack, depth)) = open.pop() {
        let (some, none) = form.signs(slack);
        taken = [0, 1].map(|k| taken[k] || some[k]);
        if taken == [true; 2] {
            return false;
        }
        // Within the slack a piece is on both sides.
        if none[0] || none[1] {
            sides = [0, 1].map(|k| sides[k] && none[k]);
            if sides == [false; 2] {
                return false;
            }
            continue;
        }
        seen += 1;
        if depth == DEEPEST || seen == PIECES {
            return false;
        }
        let parts = if depth % 2 == 0 {
            form.halves()
        } else {
            form.turned().halves().map(|f| f.turned())
        };
        open.extend(parts.map(|part| (part, slack, depth + 1)));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::super::patches::patches;
    use super::*;

    fn wall(model: &Model, bent: bool) -> Vec<Patch> {
        let face = (model.faces.iter())
            .find(|f| (f.surface.degree_u.max(f.surface.degree_v) > 1) == bent)
            .unwrap();
        let s = &face.surface;
        let ends = |k: &[f64], d: usize| [k[d], k[k.len() - 1 - d]];
        patches(
            s,
            [ends(&s.knots_u, s.degree_u), ends(&s.knots_v, s.degree_v)],
        )
        .unwrap()
    }

    #[test]
    fn a_smooth_joint_is_beside_and_a_section_is_not() {
        let (up, tolerance) = ([0., 0., 1.], 1e-6);
        let side = wall(&crate::analytic::cylinder(5., 8.).unwrap(), true);
        let ball = |z: f64, radius: f64| AnalyticPrimitive::Sphere {
            center: [0., 0., z],
            radius,
        };
        let ring = |z: f64, major_radius: f64, minor_radius: f64| AnalyticPrimitive::Torus {
            center: [0., 0., z],
            axis: up,
            major_radius,
            minor_radius,
        };
        // Balls and rings of a round touch the wall along its end.
        for figure in [
            ball(0., 5.),
            ball(8., 5.),
            ring(8., 4., 1.),
            ring(0., 7., 2.),
        ] {
            assert!(one_sided(&figure, &side, tolerance), "{figure:?}");
        }
        for figure in [
            ball(0., 5.1),
            ball(8., 5.001),
            ring(8., 4., 1.001),
            ring(4., 7., 2.1),
        ] {
            assert!(!one_sided(&figure, &side, tolerance), "{figure:?}");
        }
        // A cone about the same axis that only reaches the edge of the wall.
        let cone = |apex: f64| AnalyticPrimitive::Cone {
            apex: [0., 0., apex],
            axis: up,
            half_angle: std::f64::consts::FRAC_PI_4,
        };
        assert!(one_sided(&cone(-5.), &side, tolerance));
        assert!(!one_sided(&cone(-4.), &side, tolerance));
    }
}
