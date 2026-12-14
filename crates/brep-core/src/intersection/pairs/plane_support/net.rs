//! Isolated minima of a signed biquadratic Bernstein polynomial.
//! Split at candidate stationary parameters, in exact rational arithmetic.
//! On every resulting rectangle positivity of the basis limits zeros to
//! corners or whole edges. Neither rounding nor a search sample can turn
//! a narrow crossing into a double root.
use super::{One, Q, Signed, Zero};

pub(super) type Net = [[Q; 3]; 3];

#[derive(Debug, PartialEq)]
pub(super) enum Zeros {
    Empty,
    Corner([Q; 2]),
    Edge([Q; 2], [Q; 2]),
}

fn classify(g: &Net) -> Option<Zeros> {
    if g.iter().flatten().any(Signed::is_negative) {
        return None;
    }
    let ends = [(0, Q::zero()), (2, Q::one())];
    let mut zeros = vec![];
    for (i, x) in &ends {
        for (j, y) in &ends {
            if !g[*i][*j].is_zero() {
                continue;
            }
            // A first-order boundary extremum gives no tangency proof.
            if !g[1][*j].is_zero() || !g[*i][1].is_zero() {
                return None;
            }
            zeros.push([x.clone(), y.clone()]);
        }
    }
    match &zeros[..] {
        [] => Some(Zeros::Empty),
        [a] => Some(Zeros::Corner(a.clone())),
        // Two consecutive zero strips prove a double edge. Both opposite
        // corners are strict and its remaining control is nonnegative.
        [a, b] if g[1][1].is_zero() && (a[0] == b[0] || a[1] == b[1]) => {
            Some(Zeros::Edge(a.clone(), b.clone()))
        }
        _ => None,
    }
}
fn transpose<const N: usize>(g: &[[Q; N]; N]) -> [[Q; N]; N] {
    std::array::from_fn(|i| std::array::from_fn(|j| g[j][i].clone()))
}

/// Endpoint rows are enough to propose the foot of a stereographic
/// section (the ideal height numerator separates). Every candidate still
/// has to satisfy the full, stored net including the mixed coefficients.
fn candidate(g: &Net) -> Q {
    for [a, b, c] in [&g[0], &g[2], &g[1]] {
        if b < a && b < c {
            return (a - b) / ((a - b) + (c - b));
        }
    }
    Q::zero()
}
type Cell<const N: usize> = ([[Q; N]; N], [Q; 2]);

fn parts<const N: usize>(g: &[[Q; N]; N], t: &Q) -> Vec<Cell<N>> {
    if t.is_zero() {
        return vec![(g.clone(), [Q::zero(), Q::one()])];
    }
    let blend = |a: &Q, b: &Q| a + t * (b - a);
    let mut first = g.clone();
    let mut last = g.clone();
    for i in 0..N {
        let mut row = g[i].clone();
        for depth in 1..N {
            for j in 0..N - depth {
                row[j] = blend(&row[j], &row[j + 1]);
            }
            first[i][depth] = row[0].clone();
            last[i][N - 1 - depth] = row[N - 1 - depth].clone();
        }
    }
    vec![
        (first, [Q::zero(), t.clone()]),
        (last, [t.clone(), Q::one()]),
    ]
}

pub(super) fn classify_chart(g: &Net, charge: &mut impl FnMut() -> Option<()>) -> Option<Zeros> {
    charge()?;
    if let Some(z) = classify(g) {
        return Some(z);
    }
    let u = candidate(&transpose(g));
    let v = candidate(g);
    if u.is_zero() && v.is_zero() {
        return None;
    }
    let mut zero = None;
    for (row, ys) in parts(g, &v) {
        for (cell, xs) in parts(&transpose(&row), &u) {
            charge()?;
            match classify(&cell)? {
                Zeros::Empty => {}
                Zeros::Corner([y, x]) => {
                    let uv = [
                        xs[usize::from(x.is_one())].clone(),
                        ys[usize::from(y.is_one())].clone(),
                    ];
                    if zero.as_ref().is_some_and(|p| p != &uv) {
                        return None;
                    }
                    zero = Some(uv);
                }
                Zeros::Edge(..) => return None,
            }
        }
    }
    Some(zero.map_or(Zeros::Empty, Zeros::Corner))
}

/// The quartic separator has the same zero as the height. A strict
/// minimum inside a chart need not have a nonnegative control net on
/// the *whole* chart. Split at the same rational candidate before
/// testing the signs. The test only accepts nonnegative coefficients.
pub(super) fn quartic_nonnegative(
    g: &Net,
    test: &[[Q; 5]; 5],
    mut charge: impl FnMut() -> Option<()>,
) -> Option<bool> {
    if !test.iter().flatten().any(Signed::is_negative) {
        return Some(true);
    }
    let u = candidate(&transpose(g));
    let v = candidate(g);
    if u.is_zero() && v.is_zero() {
        return Some(false);
    }
    // The convolution omits positive binomial denominators for
    // the sign-only test. Restore true Bernstein coefficients before
    // de Casteljau. A common positive scale would also be harmless.
    let weights = [1, 4, 6, 4, 1];
    let normalized: [[Q; 5]; 5] = std::array::from_fn(|i| {
        std::array::from_fn(|j| &test[i][j] / Q::from_integer((weights[i] * weights[j]).into()))
    });
    for (row, _) in parts(&normalized, &v) {
        for (cell, _) in parts(&transpose(&row), &u) {
            charge()?;
            if cell.iter().flatten().any(Signed::is_negative) {
                return Some(false);
            }
        }
    }
    Some(true)
}
