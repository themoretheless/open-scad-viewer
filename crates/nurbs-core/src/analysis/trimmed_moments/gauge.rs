//! Cancel an exact, strictly positive scalar Bezier factor common to
//! every homogeneous channel of a tensor cell. This includes closed
//! surfaces re-encoded by exchange software to equalize end weights.
use super::coefficients::{Checked, Net};
use crate::core::bounded_rational::Work;
use num_rational::BigRational as Q;

fn binomial(n: usize, k: usize) -> Q {
    Q::from_integer(
        (1..=k)
            .fold(1_u64, |x, i| x * (n + 1 - i) as u64 / i as u64)
            .into(),
    )
}

fn cancel(net: &mut [Net], w: &mut Work) -> Checked<()> {
    let n = net[0].len();
    if n < 4 || !n.is_multiple_of(2) {
        return Ok(());
    }
    let h = n / 2;
    let d = n - 1;
    // A product by a(1-t)^h+b t^h consists of two disjoint blocks
    // in binomial-scaled coordinates. The ratio b/a must be constant
    // across *all* rows. Both a and b are positive by the weight check.
    let ratio = w.op(&net[0][h][3], &net[0][0][3], |a, b| a / b)?;
    let ratio = w.op(&ratio, &binomial(d, h), |a, b| a * b)?;
    for i in 0..h {
        let a = w.op(&ratio, &binomial(d, i), |a, b| a * b)?;
        let k = w.op(&a, &binomial(d, h + i), |a, b| a / b)?;
        for row in net.iter() {
            for (p, q) in row[i].iter().zip(&row[i + h]) {
                if w.op(p, &k, |a, b| a * b)? != *q {
                    return Ok(());
                }
            }
        }
    }
    for row in net.iter_mut() {
        row.truncate(h)
    }
    for i in 0..h {
        let scale = w.op(&binomial(d, i), &binomial(h - 1, i), |a, b| a / b)?;
        for row in net.iter_mut() {
            for c in &mut row[i] {
                *c = w.op(c, &scale, |a, b| a * b)?;
            }
        }
    }
    Ok(())
}
fn transpose(mut net: Vec<Net>) -> Vec<Net> {
    (0..net[0].len())
        .map(|j| {
            net.iter_mut()
                .map(|row| std::mem::take(&mut row[j]))
                .collect()
        })
        .collect()
}
pub(super) fn simplify(net: &mut Vec<Net>, w: &mut Work) -> Checked<()> {
    cancel(net, w)?;
    if net.len() >= 4 && net.len().is_multiple_of(2) {
        let mut col = transpose(std::mem::take(net));
        cancel(&mut col, w)?;
        *net = transpose(col);
    }
    Ok(())
}
