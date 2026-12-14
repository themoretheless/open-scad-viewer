//! Exact carrier correspondence in independently normalized parameter domains.
//! The orientation trial only permutes original controls and negates reversed
//! knots. Translation and scaling stay in the exact basis identity predicate.
use crate::analysis::surface_tensor_identity::{self, Work};
use crate::exact_products::sum_sign;
use crate::{Result, check, surface::Surface};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UvEquivalence {
    pub transpose: bool,
    pub reverse_u: bool,
    pub reverse_v: bool,
    pub opposite_normals: bool,
}

#[derive(Clone, Debug)]
pub struct EquivalenceReport {
    pub mapping: Option<UvEquivalence>,
    pub cells: usize,
    pub exact_work: u64,
}

fn domains(s: &Surface) -> Option<[[f64; 2]; 2]> {
    Some([
        [
            *s.knots_u.get(s.degree_u)?,
            *s.knots_u.get(s.control_points.len())?,
        ],
        [
            *s.knots_v.get(s.degree_v)?,
            *s.knots_v.get(s.control_points.first()?.len())?,
        ],
    ])
}

fn transfer(t: f64, [a, b]: [f64; 2], [c, d]: [f64; 2]) -> Option<f64> {
    if t == a {
        return Some(c);
    }
    if t == b {
        return Some(d);
    }
    if a >= b {
        return None;
    }
    if a == c && b == d {
        return Some(t);
    }
    let q = Q::from_float;
    (q(c)? + (q(t)? - q(a)?) * (q(d)? - q(c)?) / (q(b)? - q(a)?))
        .to_f64()
        .filter(|x| x.is_finite())
}

impl UvEquivalence {
    fn map(
        self,
        source: &Surface,
        target: &Surface,
        p: [f64; 2],
        inverse: bool,
    ) -> Option<[f64; 2]> {
        let (from, to) = (domains(source)?, domains(target)?);
        let mut result = [0.; 2];
        for (i, reverse) in [self.reverse_u, self.reverse_v].into_iter().enumerate() {
            let j = i ^ usize::from(self.transpose);
            let (s, t) = if inverse { (i, j) } else { (j, i) };
            let [x, y] = to[t];
            result[t] = transfer(p[s], from[s], if reverse { [y, x] } else { [x, y] })?;
        }
        Some(result)
    }
    pub fn second_to_first(self, second: &Surface, first: &Surface, uv: [f64; 2]) -> [f64; 2] {
        self.map(second, first, uv, false).unwrap_or([f64::NAN; 2])
    }
    pub fn first_to_second(self, first: &Surface, second: &Surface, uv: [f64; 2]) -> [f64; 2] {
        self.map(first, second, uv, true).unwrap_or([f64::NAN; 2])
    }
    fn apply(self, source: &Surface) -> Result<Surface> {
        let mut s = if self.transpose {
            crate::core::surface_transpose::transpose(source)?
        } else {
            source.clone()
        };
        for (k, rev) in [self.reverse_u, self.reverse_v].into_iter().enumerate() {
            if !rev {
                continue;
            }
            let knots = if k == 0 {
                s.control_points.reverse();
                s.weights.reverse();
                &mut s.knots_u
            } else {
                for row in &mut s.control_points {
                    row.reverse();
                }
                for row in &mut s.weights {
                    row.reverse();
                }
                &mut s.knots_v
            };
            knots.reverse();
            for t in knots {
                *t = -*t;
            }
        }
        s.validate()?;
        Ok(s)
    }
}

fn clamped(s: &Surface) -> bool {
    [
        (&s.knots_u, s.degree_u, s.weights.len()),
        (&s.knots_v, s.degree_v, s.weights[0].len()),
    ]
    .iter()
    .all(|&(k, p, n)| k[..=p].iter().all(|t| *t == k[p]) && k[n..].iter().all(|t| *t == k[n]))
}

fn corners_match(a: &Surface, b: &Surface) -> bool {
    let corner = |s: &Surface, i, j| [i * (s.weights.len() - 1), j * (s.weights[0].len() - 1)];
    [0, 1].into_iter().all(|i| {
        [0, 1].into_iter().all(|j| {
            let [p, q] = corner(a, i, j);
            let [r, t] = corner(b, i, j);
            a.control_points[p][q] == b.control_points[r][t]
        })
    })
}

fn basis(x: &[f64], y: &[f64], p: usize, n: usize) -> bool {
    if x == y {
        return true;
    }
    if x.len() != y.len() {
        return false;
    }
    let (a, b, c, d) = (x[p], x[n], y[p], y[n]);
    x.iter()
        .zip(y)
        .all(|(&u, &v)| sum_sign(&[(u, d), (-u, c), (-a, d), (-v, b), (v, a), (c, b)]).is_eq())
}

fn same_coefficients(a: &Surface, b: &Surface) -> bool {
    if a.degree_u != b.degree_u || a.degree_v != b.degree_v || a.control_points != b.control_points
    {
        return false;
    }
    if !basis(&a.knots_u, &b.knots_u, a.degree_u, a.weights.len())
        || !basis(&a.knots_v, &b.knots_v, a.degree_v, a.weights[0].len())
    {
        return false;
    }
    let (u, v) = (a.weights[0][0], b.weights[0][0]);
    a.weights
        .iter()
        .flatten()
        .zip(b.weights.iter().flatten())
        .all(|(&x, &y)| sum_sign(&[(x, v), (-y, u)]).is_eq())
}

/// Compare original homogeneous tensor maps. Failure to find a map is not
/// proof of different geometric images. General rational reparameterizations
/// and periodic phase shifts need distinct certificates.
pub fn compare_parameterizations(
    a: &Surface,
    b: &Surface,
    max_cells: usize,
    max_exact_work: u64,
) -> Result<EquivalenceReport> {
    a.validate()?;
    b.validate()?;
    check(
        max_cells <= 1_000_000 && max_exact_work <= cad_predicates::MAX_WORK,
        "Invalid UV equivalence work budget",
    )?;
    let mut work = Work {
        cells: 0,
        exact_work: 0,
    };
    let mut mapping = None;
    let cost =
        |s: &Surface| s.weights.len() * s.weights[0].len() + s.knots_u.len() + s.knots_v.len();
    let charge = cost(a).saturating_add(cost(b));
    let corners = clamped(a) && clamped(b);
    'orientations: for transpose in [false, true] {
        for reverse_u in [false, true] {
            for reverse_v in [false, true] {
                if charge > max_cells - work.cells {
                    break 'orientations;
                }
                work.cells += charge;
                let candidate = UvEquivalence {
                    transpose,
                    reverse_u,
                    reverse_v,
                    opposite_normals: transpose ^ reverse_u ^ reverse_v,
                };
                let mapped = candidate.apply(b)?;
                if mapped.periodic_u != a.periodic_u
                    || mapped.periodic_v != a.periodic_v
                    || (corners && !corners_match(a, &mapped))
                {
                    continue;
                }
                if same_coefficients(a, &mapped)
                    || surface_tensor_identity::query(
                        &[a, &mapped],
                        None,
                        &mut work,
                        max_cells,
                        max_exact_work,
                    )
                {
                    mapping = Some(candidate);
                    break 'orientations;
                }
            }
        }
    }
    Ok(EquivalenceReport {
        mapping,
        cells: work.cells,
        exact_work: work.exact_work,
    })
}

pub fn certify_nurbs_uv_equivalence(a: &Surface, b: &Surface) -> Option<UvEquivalence> {
    compare_parameterizations(a, b, 1_000_000, cad_predicates::MAX_WORK)
        .ok()?
        .mapping
}
