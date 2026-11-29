//! Strict interior height derivative of a positive-weight rational Bezier piece.
use super::*;
use crate::combinatorics::binomial_u64;

pub(super) fn strict_direction(
    heights: &[Expansion],
    weights: &[&Expansion],
    ctx: &mut PredicateContext<'_>,
) -> Result<Sign, Reason> {
    let degree = heights.len() - 1;
    let direction = heights[degree].sub(&heights[0], ctx)?.sign();
    if direction == Sign::Zero {
        return Err(Reason::MissingProof);
    }
    // Multiply the derivative by the squared (positive) homogeneous denominator.
    // Each pair i<j contributes (j-i)*wi*wj*(hj-hi)*Bi*Bj/(t*(1-t)).
    let n = 2 * degree - 2;
    let mut coefficients = vec![Expansion::scalar(0.); n + 1];
    let factorial = (1..=n as u64).product::<u64>();
    for j in 1..=degree {
        for i in 0..j {
            let k = i + j - 1;
            // n! clears every Bernstein normalization. For degree <= 8 the
            // integer multiplier stays below 2^53 and converts exactly.
            let multiplier = (factorial / binomial_u64(n, k))
                * (j - i) as u64
                * binomial_u64(degree, i)
                * binomial_u64(degree, j);
            let term = heights[j]
                .sub(&heights[i], ctx)?
                .mul(weights[i], ctx)?
                .mul(weights[j], ctx)?
                .mul(&Expansion::scalar(multiplier as f64), ctx)?;
            coefficients[k] = coefficients[k].add(&term, ctx)?;
        }
    }
    certify_open_piece(coefficients, direction, 0, ctx)?;
    Ok(direction)
}

fn certify_open_piece(
    mut row: Vec<Expansion>,
    sign: Sign,
    depth: usize,
    ctx: &mut PredicateContext<'_>,
) -> Result<(), Reason> {
    ctx.charge(row.len() as u64)?;
    let supports = |value: &Expansion| value.sign() == sign || value.sign() == Sign::Zero;
    if row.iter().all(supports) && row.iter().any(|value| value.sign() == sign) {
        return Ok(());
    }
    if depth == 8 || !supports(&row[0]) || !supports(&row[row.len() - 1]) {
        return Err(Reason::MissingProof);
    }
    let half = Expansion::scalar(0.5);
    let mut left = vec![row[0].clone()];
    let mut right = vec![row[row.len() - 1].clone()];
    for len in (1..row.len()).rev() {
        for i in 0..len {
            row[i] = row[i].add(&row[i + 1], ctx)?.mul(&half, ctx)?;
        }
        left.push(row[0].clone());
        right.push(row[len - 1].clone());
    }
    // The shared subdivision endpoint is interior to the original piece;
    // accepting a zero derivative there would lose interior regularity.
    if row[0].sign() != sign {
        return Err(Reason::MissingProof);
    }
    right.reverse();
    certify_open_piece(left, sign, depth + 1, ctx)?;
    certify_open_piece(right, sign, depth + 1, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limits, SourceArena, ToleranceContext};

    fn decide(h: &[f64], w: &[f64], max_work: u64) -> (Result<Sign, Reason>, u64) {
        let arena =
            SourceArena::authored("positive-height", 1, vec![AuthoredScalar::Binary64Bits(0)])
                .unwrap();
        let tolerance = ToleranceContext::default_valid();
        let mut ctx = PredicateContext::new(
            &arena,
            &tolerance,
            Limits {
                max_work,
                ..Default::default()
            },
            None,
        );
        let expansions = |v: &[f64]| v.iter().copied().map(Expansion::scalar).collect::<Vec<_>>();
        let weights = expansions(w);
        let result = strict_direction(
            &expansions(h),
            &weights.iter().collect::<Vec<_>>(),
            &mut ctx,
        );
        (result, ctx.work_used())
    }

    #[test]
    fn rational_height_needs_a_strict_interior_derivative() {
        let h = [0., 0., 0., 1., 0.5, 1.5, 1.5, 1.5];
        let w = [1., 1., 1., 1., 1.015625, 1., 1., 1.];
        let (positive, work) = decide(&h, &w, 1_000_000);
        assert_eq!(positive, Ok(Sign::Positive));
        assert!(decide(&h, &w, work - 1).0.is_err());
        assert_eq!(decide(&h.map(|x| -x), &w, 1_000_000).0, Ok(Sign::Negative));
        // z'(t) = 3(1-2t)^2. Strict position order alone cannot prove rank.
        assert!(decide(&[0., 1., 0., 1.], &[1.; 4], 1_000_000).0.is_err());
        assert!(
            decide(&[0., 0., 0., 1., -4., 1.5, 1.5, 1.5], &w, 1_000_000)
                .0
                .is_err()
        );
    }
}
