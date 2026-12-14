use crate::{Result, check, numeric};
/// First-derivative active-window basis: the same basis and `d1` values as
/// [`super::stack_basis_validated`], without the second-derivative recurrence.
pub(crate) struct StackBasisFirst {
    pub(crate) base: usize,
    pub(crate) len: usize,
    pub(crate) basis: [f64; 27],
    pub(crate) d1: [f64; 27],
}

pub(crate) fn stack_basis_first_validated(
    p: usize,
    k: &[f64],
    n: usize,
    domain: [f64; 2],
    u: f64,
) -> Result<StackBasisFirst> {
    stack_basis_first_sided(p, k, n, domain, u, false)
}

pub(crate) fn stack_basis_first_sided(
    p: usize,
    k: &[f64],
    n: usize,
    domain: [f64; 2],
    u: f64,
    left: bool,
) -> Result<StackBasisFirst> {
    check(
        u.is_finite() && u >= domain[0] && u <= domain[1],
        "Parameter is outside the active knot domain",
    )?;
    let span = if u == domain[1] || left && u > domain[0] {
        p + k[p..n].partition_point(|&kv| kv < u) - 1
    } else {
        p + k[p + 1..=n].partition_point(|&kv| kv <= u)
    };
    let base = span - p;
    let mut b = [0.; 27];
    let mut d1 = [0.; 27];
    b[p] = 1.;
    for order in 1..=p {
        let order_f = order as f64;
        for j in (p - order)..=p {
            let i = base + j;
            let left = k[i + order] - k[i];
            let right = k[i + order + 1] - k[i + 1];
            let (mut next_j, mut first_j) = (0., 0.);
            if left != 0. {
                next_j += (u - k[i]) / left * b[j];
                first_j += order_f / left * b[j];
            }
            if right != 0. {
                next_j += (k[i + order + 1] - u) / right * b[j + 1];
                first_j -= order_f / right * b[j + 1];
            }
            b[j] = next_j;
            d1[j] = first_j;
        }
    }
    let len = p + 1;
    numeric(
        b[..len].iter().chain(&d1[..len]).all(|v| v.is_finite()),
        "Knot scale exhausted finite derivative precision",
    )?;
    Ok(StackBasisFirst {
        base,
        len,
        basis: b,
        d1,
    })
}
