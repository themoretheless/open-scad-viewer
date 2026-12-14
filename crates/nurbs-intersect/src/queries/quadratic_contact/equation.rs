//! F(x,y) = A(x)y² - 2H(x)y + C(x) in normalized chart coordinates.
//! The net is the homogeneous residual on the original poles. Never elevate,
//! trim or subtract poles in binary floating point to force this identity.
use super::*;
use crate::analytic_ss::partition::{minus, plus, product, scale, square};

pub(super) struct Equation {
    pub den: Poly,
    pub center: Poly,
    pub base: Poly,
    pub discriminant: Poly,
    pub laws: Vec<Law>,
    pub degree: usize,
}

fn int(n: usize) -> Q {
    Q::from_integer(n.into())
}

// Composed discriminants can reach degree 48. usize would overflow on WASM.
fn choose(n: usize, k: usize) -> Q {
    let c = (1..=k).fold(1u64, |v, i| v * (n + 1 - i) as u64 / i as u64);
    Q::from_integer(c.into())
}

/// Convert a residual row via forward differences. The coefficients past
/// degree two must vanish exactly even if the saved carrier is degree-elevated.
pub(super) fn power(mut row: Poly) -> Poly {
    let degree = row.len() - 1;
    let mut out = Vec::with_capacity(row.len());
    for k in 0..=degree {
        out.push(&row[0] * choose(degree, k));
        for i in 0..degree - k {
            row[i] = &row[i + 1] - &row[i];
        }
    }
    out
}

pub(super) fn bernstein(p: &[Q], n: usize) -> Poly {
    (0..=n)
        .map(|i| {
            p.iter()
                .take(i + 1)
                .enumerate()
                .map(|(k, x)| x * choose(i, k) / choose(n, k))
                .sum()
        })
        .collect()
}

pub(super) fn slope(p: &[Q]) -> Poly {
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(k, x)| x * int(k))
        .collect()
}

pub(super) fn speed(controls: &[Q]) -> Q {
    controls
        .windows(2)
        .map(|w| (&w[1] - &w[0]).abs())
        .max()
        .unwrap_or_else(Q::zero)
        * int(controls.len() - 1)
}

pub(super) fn polynomial_sqrt(p: &[Q]) -> Option<Poly> {
    let first = p.iter().position(|x| !x.is_zero())?;
    let last = p.iter().rposition(|x| !x.is_zero())?;
    if first % 2 != 0 || last % 2 != 0 || p[first].is_negative() {
        return None;
    }
    let r = Q::new(p[first].numer().sqrt(), p[first].denom().sqrt());
    if &r * &r != p[first] {
        return None;
    }
    let mut root = vec![Q::zero(); last / 2 + 1];
    let k = first / 2;
    root[k] = r.clone();
    for j in 1..=last / 2 - k {
        let known: Q = (1..j).map(|i| &root[k + i] * &root[k + j - i]).sum();
        let x = (&p[first + j] - known) / (&r + &r);
        if x.numer().bits().max(x.denom().bits()) > 16384 {
            return None;
        }
        root[k + j] = x;
    }
    minus(p, &square(&root))
        .iter()
        .all(Zero::is_zero)
        .then_some(root)
}

pub(super) fn build(net: &[Poly], axis: usize) -> Option<Equation> {
    let count = [net.len(), net[0].len()];
    let n = count[1 - axis] - 1;
    if count[axis] < 3 {
        return None;
    }
    let mut den = Vec::new();
    let mut h = Vec::new();
    let mut c = Vec::new();
    for i in 0..=n {
        let row = (0..count[axis])
            .map(|j| {
                if axis == 1 {
                    net[i][j].clone()
                } else {
                    net[j][i].clone()
                }
            })
            .collect();
        let row = power(row);
        if row[3..].iter().any(|x| !x.is_zero()) {
            return repeated(net, axis);
        }
        c.push(row[0].clone());
        h.push(-&row[1] / int(2));
        den.push(row[2].clone());
    }
    if den.iter().all(Zero::is_zero) {
        // A genuinely ruled partner axis already owns the native clock.
        if count[1 - axis] == 2 {
            return None;
        }
        return rational_law(c, scale(&h, &int(2)), 1);
    }
    if den.iter().all(Signed::is_negative) {
        let neg = -Q::one();
        den = scale(&den, &neg);
        h = scale(&h, &neg);
        c = scale(&c, &neg);
    }
    // Strictly positive Bernstein controls bound the denominator throughout
    // the closed interval, including every retained subcurve.
    if !den.iter().all(Signed::is_positive) {
        return None;
    }
    let a = power(den.clone());
    let center = power(h);
    let base = power(c);
    let discriminant = minus(&square(&center), &product(&a, &base));
    let mut laws = vec![];
    let mut insert = |num: Poly, multiplicity| {
        let top = minus(&num, &a);
        laws.push(Law {
            controls: bernstein(&num, n),
            num,
            top,
            multiplicity,
        })
    };
    if discriminant.iter().all(Zero::is_zero) {
        insert(center.clone(), 2)
    } else if let Some(root) = polynomial_sqrt(&discriminant) {
        insert(minus(&center, &root), 1);
        insert(plus(&center, &root), 1);
    }
    Some(Equation {
        den,
        center,
        base,
        discriminant,
        laws,
        degree: n,
    })
}

