//! Positive Bernstein recurrence on one active interval. At order zero only
//! the span's own indicator is nonzero. At order k, each Cox–de Boor factor
//! multiplies an order k-1 Bernstein polynomial by an affine function. All
//! divisors bracket the *nonempty* interval, even at a knot of multiplicity p.
use super::{ExtractionOperator, Result};
use crate::curve::validate_basis;

/// Only columns `first..first + matrix.len()` of the full operator can be
/// nonzero. Each row acts on homogeneous control points in that window.
#[derive(Clone, Debug)]
pub struct LocalOperator {
    pub first: usize,
    pub span: [f64; 2],
    pub matrix: Vec<Vec<f64>>,
}

// B_j^(k-1) times (l*(1-x)+r*x) contributes to B_j^k and B_(j+1)^k.
#[inline]
fn accumulate(row: &mut [f64], prev: &[f64], l: f64, r: f64) {
    let k = prev.len() as f64;
    for (j, &c) in prev.iter().enumerate() {
        row[j] += (k - j as f64) / k * l * c;
        row[j + 1] += (j + 1) as f64 / k * r * c;
    }
}

fn on_span(p: usize, knots: &[f64], s: usize) -> LocalOperator {
    let (a, b) = (knots[s], knots[s + 1]);
    let stride = p + 1;
    // Store one polynomial per basis, then transpose for control extraction.
    let mut prev = vec![0.; stride * stride];
    let mut next = prev.clone();
    prev[0] = 1.;
    for k in 1..=p {
        for j in 0..=k {
            let i = s - k + j;
            let offset = stride * j;
            let row = &mut next[offset..offset + k + 1];
            row.fill(0.);
            if j > 0 {
                let lo = knots[i];
                let d = knots[i + k] - lo;
                let start = offset - stride;
                accumulate(row, &prev[start..start + k], (a - lo) / d, (b - lo) / d);
            }
            if j < k {
                let hi = knots[i + k + 1];
                let d = hi - knots[i + 1];
                accumulate(row, &prev[offset..offset + k], (hi - a) / d, (hi - b) / d);
            }
        }
        std::mem::swap(&mut prev, &mut next);
    }
    LocalOperator {
        first: s - p,
        span: [a, b],
        matrix: (0..=p)
            .map(|j| (0..=p).map(|i| prev[stride * i + j]).collect())
            .collect(),
    }
}

/// Natural-domain extraction, also for wrapped controls and unclamped ends.
/// No globally refined control vector is built, even for 256 active controls.
pub fn local_operators(
    degree: usize,
    knots: &[f64],
    n_controls: usize,
) -> Result<Vec<LocalOperator>> {
    validate_basis(degree, knots, n_controls)?;
    Ok((degree..n_controls)
        .filter(|&s| knots[s] < knots[s + 1])
        .map(|s| on_span(degree, knots, s))
        .collect())
}

/// Dense form of [`local_operators`] for finite element assembly (591).
pub fn extraction_operators(
    degree: usize,
    knots: &[f64],
    n_controls: usize,
) -> Result<Vec<ExtractionOperator>> {
    Ok(local_operators(degree, knots, n_controls)?
        .into_iter()
        .map(|local| {
            let matrix = local
                .matrix
                .into_iter()
                .map(|block| {
                    let mut row = vec![0.; n_controls];
                    row[local.first..local.first + block.len()].copy_from_slice(&block);
                    row
                })
                .collect();
            ExtractionOperator {
                span: local.span,
                matrix,
            }
        })
        .collect())
}
