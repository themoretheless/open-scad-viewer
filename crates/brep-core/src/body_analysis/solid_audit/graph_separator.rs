//! A common bilinear height graph separates two open material interiors
//! when every boundary face of each shell lies in its assigned closed side.
use crate::{Model, Surface, face_domain::FaceDomain};
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
type Net = Vec<Vec<Q>>;
type Height = [Q; 4]; // 1, x, y, xy
fn q(x: f64) -> Q {
    Q::from_float(x).expect("validated finite coordinate")
}

fn graph(s: &Surface) -> Option<Height> {
    let p = &s.control_points;
    if (s.degree_u, s.degree_v) != (1, 1)
        || p.len() != 2
        || p[0].len() != 2
        || s.periodic_u
        || s.periodic_v
        || s.weights.iter().flatten().any(|w| *w != s.weights[0][0])
        || (0..2).any(|i| p[i][0][0] != p[i][1][0] || p[0][i][1] != p[1][i][1])
    {
        return None;
    }
    let x = q(p[0][0][0]);
    let y = q(p[0][0][1]);
    let dx = q(p[1][0][0]) - &x;
    let dy = q(p[0][1][1]) - &y;
    if dx.is_zero() || dy.is_zero() {
        return None;
    }
    let z = q(p[0][0][2]);
    let d = (q(p[1][1][2]) - q(p[1][0][2]) - q(p[0][1][2]) + &z) / (&dx * &dy);
    if d.is_zero() {
        return None;
    }
    let b = (q(p[1][0][2]) - &z) / dx - &d * &y;
    let c = (q(p[0][1][2]) - &z) / dy - &d * &x;
    Some([z - &b * &x - &c * &y - &d * &x * &y, b, c, d])
}

fn split(values: &[Q]) -> [Vec<Q>; 2] {
    let mut r = values.to_vec();
    let mut low = Vec::new();
    let mut high = Vec::new();
    while !r.is_empty() {
        low.push(r[0].clone());
        high.push(r.last().unwrap().clone());
        r = r
            .windows(2)
            .map(|w| (&w[0] + &w[1]) / Q::from_integer(2.into()))
            .collect();
    }
    high.reverse();
    [low, high]
}
fn nonnegative(values: &[Q], depth: usize) -> bool {
    if values.iter().all(|v| !v.is_negative()) {
        return true;
    }
    depth > 0
        && !values[0].is_negative()
        && !values.last().unwrap().is_negative()
        && split(values).iter().all(|p| nonnegative(p, depth - 1))
}
fn binomial(n: usize, k: usize) -> i64 {
    (0..k).fold(1, |v, i| v * (n - i) as i64 / (i + 1) as i64)
}
fn edge_side(curve: &nurbs_core::curve::Curve, h: &Height, above: bool) -> bool {
    let d = curve.degree;
    if d > 12
        || curve.periodic
        || curve.control_points.len() != d + 1
        || curve.knots[..=d].iter().any(|k| *k != curve.knots[0])
        || curve.knots[d + 1..]
            .iter()
            .any(|k| *k != curve.knots[d + 1])
    {
        return false;
    }
    let values = (0..=2 * d)
        .map(|k| {
            let mut sum = Q::zero();
            for i in k.saturating_sub(d)..=k.min(d) {
                let j = k - i;
                let a = &curve.control_points[i];
                let b = &curve.control_points[j];
                let gap =
                    q(a[2]) - &h[0] - &h[1] * q(a[0]) - &h[2] * q(a[1]) - &h[3] * q(a[0]) * q(b[1]);
                let scale = Q::new(
                    (binomial(d, i) * binomial(d, j)).into(),
                    binomial(2 * d, k).into(),
                );
                sum += gap * q(curve.weights[i]) * q(curve.weights[j]) * scale;
            }
            if above { sum } else { -sum }
        })
        .collect::<Vec<_>>();
    nonnegative(&values, 8)
}
fn transpose(m: &Net) -> Net {
    (0..m[0].len())
        .map(|j| m.iter().map(|r| r[j].clone()).collect())
        .collect()
}
fn dv(m: &Net) -> Net {
    let degree = Q::from_integer((m[0].len() - 1).into());
    m.iter()
        .map(|row| row.windows(2).map(|p| (&p[1] - &p[0]) * &degree).collect())
        .collect()
}
fn du(m: &Net) -> Net {
    transpose(&dv(&transpose(m)))
}
fn range(m: &Net) -> (&Q, &Q) {
    (
        m.iter().flatten().min().unwrap(),
        m.iter().flatten().max().unwrap(),
    )
}