/// On a ruled chart, F=P(x)(1-y)+R(x)y. Solving the affine
/// coordinate first avoids approximating the inverse square root of
/// a perfectly rational graph. P-R may vanish *outside* the feasible arcs.
/// The sign chart excludes shared generators, and each saved subarc must
/// have a strictly signed denominator on its own retained interval.
pub(super) fn ruled(net: &[Poly], axis: usize) -> Option<Equation> {
    let count = [net.len(), net[0].len()];
    if count[axis] != 2 {
        return None;
    }
    let degree = count[1 - axis] - 1;
    let mut controls = Vec::with_capacity(degree + 1);
    let mut den = Vec::with_capacity(degree + 1);
    for i in 0..=degree {
        let [p, r] = if axis == 1 {
            [&net[i][0], &net[i][1]]
        } else {
            [&net[0][i], &net[1][i]]
        };
        controls.push(p.clone());
        den.push(p - r);
    }
    rational_law(controls, den, 1)
}

fn rational_law(mut controls: Poly, mut den: Poly, multiplicity: u32) -> Option<Equation> {
    // Constant coefficients lift to a degree-one pcurve. Do not introduce
    // redundant interior poles when the source has a higher tensor order.
    if controls.iter().all(|v| v == &controls[0]) && den.iter().all(|v| v == &den[0]) {
        controls.truncate(1);
        den.truncate(1);
    }
    let degree = controls.len() - 1;
    if den.iter().all(Signed::is_negative) {
        den = scale(&den, &(-Q::one()));
        controls = scale(&controls, &(-Q::one()));
    }
    if den.iter().all(Zero::is_zero) {
        return None;
    }
    let num = power(controls.clone());
    let top = minus(&num, &power(den.clone()));
    Some(Equation {
        den,
        degree,
        center: vec![],
        base: vec![],
        discriminant: vec![Q::one()],
        laws: vec![Law {
            num,
            top,
            controls,
            multiplicity,
        }],
    })
}

/// For F = sum_j c_j(x) y^j of actual degree m >= 3, set
/// D=m c_m and N=-c_(m-1). The differential identity
/// (Dy-N)F_y = mD F proves a single m-fold factor over Q(x). Check
/// *every* coefficient exactly. A common zero of N,D would be an
/// exceptional ruling, so the event census must reject such a chart.
fn repeated(net: &[Poly], axis: usize) -> Option<Equation> {
    let count = [net.len(), net[0].len()];
    let rows: Vec<Poly> = (0..count[1 - axis])
        .map(|i| {
            power(
                (0..count[axis])
                    .map(|j| {
                        if axis == 1 {
                            net[i][j].clone()
                        } else {
                            net[j][i].clone()
                        }
                    })
                    .collect(),
            )
        })
        .collect();
    let m = rows
        .iter()
        .filter_map(|r| r.iter().rposition(|x| !x.is_zero()))
        .max()?;
    if m < 3 {
        return None;
    }
    let column = |j: usize| rows.iter().map(|r| r[j].clone()).collect::<Poly>();
    let den = scale(&column(m), &int(m));
    let num = scale(&column(m - 1), &(-Q::one()));
    let d = power(den.clone());
    let n = power(num.clone());
    let mut prev = power(column(0));
    for j in 0..m - 1 {
        let next = power(column(j + 1));
        let a = scale(&product(&d, &prev), &int(m - j));
        let b = scale(&product(&n, &next), &int(j + 1));
        if plus(&a, &b).iter().any(|x| !x.is_zero()) {
            return None;
        }
        prev = next;
    }
    rational_law(num, den, m as u32)
}
