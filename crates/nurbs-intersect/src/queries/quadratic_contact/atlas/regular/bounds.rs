//! An exact residual enclosure in the Bernstein basis. Store coefficients
//! multiplied by their binomial coefficients, with a single positive
//! denominator per polynomial. Multiplication is then integer convolution.
//! Neither cancellation nor the rounded proposal can cause a false pass.
use super::*;
use num_bigint::BigInt;
use num_integer::Integer;

pub(super) const DEGREE: usize = 8;
const BITS: usize = 72;
const UNIT: i128 = 1 << BITS;
const MAX_SCALE_BITS: u64 = 8192;
type Row = Vec<BigInt>;

pub(super) struct Exact {
    rows: Vec<Row>,
    scale: BigInt,
}

fn binomial(n: usize, k: usize) -> i128 {
    // The largest composed degree is 12 + 12*8 = 108. Even the largest
    // intermediate product in this recurrence fits a signed 128-bit word.
    (1..=k.min(n - k)).fold(1, |r, i| r * (n + 1 - i) as i128 / i as i128)
}

fn convolve(a: &[BigInt], b: &[BigInt]) -> Row {
    let mut out = vec![BigInt::zero(); a.len() + b.len() - 1];
    for (i, v) in a.iter().enumerate() {
        if !v.is_zero() {
            for (c, w) in out[i..].iter_mut().zip(b) {
                *c += v * w;
            }
        }
    }
    out
}

// Replacing the first coordinate by lo*(1-t)+hi*t, in the same scaled
// basis, is de Casteljau with linear polynomials in place of scalar weights.
fn compose(mut data: Vec<Row>, x: &[BigInt; 2], complement: &[BigInt; 2]) -> Row {
    for last in (1..data.len()).rev() {
        for j in 0..last {
            let mut r = convolve(&data[j], complement);
            for (z, p) in r.iter_mut().zip(convolve(&data[j + 1], x)) {
                *z += p;
            }
            data[j] = r;
        }
    }
    data.swap_remove(0)
}

impl Exact {
    pub fn new(net: &[Poly]) -> Option<Self> {
        if !(2..=13).contains(&net.len()) || !(2..=13).contains(&net[0].len()) {
            return None;
        }
        let mut scale = BigInt::one();
        for q in net.iter().flatten() {
            if q.numer().bits() > MAX_SCALE_BITS || q.denom().bits() > MAX_SCALE_BITS {
                return None;
            }
            scale = scale.lcm(q.denom());
            if scale.bits() > MAX_SCALE_BITS {
                return None;
            }
        }
        let rows = (0..net[0].len())
            .map(|j| {
                net.iter()
                    .map(|r| r[j].numer() * (&scale / r[j].denom()))
                    .collect()
            })
            .collect();
        Some(Exact { rows, scale })
    }

    pub fn propose(&self, span: &fit::Span) -> Option<(Poly, Q)> {
        let scale = span.lo.denom().lcm(span.hi.denom());
        if scale.bits() > 512 {
            return None;
        }
        let x = [&span.lo, &span.hi].map(|c| c.numer() * (&scale / c.denom()));
        let complement = x.each_ref().map(|v| &scale - v);
        let h: Vec<_> = self
            .rows
            .iter()
            .map(|r| compose(r.iter().map(|v| vec![v.clone()]).collect(), &x, &complement))
            .collect();
        let y = proposal(&h, span.rim);
        let den = &self.scale * scale.pow((h[0].len() - 1) as u32);
        let residual = residual(&h, &y, den);
        let ordinates = y
            .into_iter()
            .map(|v| Q::new(v.into(), UNIT.into()))
            .collect();
        Some((ordinates, residual))
    }
}

// F(x(t),Y(t)) = sum_j binom(q,j) h_j(t) Y^j (1-Y)^(q-j).
fn residual(h: &[Row], y: &[i128], mut den: BigInt) -> Q {
    let q = h.len() - 1;
    let controls = |reverse: bool| {
        y.iter()
            .enumerate()
            .map(|(k, &v)| {
                let a = if reverse { UNIT - v } else { v };
                BigInt::from(a * binomial(DEGREE, k))
            })
            .collect::<Row>()
    };
    let y = controls(false);
    let ybar = controls(true);
    let mut power = vec![BigInt::one()];
    let mut num = h[q].clone();
    for j in (0..q).rev() {
        num = convolve(&num, &y);
        power = convolve(&power, &ybar);
        let c = binomial(q, j);
        for (z, v) in num.iter_mut().zip(convolve(&h[j], &power)) {
            *z += v * c;
        }
        den <<= BITS;
    }
    let mut largest = BigInt::zero();
    let mut by = 1i128;
    let degree = num.len() - 1;
    for (i, v) in num.into_iter().enumerate() {
        let c = binomial(degree, i);
        if v.abs() * by > &largest * c {
            largest = v.abs();
            by = c;
        }
    }
    Q::new(largest, den * by)
}

// The dyadic values are interpolation proposals only. At a rounded x limit
// the true root can already have left the chart; clamp it to the near rim.
fn ordinate(mut values: Row) -> i128 {
    let n = values.len() - 1;
    if !values[0].is_negative() {
        return 0;
    }
    if !values[n].is_positive() {
        return UNIT;
    }
    let mut power = Vec::with_capacity(n + 1);
    for k in 0..=n {
        power.push((&values[0] * binomial(n, k)) << (BITS * (n - k)));
        for j in 0..n - k {
            values[j] = &values[j + 1] - &values[j];
        }
    }
    let mut lo = 0;
    let mut hi = UNIT;
    while hi - lo > 1 {
        let mid = (hi + lo) / 2;
        let sign = power.iter().rev().fold(BigInt::zero(), |v, c| v * mid + c);
        if sign.is_zero() {
            return mid;
        }
        if sign.is_negative() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

fn proposal(h: &[Row], rim: [Option<usize>; 2]) -> [i128; DEGREE + 1] {
    // At t=i/8, the normalizing denominator is common to every ordinate.
    // Interpolate the proposals using the exact Lagrange basis in Bernstein
    // form. Quantize once and clamp the entire control polygon to [0,1].
    let n = DEGREE;
    let p = h[0].len() - 1;
    let mut num = [0i128; DEGREE + 1];
    for i in 0..=n {
        let end = if i == 0 {
            rim[0]
        } else if i == n {
            rim[1]
        } else {
            None
        };
        let v = if let Some(side) = end {
            side as i128 * UNIT
        } else {
            let at = |r: &Row| {
                r.iter()
                    .enumerate()
                    .map(|(k, c)| {
                        c * ((i as i128).pow(k as u32) * ((n - i) as i128).pow((p - k) as u32))
                    })
                    .sum::<BigInt>()
            };
            ordinate(h.iter().map(at).collect())
        };
        // n! L_i(t) = (-1)^(n-i) binom(n,i) product_(j!=i)(nt-j).
        let mut row = [0i128; DEGREE + 1];
        row[0] = if (n - i) % 2 == 0 {
            binomial(n, i)
        } else {
            -binomial(n, i)
        };
        for j in (0..=n).filter(|&j| j != i) {
            for k in (1..=n).rev() {
                row[k] = row[k - 1] * (n - j) as i128 - row[k] * j as i128;
            }
            row[0] *= -(j as i128);
        }
        for (a, b) in num.iter_mut().zip(row) {
            *a += v * b;
        }
    }
    let fact = (1..=n as i128).product::<i128>();
    for (k, c) in num.iter_mut().enumerate() {
        let d = fact * binomial(n, k);
        *c = ((*c + d / 2) / d).clamp(0, UNIT);
    }
    num
}
