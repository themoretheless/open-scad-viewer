//! Injectivity of tensor Bezier strips with positive product weights. A
//! projection first determines one coordinate independently of the other.
//! After fixing it, the second projection is a strictly ordered rational
//! Bernstein polynomial on every span. End derivatives may vanish.
use super::*;
use crate::exact_products::sum_sign;
use std::cmp::Ordering;

const DIRECTIONS: [[f64; 3]; 9] = [
    [1., 0., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [1., 1., 0.],
    [1., -1., 0.],
    [1., 0., 1.],
    [1., 0., -1.],
    [0., 1., 1.],
    [0., 1., -1.],
];

struct Work<'a> {
    used: &'a mut usize,
    max: usize,
}

impl Work<'_> {
    fn charge(&mut self) -> Option<()> {
        if *self.used >= self.max {
            return None;
        }
        *self.used += 1;
        Some(())
    }
    fn compare(&mut self, p: &[f64], q: &[f64], [x, y, z]: [f64; 3]) -> Option<Ordering> {
        self.charge()?;
        Some(sum_sign(&[
            (p[0], x),
            (p[1], y),
            (p[2], z),
            (-q[0], x),
            (-q[1], y),
            (-q[2], z),
        ]))
    }
}

/// Each nonempty knot interval must already be a Bezier cell. Do not round
/// new controls by knot insertion in this original-net predicate.
fn bezier_chain(knots: &[f64], degree: usize, count: usize, work: &mut Work<'_>) -> Option<()> {
    if degree == 0 || !(count - 1).is_multiple_of(degree) {
        return None;
    }
    for i in 0..knots.len() {
        work.charge()?;
        let breakpoint = i > degree && i <= count && (i - 1).is_multiple_of(degree);
        if i > 0
            && if breakpoint {
                knots[i] <= knots[i - 1]
            } else {
                knots[i] != knots[i - 1]
            }
        {
            return None;
        }
    }
    Some(())
}

/// In one span, t(1-t) W² f' is a sum over i>j of
/// (i-j) w_i w_j B_i B_j (p_i-p_j). Thus weakly ordered controls, at least
/// one strict per span, make the scalar function strictly monotone. Product
/// weights ensure that collapsing the other parameter takes the *same*
/// positive combination of each row, preserving all those inequalities.
fn ordered(
    s: &Surface,
    axis: usize,
    direction: [f64; 3],
    independent: bool,
    work: &mut Work<'_>,
) -> Option<bool> {
    let n = [s.control_points.len(), s.control_points[0].len()];
    let degree = [s.degree_u, s.degree_v][axis];
    let pole = |i: usize, j: usize| {
        if axis == 0 {
            &s.control_points[i][j]
        } else {
            &s.control_points[j][i]
        }
    };
    let sign = work.compare(pole(0, 0), pole(n[axis] - 1, 0), direction)?;
    if sign.is_eq() {
        return Some(false);
    }
    for j in 0..n[1 - axis] {
        let mut strict = false;
        for i in 0..n[axis] {
            if independent && j > 0 && !work.compare(pole(i, 0), pole(i, j), direction)?.is_eq() {
                return Some(false);
            }
            if i == 0 {
                continue;
            }
            let order = work.compare(pole(i - 1, j), pole(i, j), direction)?;
            if !order.is_eq() && order != sign {
                return Some(false);
            }
            strict |= order == sign;
            if i % degree == 0 {
                if !strict {
                    return Some(false);
                }
                strict = false;
            }
        }
    }
    Some(true)
}

pub(super) fn certify(s: &Surface, used: &mut usize, max: usize) -> Option<[[f64; 3]; 2]> {
    if s.periodic_u || s.periodic_v {
        return None;
    }
    let mut work = Work { used, max };
    let w = &s.weights;
    bezier_chain(&s.knots_u, s.degree_u, w.len(), &mut work)?;
    bezier_chain(&s.knots_v, s.degree_v, w[0].len(), &mut work)?;
    for row in &w[1..] {
        for j in 1..row.len() {
            work.charge()?;
            if !sum_sign(&[(row[j], w[0][0]), (-row[0], w[0][j])]).is_eq() {
                return None;
            }
        }
    }
    for axis in 0..2 {
        for first in DIRECTIONS {
            if ordered(s, axis, first, true, &mut work)? {
                for second in DIRECTIONS {
                    if ordered(s, 1 - axis, second, false, &mut work)? {
                        return Some(if axis == 0 {
                            [first, second]
                        } else {
                            [second, first]
                        });
                    }
                }
                break;
            }
        }
    }
    None
}
