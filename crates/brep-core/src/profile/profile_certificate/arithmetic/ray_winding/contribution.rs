//! Winding without publishing individual root intervals. Only this scalar
//! consumer may collapse a complete cell. The root-witness API still returns
//! the entire ordered census, including roots to the left of the query.
use super::*;

/// Work in homogeneous Bernstein residuals (X - px W, Y - py W). If an
/// entire subcurve is strictly right, the half-open jumps telescope to the
/// two endpoint signs, even for a tangency or an end on the ray. A strict
/// half-space test also excludes the query point itself from that subcurve.
fn certified(net: &[[Q; 2]], depth: usize, left: &mut usize) -> Option<i64> {
    *left = left.checked_sub(1)?;
    let a = net.first()?;
    let b = net.last()?;
    if net.iter().all(|c| c[1].is_positive())
        || net.iter().all(|c| c[1].is_negative())
        || net.iter().all(|c| c[0].is_negative())
    {
        return Some(0);
    }
    let jump = i64::from(b[1].is_positive()) - i64::from(a[1].is_positive());
    if net.iter().all(|c| c[0].is_positive()) {
        return Some(jump);
    }
    if net.len() == 2 {
        if a[1] == b[1] {
            return None;
        }
        let det = &a[0] * &b[1] - &a[1] * &b[0];
        if det.is_zero() {
            return None;
        }
        return Some(if det.is_positive() == (b[1] > a[1]) {
            jump
        } else {
            0
        });
    }
    if depth == 0 {
        return None;
    }
    let mut row = net.to_vec();
    let mut lo = vec![a.clone()];
    let mut hi = vec![b.clone()];
    let two = Q::from_integer(2.into());
    for k in (1..net.len()).rev() {
        for i in 0..k {
            row[i] = std::array::from_fn(|axis| (&row[i][axis] + &row[i + 1][axis]) / &two);
        }
        lo.push(row[0].clone());
        hi.push(row[k - 1].clone());
    }
    hi.reverse();
    certified(&lo, depth - 1, left)?.checked_add(certified(&hi, depth - 1, left)?)
}

pub(in crate::profile::profile_certificate) fn contribution(
    net: &[[Q; 3]],
    p: &[Q; 2],
) -> Result<i64> {
    if (2..=9).contains(&net.len()) && net.iter().all(|h| h[2].is_positive()) {
        let residual: Vec<[Q; 2]> = net
            .iter()
            .map(|h| std::array::from_fn(|a| &h[a] - &p[a] * &h[2]))
            .collect();
        if let Some(value) = certified(&residual, 10, &mut 36) {
            return Ok(value);
        }
    }
    // A query on the image, or a hull that could not be separated, must
    // follow the exact algebraic route with its original rejection rules.
    let witness = produce(net, p)?;
    verify(net, p, &witness)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(v: i64) -> Q {
        Q::from_integer(v.into())
    }

    #[test]
    fn half_open_sum_matches_individual_algebraic_roots() {
        for points in [
            vec![[1, 0, 1], [2, 1, 1]],
            vec![[-1, -1, 2], [1, 1, 2]],
            vec![[0, 1, 1], [2, -1, 1], [4, 1, 1]],
            vec![[0, -2, 1], [2, 6, 3], [8, -4, 2], [6, 1, 1]],
            vec![[-4, 0, 1], [0, 0, 2], [1, 0, 1]],
        ] {
            let mut net: Vec<_> = points.into_iter().map(|h| h.map(q)).collect();
            for _ in 0..2 {
                for raw in [
                    [-6, 0],
                    [0, 0],
                    [1, 0],
                    [2, 0],
                    [3, 0],
                    [3, 1],
                    [4, -1],
                    [6, 2],
                ] {
                    let p = raw.map(q);
                    let old = produce(&net, &p).and_then(|c| verify(&net, &p, &c));
                    let new = contribution(&net, &p);
                    assert_eq!(new.ok(), old.ok(), "{raw:?} {net:?}");
                }
                net.reverse();
            }
        }
    }
    #[test]
    fn exact_boundary_stays_undecided_even_after_subdivision() {
        for net in [
            vec![[0, 0, 1], [2, 0, 1]],
            vec![[0, -1, 1], [2, 1, 1]],
            vec![[0, 1, 1], [1, -1, 1], [2, 1, 1]],
        ] {
            let h: Vec<_> = net.into_iter().map(|c| c.map(q)).collect();
            assert!(contribution(&h, &[q(1), q(0)]).is_err());
        }
    }
}
