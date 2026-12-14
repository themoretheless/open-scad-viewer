//! Divide the exact height difference by rational lines. A line inferred
//! from two cross sections is used only if polynomial division has zero
//! remainder. The residual is constant or a root-free univariate factor.
use super::{Line, Poly, Q, error, require, zero};
use crate::Result;
use num_traits::{One, Signed, Zero};

fn sqrt(x: &Q) -> Option<Q> {
    if x.is_negative() {
        return None;
    }
    let a = x.numer().sqrt();
    let b = x.denom().sqrt();
    (&a * &a == *x.numer() && &b * &b == *x.denom()).then(|| Q::new(a, b))
}
fn roots([c, b, a]: &[Q; 3]) -> Result<Vec<Q>> {
    if a.is_zero() {
        return Ok(if b.is_zero() { vec![] } else { vec![-c / b] });
    }
    let two = a + a;
    let d = b * b - &two * (c + c);
    if d.is_negative() {
        return Ok(vec![]);
    }
    let s = sqrt(&d)
        .ok_or_else(|| error("Irrational section needs a certified non-linear arrangement"))?;
    Ok(vec![(-b - &s) / &two, (-b + s) / two])
}
fn divide(p: &Poly, slope: &Q, offset: &Q) -> Option<Poly> {
    let mut r = p.clone();
    let mut result = zero();
    for i in (1..=2).rev() {
        for j in 0..=2 {
            let coeff = std::mem::take(&mut r[i][j]);
            if coeff.is_zero() {
                continue;
            }
            r[i - 1][j] += &coeff * offset;
            if !slope.is_zero() {
                if j == 2 {
                    return None;
                }
                r[i - 1][j + 1] += &coeff * slope;
            }
            result[i - 1][j] = coeff;
        }
    }
    r[0].iter().all(Zero::is_zero).then_some(result)
}

fn line_in_x(p: &Poly, degree: usize) -> Result<(Line, Poly)> {
    // At most two distinct section ordinates kill a nonzero coefficient
    // of degree <=2. Four probes therefore include two complete sections.
    let mut slices = Vec::new();
    for i in 0..4 {
        let y = Q::from_integer(i.into());
        let coefficients = std::array::from_fn(|k| &p[k][0] + &y * (&p[k][1] + &y * &p[k][2]));
        if coefficients[degree].is_zero() {
            continue;
        }
        let xs = roots(&coefficients)?;
        require(!xs.is_empty(), "Graph residual has a non-linear factor")?;
        slices.push((y, xs));
        if slices.len() == 2 {
            break;
        }
    }
    let [(a, left), (b, right)] = slices.as_slice() else {
        return Err(error("Insufficient graph sections"));
    };
    for first in left {
        for second in right {
            let slope = (second - first) / (b - a);
            let offset = first - &slope * a;
            if let Some(reduced) = divide(p, &slope, &offset) {
                return Ok((Line([Q::one(), -slope, -offset]), reduced));
            }
        }
    }
    Err(error(
        "Graph section lines do not divide the original height polynomial",
    ))
}

/// Distinct lines suffice for subdivision. Evaluate the original polynomial
/// in each cell to retain even multiplicity and any scalar sign.
pub(super) fn lines(mut p: Poly) -> Result<Vec<Line>> {
    let mut out = Vec::new();
    for degree in (1..=2).rev() {
        if p[degree].iter().all(Zero::is_zero) {
            continue;
        }
        let (line, reduced) = line_in_x(&p, degree)?;
        if !out.contains(&line) {
            out.push(line);
        }
        p = reduced;
    }
    require(
        p[0].iter().any(|x| !x.is_zero()),
        "Coincident graph polynomials need no subdivision",
    )?;
    for root in roots(&p[0])? {
        let line = Line([Q::zero(), Q::one(), -root]);
        if !out.contains(&line) {
            out.push(line);
        }
    }
    Ok(out)
}