// An interior minimum has zero gradient and a positive-semidefinite Hessian.
fn excludes_minimum(m: &Net) -> bool {
    let u = du(m);
    let v = dv(m);
    if [&u, &v].iter().any(|n| {
        let (a, b) = range(n);
        a.is_positive() || b.is_negative()
    }) {
        return true;
    }
    if m.len() < 3 || m[0].len() < 3 {
        return false;
    }
    let uu = du(&u);
    let vv = dv(&v);
    let uv = dv(&u);
    let (_, a) = range(&uu);
    let (_, b) = range(&vv);
    let (c, d) = range(&uv);
    if a.is_negative() || b.is_negative() {
        return true;
    }
    let cross = if c.is_positive() {
        c
    } else if d.is_negative() {
        d
    } else {
        return false;
    };
    a * b < cross * cross
}
fn cells(
    m: &Net,
    rect: [[f64; 2]; 2],
    domain: &FaceDomain,
    depth: usize,
    budget: &mut usize,
) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    if m.iter().flatten().all(|v| !v.is_negative()) || excludes_minimum(m) {
        return true;
    }
    if domain
        .classify(rect, 1024)
        .is_ok_and(|r| r.location == nurbs_core::trim_domain::Location::Outside)
    {
        return true;
    }
    if depth == 16 {
        return false;
    }
    let k = depth % 2;
    let [a, b] = rect[k];
    let mid = a / 2. + b / 2.;
    if mid <= a || mid >= b || q(mid) * Q::from_integer(2.into()) != q(a) + q(b) {
        return false;
    }
    let rows = if k == 0 { transpose(m) } else { m.clone() };
    let cuts: Vec<_> = rows.iter().map(|row| split(row)).collect();
    (0..2).all(|side| {
        let part = cuts.iter().map(|v| v[side].clone()).collect();
        let part = if k == 0 { transpose(&part) } else { part };
        let mut bounds = rect;
        bounds[k][1 - side] = mid;
        cells(&part, bounds, domain, depth + 1, budget)
    })
}
// Tensor Bernstein product for the numerator W²(z - h(x,y)). All weights
// are positive, so clearing the denominator preserves both sides of the graph.
fn homogeneous_gap(s: &Surface, h: &Height, above: bool) -> Net {
    let (u, v) = (s.degree_u, s.degree_v);
    let factors = |d| {
        (0..=d)
            .map(|i| {
                (0..=d)
                    .map(|j| {
                        Q::new(
                            (binomial(d, i) * binomial(d, j)).into(),
                            binomial(2 * d, i + j).into(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let (fu, fv) = (factors(u), factors(v));
    let mut out = vec![vec![Q::zero(); 2 * v + 1]; 2 * u + 1];
    let poles: Vec<Vec<_>> = s
        .control_points
        .iter()
        .zip(&s.weights)
        .map(|(r, w)| {
            r.iter()
                .zip(w)
                .map(|(p, w)| {
                    let w = q(*w);
                    [
                        (q(p[2]) - &h[0] - &h[1] * q(p[0]) - &h[2] * q(p[1])) * &w,
                        &h[3] * q(p[0]) * &w,
                        q(p[1]) * &w,
                        w,
                    ]
                })
                .collect()
        })
        .collect();
    for (i, r) in poles.iter().enumerate() {
        for (j, a) in r.iter().enumerate() {
            for (k, row) in poles.iter().enumerate() {
                for (l, b) in row.iter().enumerate() {
                    let term = (&a[0] * &b[3] - &a[1] * &b[2]) * &fu[i][k] * &fv[j][l];
                    if above {
                        out[i + k][j + l] += term;
                    } else {
                        out[i + k][j + l] -= term;
                    }
                }
            }
        }
    }
    out
}
fn gap_coefficients(s: &Surface, h: &Height, above: bool) -> Net {
    let net = &s.control_points;
    // XY product coefficients are pointwise products for functions of separate
    // parameters. A constant coordinate also allows dependence on both clocks.
    let constant = |k: usize| net.iter().flatten().all(|p| p[k] == net[0][0][k]);
    let separable = constant(0)
        || constant(1)
        || (0..2).any(|k| {
            net.iter().all(|r| {
                r.iter()
                    .enumerate()
                    .all(|(j, p)| p[k] == r[0][k] && p[1 - k] == net[0][j][1 - k])
            })
        });
    if !separable || s.weights.iter().flatten().any(|w| *w != s.weights[0][0]) {
        return homogeneous_gap(s, h, above);
    }
    net.iter()
        .map(|row| {
            row.iter()
                .map(|p| {
                    let gap = q(p[2])
                        - &h[0]
                        - &h[1] * q(p[0])
                        - &h[2] * q(p[1])
                        - &h[3] * q(p[0]) * q(p[1]);
                    if above { gap } else { -gap }
                })
                .collect()
        })
        .collect()
}
fn face_side(model: &Model, id: usize, h: &Height, above: bool) -> bool {
    let face = &model.faces[id];
    let s = &face.surface;
    if s.periodic_u
        || s.periodic_v
        || s.degree_u == 0
        || s.degree_v == 0
        || s.degree_u > 8
        || s.degree_v > 8
        || s.weights.iter().flatten().any(|w| *w <= 0.)
        || [(s.degree_u, &s.knots_u), (s.degree_v, &s.knots_v)]
            .iter()
            .any(|(d, k)| {
                k.len() != 2 * (d + 1)
                    || k[..=*d].iter().any(|v| *v != k[0])
                    || k[d + 1..].iter().any(|v| *v != k[d + 1])
            })
    {
        return false;
    }
    let coeff = gap_coefficients(s, h, above);
    if coeff.iter().flatten().all(|v| !v.is_negative()) {
        return true;
    }
    if !std::iter::once(face.outer)
        .chain(face.holes.iter().copied())
        .all(|wire| {
            model.loops[wire]
                .coedges
                .iter()
                .all(|co| edge_side(&model.edges[co.edge].curve, h, above))
        })
    {
        return false;
    }
    let Ok(domain) = FaceDomain::new(model, id, 1e-9) else {
        return false;
    };
    cells(
        &coeff,
        crate::boolean_robustness::surface_uv_domains(s),
        &domain,
        0,
        &mut 1024,
    )
}
pub(super) fn separates(model: &Model, shells: [usize; 2]) -> bool {
    let uses = shells.map(|s| &model.shells[s].faces);
    if uses.iter().any(|s| s.len() > 64) {
        return false;
    }
    let Some(h) = uses[0]
        .iter()
        .filter_map(|a| graph(&model.faces[a.face].surface))
        .find(|a| {
            uses[1]
                .iter()
                .any(|b| graph(&model.faces[b.face].surface).as_ref() == Some(a))
        })
    else {
        return false;
    };
    for shell in shells {
        let Ok(part) = super::isolated_outward_shell(model, shell, false) else {
            return false;
        };
        if !crate::boundary_agreement::verify_exact_active_edges(&part, 1_000_000)
            .is_ok_and(|a| a.all_equal && a.all_joins_exact)
            || !crate::face_domain::audit_active_trim_regions(&part, 1e-9, 1000, 10000, 100000)
                .is_ok_and(|r| r.all_valid)
        {
            return false;
        }
    }
    [true, false].into_iter().any(|above| {
        uses.iter().enumerate().all(|(side, s)| {
            s.iter()
                .all(|u| face_side(model, u.face, &h, above ^ (side != 0)))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_height_gap_matches_independent_homogeneous_evaluation() {
        let surface = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 2.], vec![0.5, 1., -1.]],
                vec![vec![1., 0.25, 1.], vec![2., 2., 3.]],
            ],
            weights: vec![vec![1., 2.], vec![3., 0.5]],
            periodic_u: false,
            periodic_v: false,
        };
        let h = [q(0.5), q(-0.25), q(2.), q(0.75)];
        let net = gap_coefficients(&surface, &h, true);
        let eval = |row: &[Q], t: &Q| {
            let mut r = row.to_vec();
            while r.len() > 1 {
                r = r.windows(2).map(|p| &p[0] + t * (&p[1] - &p[0])).collect();
            }
            r[0].clone()
        };
        for u in [0., 0.25, 1.].map(q) {
            for v in [0., 0.5, 1.].map(q) {
                let coord = |k: usize| {
                    let rows = (0..2)
                        .map(|i| {
                            eval(
                                &(0..2)
                                    .map(|j| {
                                        q(surface.weights[i][j])
                                            * if k == 3 {
                                                q(1.)
                                            } else {
                                                q(surface.control_points[i][j][k])
                                            }
                                    })
                                    .collect::<Vec<_>>(),
                                &v,
                            )
                        })
                        .collect::<Vec<_>>();
                    eval(&rows, &u)
                };
                let [x, y, z, w] = [0, 1, 2, 3].map(coord);
                let exact =
                    z * &w - &h[0] * &w * &w - &h[1] * &x * &w - &h[2] * &y * &w - &h[3] * x * y;
                assert_eq!(
                    eval(&net.iter().map(|row| eval(row, &v)).collect::<Vec<_>>(), &u),
                    exact
                );
            }
        }
    }
    #[test]
    fn strictly_positive_rim_does_not_hide_a_negative_interior_minimum() {
        let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let domain = FaceDomain::new(&model, 0, 1e-9).unwrap();
        let uv = crate::boolean_robustness::surface_uv_domains(&model.faces[0].surface);
        let square = [0.25, -0.25, 0.25]; // coefficients of (u-1/2)^2
        for (offset, expected) in [(-0.0625, false), (0.0625, true)] {
            let net = square
                .iter()
                .map(|x| square.iter().map(|y| q(x + y + offset)).collect())
                .collect();
            assert_eq!(cells(&net, uv, &domain, 0, &mut 1024), expected);
        }
    }
}
