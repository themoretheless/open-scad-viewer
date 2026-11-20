//! Exact height-slice injectivity for full-multiplicity rational fillet strips.
use crate::Surface;
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Zero};

type Point = [BigInt; 3];

fn choose(n: usize, k: usize) -> usize {
    (0..k).fold(1, |v, i| v * (n - i) / (i + 1))
}

// In binomial-weighted Bernstein form, multiplying polynomials is ordinary
// convolution. The omitted output binomial factors are strictly positive.
fn weighted(p: &Point, factor: usize) -> Point {
    p.each_ref().map(|x| x * factor)
}

fn span_positive(net: &[Vec<Vec<f64>>], weights: &[Vec<f64>], dir: [i8; 2]) -> bool {
    let exact = |x| BigRational::from_float(x).unwrap();
    let points: Vec<_> = net
        .iter()
        .zip(weights)
        .flat_map(|(row, w)| {
            row.iter().zip(w).map(|(p, w)| {
                let w = exact(*w);
                [
                    (&exact(p[0]) * BigInt::from(dir[0]) + exact(p[1]) * BigInt::from(dir[1])) * &w,
                    exact(p[2]) * &w,
                    w,
                ]
            })
        })
        .collect();
    // Every denominator is a power of two, so the largest is a common multiple.
    let denom = points.iter().flatten().map(|x| x.denom()).max().unwrap();
    let net: Vec<Point> = points
        .iter()
        .map(|p| p.each_ref().map(|x| x.numer() * (denom / x.denom())))
        .collect();
    let mut polys: [Vec<(usize, usize, Point)>; 3] = Default::default();
    for i in 0..6 {
        for j in 0..3 {
            let p = &net[3 * i + j];
            polys[0].push((i, j, weighted(p, choose(5, i) * choose(2, j))));
            if i < 5 {
                let du = std::array::from_fn(|k| &net[3 * i + j + 3][k] - &p[k]);
                polys[1].push((i, j, weighted(&du, choose(4, i) * choose(2, j))));
            }
            if j < 2 {
                let dv = std::array::from_fn(|k| &net[3 * i + j + 1][k] - &p[k]);
                polys[2].push((i, j, weighted(&dv, choose(5, i) * choose(1, j))));
            }
        }
    }
    let mut normals: Vec<Point> = vec![Default::default(); 10 * 4];
    for (i, j, u) in &polys[1] {
        for (l, m, v) in &polys[2] {
            let normal = &mut normals[(i + l) * 4 + j + m];
            for k in 0..3 {
                normal[k] += &u[(k + 1) % 3] * &v[(k + 2) % 3] - &u[(k + 2) % 3] * &v[(k + 1) % 3];
            }
        }
    }
    let mut coefficients = vec![BigInt::zero(); 15 * 6];
    for (index, normal) in normals.iter().enumerate() {
        for (a, b, h) in &polys[0] {
            coefficients[(index / 4 + a) * 6 + index % 4 + b] +=
                &normal[0] * &h[0] + &normal[1] * &h[1] + &normal[2] * &h[2];
        }
    }
    coefficients.iter().all(|c| c >= &BigInt::zero())
        && coefficients.iter().any(|c| c >= &BigInt::one())
}

/// The caller must supply a validated surface. At each interior height there
/// is a unique v for each u. A positive projected Jacobian orders that whole
/// level curve, span by span. The horizontal end curves are checked separately.
pub(super) fn strip_injective(s: &Surface) -> bool {
    let rows = &s.control_points;
    if s.degree_u != 5
        || s.degree_v != 2
        || s.periodic_u
        || s.periodic_v
        || rows[0].len() != 3
        || s.knots_v[..3].iter().any(|x| *x != s.knots_v[0])
        || s.knots_v[3..].iter().any(|x| *x != s.knots_v[5])
        || s.weights.iter().flatten().any(|w| *w <= 0.)
    {
        return false;
    }
    let mut groups = s.knots_u.chunk_by(|a, b| a == b);
    if groups.next().is_none_or(|g| g.len() != 6)
        || groups.next_back().is_none_or(|g| g.len() != 6)
        || groups.any(|g| g.len() != 5)
    {
        return false;
    }
    let low = rows[0][0][2];
    let high = rows[0][2][2];
    if low >= high
        || rows
            .iter()
            .any(|r| r[0][2] != low || r[1][2] != high || r[2][2] != high)
    {
        return false;
    }
    let dir = std::array::from_fn(|i| {
        let a = rows[0][0][i];
        let b = rows.last().unwrap()[0][i];
        i8::from(b > a) - i8::from(b < a)
    });
    let projected = |p: &[f64]| {
        BigRational::from_float(p[0]).unwrap() * BigInt::from(dir[0])
            + BigRational::from_float(p[1]).unwrap() * BigInt::from(dir[1])
    };
    if ![0, 2].into_iter().all(|j| {
        rows.windows(2)
            .all(|r| projected(&r[0][j]) < projected(&r[1][j]))
    }) {
        return false;
    }
    (0..rows.len() - 1)
        .step_by(5)
        .all(|i| span_positive(&rows[i..i + 6], &s.weights[i..i + 6], dir))
}
