//! Exact intersection of the *stored* tensor patches with the stored
//! rectangular plane. No angle, inferred radius, or fitted apex is used
//! to decide incidence or root multiplicity.
use crate::Model;
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};

use super::super::plane_equation::{Equation, P};

/// After s = u/(1-u), the Bernstein polynomial has numerator
/// a + 2 b s + c s². Classify on exact signs. Only the reported UV
/// positions of separated simple roots are rounded to binary64.
fn roots([a, b, c]: [Q; 3]) -> Option<Vec<(f64, u32)>> {
    if a.is_zero() && b.is_zero() && c.is_zero() {
        return None;
    }
    let mut out = Vec::new();
    if a.is_zero() || c.is_zero() {
        if a.is_zero() {
            out.push((0., if b.is_zero() { 2 } else { 1 }));
        }
        if c.is_zero() {
            out.push((1., if b.is_zero() { 2 } else { 1 }));
        }
        if !b.is_zero() {
            let two_b = &b + &b;
            if a.is_zero() && !c.is_zero() && b.is_positive() != c.is_positive() {
                out.push(((&two_b / (&two_b - &c)).to_f64()?, 1));
            }
            if c.is_zero() && !a.is_zero() && a.is_positive() != b.is_positive() {
                out.push(((&a / (&a - two_b)).to_f64()?, 1));
            }
        }
    } else {
        let d = &b * &b - &a * &c;
        let same = a.is_positive() == c.is_positive();
        if d.is_negative() || same && (b.is_zero() || a.is_positive() == b.is_positive()) {
            return Some(out);
        }
        if d.is_zero() {
            out.push(((&a / (&a - &b)).to_f64()?, 2));
        } else {
            // Both non-cancelling divisions use the same large numerator.
            let scale = a.abs().max(b.abs()).max(c.abs());
            let (a, b, c) = (
                (a / &scale).to_f64()?,
                (b / &scale).to_f64()?,
                (c / &scale).to_f64()?,
            );
            let disc = (d / (&scale * &scale)).to_f64()?;
            if disc <= 0. || a == 0. || c == 0. {
                return None;
            }
            let q = -b - disc.sqrt().copysign(b);
            if q.is_sign_positive() == c.is_sign_positive() {
                out.push((q / (q + c), 1));
            }
            if a.is_sign_positive() == q.is_sign_positive() {
                out.push((a / (a + q), 1));
            }
            if out.len() != if same { 2 } else { 1 } {
                return None;
            }
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    Some(out)
}

pub(super) struct Generator {
    pub owners: Vec<(usize, f64)>,
    pub multiplicity: u32,
}

/// For each side the signed projective plane numerator must have the
/// form F(u) * ((1-v) + k v), k>0. With a real pole one row vanishes
/// identically and the common zero is retained separately. Reject a
/// recognition-band snap of a nonzero ring or an approximate factor.
pub(super) fn generators(
    plane: &Model,
    model: &Model,
    sides: [usize; 4],
    collapsed: Option<usize>,
    tolerance: f64,
) -> Option<Vec<Generator>> {
    let equation = Equation::new(plane)?;
    let mut rows = Vec::new();
    let pole = collapsed.map(|j| &model.faces[sides[0]].surface.control_points[0][j]);
    for (i, &index) in sides.iter().enumerate() {
        let s = &model.faces[index].surface;
        let next = &model.faces[sides[(i + 1) % 4]].surface;
        if s.degree_u != 2
            || s.degree_v != 1
            || s.knots_u != [0., 0., 0., 1., 1., 1.]
            || s.knots_v != [0., 0., 1., 1.]
            || s.control_points[2] != next.control_points[0]
        {
            return None;
        }
        let mut poly = P::default();
        let mut ratio = None;
        for (j, value) in poly.iter_mut().enumerate() {
            let p = &s.control_points[j];
            let w = &s.weights[j];
            if w[0] != w[1] || w[0] <= 0. {
                return None;
            }
            let first = usize::from(collapsed == Some(0));
            let a = equation.eval(&p[first])?;
            let b = equation.eval(&p[1 - first])?;
            if let Some(pole) = pole {
                if !b.is_zero() || pole != &p[1 - first] {
                    return None;
                }
            } else if a.is_zero() {
                if !b.is_zero() {
                    return None;
                }
            } else {
                let k = b / &a;
                if !k.is_positive() || ratio.as_ref().is_some_and(|v| v != &k) {
                    return None;
                }
                ratio = Some(k);
            }
            *value = a * Q::from_float(w[0])?;
        }
        let at_start = poly[0].is_zero();
        let at_end = poly[2].is_zero();
        let row = roots(poly)?;
        let separation = tolerance.max(64. * f64::EPSILON);
        if row.iter().any(|&(u, _)| {
            !(0.0..=1.).contains(&u)
                || (u < separation && !(at_start && u == 0.))
                || (u > 1. - separation && !(at_end && u == 1.))
        }) || row.windows(2).any(|w| w[1].0 - w[0].0 <= separation)
        {
            return None;
        }
        rows.push(row);
    }
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        for &(u, multiplicity) in row {
            if u == 1. {
                continue;
            }
            let mut owners = vec![(sides[i], u)];
            if u == 0. {
                let prev = (i + 3) % 4;
                if rows[prev].last() != Some(&(1., multiplicity)) {
                    return None;
                }
                owners.push((sides[prev], 1.));
            }
            out.push(Generator {
                owners,
                multiplicity,
            });
        }
    }
    Some(out)
}
