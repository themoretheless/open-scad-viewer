//! Full-interval spatial error for a rational Bezier rail on a single graph chart.
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};
use nurbs_core::{curve::Curve, surface::Surface};

fn choose(n: usize, k: usize) -> num_bigint::BigInt {
    (0..k.min(n - k)).fold(1.into(), |v, j| v * (n - j) / (j + 1))
}
fn product(a: &[Q], b: &[Q]) -> Vec<Q> {
    let (m, n) = (a.len() - 1, b.len() - 1);
    // Clear denominators once per input polynomial, then convolve integers.
    // Common denominators divide the product even for non-dyadic Bernstein coefficients.
    let scaled = |p: &[Q]| {
        let denominator = p.iter().fold(num_bigint::BigInt::one(), |acc, x| {
            let ratio = Q::new(acc, x.denom().clone());
            ratio.numer() * x.denom()
        });
        let poles: Vec<_> = p
            .iter()
            .enumerate()
            .map(|(i, x)| x.numer() * (&denominator / x.denom()) * choose(p.len() - 1, i))
            .collect();
        (poles, denominator)
    };
    let (a, ad) = scaled(a);
    let (b, bd) = scaled(b);
    let denominator = ad * bd;
    (0..=m + n)
        .map(|k| {
            let numerator = (k.saturating_sub(n)..=m.min(k))
                .map(|i| &a[i] * &b[k - i])
                .sum();
            Q::new(numerator, &denominator * choose(m + n, k))
        })
        .collect()
}
// Each pair carries its own homogeneous denominator. This preserves
// cancellation when the trim and the world curve have different degrees.
fn weighted_mix(a: &[Q], b: &[Q], t: &[Q], complement: &[Q]) -> Vec<Q> {
    product(a, complement)
        .into_iter()
        .zip(product(b, t))
        .map(|(x, y)| x + y)
        .collect()
}

fn single(k: &[f64], d: usize) -> bool {
    d > 0
        && k.len() == 2 * (d + 1)
        && k[0] < k[d + 1]
        && k[..=d].iter().all(|x| *x == k[0])
        && k[d + 1..].iter().all(|x| *x == k[d + 1])
}
struct Spline {
    knots: Vec<Q>,
    poles: Vec<Vec<Q>>,
    degree: usize,
}
impl Spline {
    fn new(c: &Curve, reverse: bool) -> Option<Self> {
        let mut knots = c
            .knots
            .iter()
            .copied()
            .map(Q::from_float)
            .collect::<Option<Vec<_>>>()?;
        let lo = knots.first()?.clone();
        let width = knots.last()? - &lo;
        if width <= Q::zero() {
            return None;
        }
        for k in &mut knots {
            *k = (&*k - &lo) / &width;
        }
        let mut poles = Vec::new();
        for (p, w) in c.control_points.iter().zip(&c.weights) {
            let w = Q::from_float(*w)?;
            let mut h = p
                .iter()
                .map(|x| Some(Q::from_float(*x)? * &w))
                .collect::<Option<Vec<_>>>()?;
            h.push(w);
            poles.push(h);
        }
        if reverse {
            knots.reverse();
            for k in &mut knots {
                *k = Q::one() - &*k;
            }
            poles.reverse();
        }
        let d = c.degree;
        if !knots[..=d].iter().all(Q::is_zero)
            || !knots[knots.len() - 1 - d..].iter().all(Q::is_one)
        {
            return None;
        }
        Some(Self {
            knots,
            poles,
            degree: d,
        })
    }
    fn spans(mut self, breaks: &[Q]) -> Option<Vec<Vec<Vec<Q>>>> {
        let d = self.degree;
        for t in &breaks[1..breaks.len() - 1] {
            let mut end = self.knots.partition_point(|k| k <= t);
            let count = end - self.knots.partition_point(|k| k < t);
            for multiplicity in count..d {
                let k = end - 1;
                let mut out = self.poles[..=k - d].to_vec();
                for i in k - d + 1..=k - multiplicity {
                    let width = &self.knots[i + d] - &self.knots[i];
                    if width.is_zero() {
                        return None;
                    }
                    let alpha = (t - &self.knots[i]) / width;
                    out.push(
                        self.poles[i - 1]
                            .iter()
                            .zip(&self.poles[i])
                            .map(|(a, b)| a + &alpha * (b - a))
                            .collect(),
                    );
                }
                out.extend_from_slice(&self.poles[k - multiplicity..]);
                self.poles = out;
                self.knots.insert(end, t.clone());
                end += 1;
            }
        }
        let spans: Vec<_> = (d..self.poles.len())
            .filter(|&i| self.knots[i] < self.knots[i + 1])
            .map(|i| self.poles[i - d..=i].to_vec())
            .collect();
        (spans.len() + 1 == breaks.len()).then_some(spans)
    }
}
/// Bound the natural boundary segment selected by an affine UV line against its
/// owned edge. Both rational curves are restricted to the same exact spans.
pub fn boundary_upper(world: &Curve, pc: &Curve, s: &Surface, reversed: bool) -> Option<f64> {
    if pc.periodic
        || world.periodic
        || s.periodic_u
        || s.periodic_v
        || !single(&pc.knots, 1)
        || pc.degree != 1
        || pc.control_points.len() != 2
        || pc.weights[0] != pc.weights[1]
        || pc.weights[0] <= 0.
    {
        return None;
    }
    let a = &pc.control_points[0];
    let b = &pc.control_points[1];
    let fixed = if a[0] == b[0] {
        0
    } else if a[1] == b[1] {
        1
    } else {
        return None;
    };
    let moving = 1 - fixed;
    let knots = [&s.knots_u, &s.knots_v];
    let deg = [s.degree_u, s.degree_v];
    let k = knots[fixed];
    let d = deg[fixed];
    let size = [s.control_points.len(), s.control_points.first()?.len()];
    let idx = if a[fixed] == k[0] && k[..=d].iter().all(|v| *v == a[fixed]) {
        0
    } else if a[fixed] == *k.last()? && k[k.len() - d - 1..].iter().all(|v| *v == a[fixed]) {
        size[fixed] - 1
    } else {
        return None;
    };
    let clock = knots[moving];
    if a[moving] == b[moving]
        || a[moving].min(b[moving]) < clock[0]
        || a[moving].max(b[moving]) > *clock.last()?
    {
        return None;
    }
    let mut iso = Curve {
        control_points: Vec::new(),
        weights: Vec::new(),
        degree: deg[moving],
        knots: clock.clone(),
        periodic: false,
    };
    for i in 0..size[moving] {
        let (u, v) = if fixed == 0 { (idx, i) } else { (i, idx) };
        iso.control_points.push(s.control_points[u][v].clone());
        iso.weights.push(s.weights[u][v]);
    }
    if !iso
        .weights
        .iter()
        .chain(&world.weights)
        .all(|w| w.is_finite() && *w > 0.)
    {
        return None;
    }
    let mut rail = Spline::new(world, reversed)?;
    let reverse_lift = a[moving] > b[moving];
    let lift = Spline::new(&iso, reverse_lift)?;
    let lo = Q::from_float(clock[0])?;
    let hi = Q::from_float(*clock.last()?)?;
    let station = |value: f64| -> Option<Q> {
        let v = Q::from_float(value)?;
        Some(if reverse_lift { &hi - v } else { v - &lo } / (&hi - &lo))
    };
    let start = station(a[moving])?;
    let stop = station(b[moving])?;
    // Put both splines on the oriented support clock. Split the lift also
    // outside the selected range, then compare only matching retained spans.
    for t in &mut rail.knots {
        *t = &start + &*t * (&stop - &start);
    }
    let mut breaks = rail.knots.clone();
    breaks.extend_from_slice(&lift.knots);
    breaks.sort();
    breaks.dedup();
    let first = breaks.binary_search(&start).ok()?;
    let last = breaks.binary_search(&stop).ok()?;
    let lifted = lift.spans(&breaks)?;
    let owned = rail.spans(&breaks[first..=last])?;
    let mut worst = Q::zero();
    for (a, b) in owned.iter().zip(&lifted[first..last]) {
        let aw: Vec<_> = a.iter().map(|p| p[3].clone()).collect();
        let bw: Vec<_> = b.iter().map(|p| p[3].clone()).collect();
        let den = product(&aw, &bw);
        let mut squared = Q::zero();
        for dim in 0..3 {
            let x: Vec<_> = a.iter().map(|p| p[dim].clone()).collect();
            let y: Vec<_> = b.iter().map(|p| p[dim].clone()).collect();
            let delta = product(&x, &bw)
                .into_iter()
                .zip(product(&y, &aw))
                .zip(&den)
                .map(|((x, y), w)| (x - y).abs() / w)
                .max()?;
            squared += &delta * &delta;
        }
        worst = worst.max(squared);
    }
    sqrt_upper(worst)
}

pub fn upper(c: &Curve, pc: &Curve, s: &Surface, reversed: bool) -> Option<f64> {
    if c.degree > 12
        || pc.degree > 12
        || s.degree_u > 8
        || s.degree_v != 1
        || c.periodic
        || pc.periodic
        || s.periodic_u
        || s.periodic_v
        || !single(&s.knots_u, s.degree_u)
        || !single(&s.knots_v, 1)
        || !s.weights.iter().flatten().all(|w| *w == 1.)
        || !c
            .weights
            .iter()
            .chain(&pc.weights)
            .all(|w| *w > 0. && w.is_finite())
    {
        return None;
    }
    let world = Spline::new(c, reversed)?;
    let trim = Spline::new(pc, false)?;
    let mut breaks = world.knots.clone();
    breaks.extend_from_slice(&trim.knots);
    breaks.sort();
    breaks.dedup();
    let mut maximum = 0_f64;
    for (w, t) in world.spans(&breaks)?.iter().zip(trim.spans(&breaks)?) {
        maximum = maximum.max(span_bound(w, &t, s)?);
    }
    Some(maximum)
}
fn span_bound(rail: &[Vec<Q>], trim: &[Vec<Q>], s: &Surface) -> Option<f64> {
    let weights: Vec<_> = trim.iter().map(|p| p[2].clone()).collect();
    let factors = |axis: usize, knots: &[f64]| -> Option<(Vec<Q>, Vec<Q>)> {
        let lo = Q::from_float(knots[0])?;
        let hi = Q::from_float(*knots.last()?)?;
        let a: Vec<_> = trim
            .iter()
            .map(|p| (&p[axis] - &lo * &p[2]) / (&hi - &lo))
            .collect();
        let b: Vec<_> = weights.iter().zip(&a).map(|(w, v)| w - v).collect();
        a.iter()
            .chain(&b)
            .all(|v| v >= &Q::zero())
            .then_some((a, b))
    };
    let (u, cu) = factors(0, &s.knots_u)?;
    let (v, cv) = factors(1, &s.knots_v)?;
    let world: Vec<_> = rail.iter().map(|p| p[3].clone()).collect();
    let mut denom = vec![Q::one()];
    for _ in 0..=s.degree_u {
        denom = product(&denom, &weights);
    }
    let common = product(&denom, &world);
    let mut squared = Q::zero();
    for axis in 0..3 {
        let side = |j: usize| -> Option<Vec<Q>> {
            let mut rows: Vec<Vec<Q>> = s
                .control_points
                .iter()
                .map(|r| Some(vec![Q::from_float(r[j][axis])?]))
                .collect::<Option<_>>()?;
            while rows.len() > 1 {
                rows = rows
                    .windows(2)
                    .map(|p| weighted_mix(&p[0], &p[1], &u, &cu))
                    .collect();
            }
            rows.pop()
        };
        let lift = product(&weighted_mix(&side(0)?, &side(1)?, &v, &cv), &world);
        let rail: Vec<_> = rail.iter().map(|p| p[axis].clone()).collect();
        let bound = lift
            .iter()
            .zip(product(&rail, &denom))
            .zip(&common)
            .map(|((a, b), w)| (a - b).abs() / w)
            .max()?;
        squared += &bound * &bound;
    }
    sqrt_upper(squared)
}

fn sqrt_upper(squared: Q) -> Option<f64> {
    if squared.is_zero() {
        return Some(0.);
    }
    let mut bound = squared.to_f64()?.next_up().sqrt();
    while Q::from_float(bound)?.pow(2) < squared {
        bound = bound.next_up();
    }
    Some(bound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_trim_and_reversed_elevated_edge() {
        let knots = vec![0., 0., 1., 1.];
        let surface = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: knots.clone(),
            knots_v: knots.clone(),
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let pc = Curve {
            degree: 1,
            knots: knots.clone(),
            weights: vec![1., 1.],
            periodic: false,
            control_points: vec![vec![1., 0.], vec![0., 0.]],
        };
        let mut owned = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            weights: vec![1.; 3],
            periodic: false,
            control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![1., 0., 0.]],
        };
        assert_eq!(boundary_upper(&owned, &pc, &surface, true), Some(0.));
        let mut segment = pc.clone();
        segment.control_points = vec![vec![0.75, 0.], vec![0.25, 0.]];
        let mut restricted = owned.clone();
        restricted.control_points[0][0] = 0.25;
        restricted.control_points[2][0] = 0.75;
        assert_eq!(
            boundary_upper(&restricted, &segment, &surface, true),
            Some(0.)
        );
        assert!(boundary_upper(&restricted, &segment, &surface, false).unwrap() >= 0.5);
        owned.control_points[1][2] = 0.01;
        assert!(boundary_upper(&owned, &pc, &surface, true).unwrap() >= 0.005);
        let trim = Curve {
            degree: 1,
            knots,
            weights: vec![1., 3.],
            control_points: vec![vec![0., 0.], vec![1., 1.]],
            periodic: false,
        };
        let mut edge = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            weights: vec![3., 2., 1.],
            control_points: vec![vec![1., 1., 0.], vec![0.75, 0.75, 0.], vec![0., 0., 0.]],
            periodic: false,
        };
        assert_eq!(upper(&edge, &trim, &surface, true), Some(0.));
        // Insert a knot at 1/2 in the trim alone. The inserted Euclidean
        // pole is 3/4 because its homogeneous weight is 2.
        let split_trim = Curve {
            degree: 1,
            knots: vec![0., 0., 0.5, 1., 1.],
            control_points: vec![vec![0., 0.], vec![0.75, 0.75], vec![1., 1.]],
            weights: vec![1., 2., 3.],
            periodic: false,
        };
        assert_eq!(upper(&edge, &split_trim, &surface, true), Some(0.));
        for pole in &mut edge.control_points {
            pole[2] = 0.125;
        }
        let bound = upper(&edge, &split_trim, &surface, true).unwrap();
        assert!((0.125..=0.125_f64.next_up()).contains(&bound));
    }
}

/// Compare a full panel rail with the projected support trim. The caller
/// certifies the graph chart (affine X, fractional-linear signed Y).
pub fn projected_errors(
    rail: &Curve,
    reverse: bool,
    trim: &Curve,
    weights: &[f64],
    sign: f64,
) -> Option<[Q; 2]> {
    let left = Spline::new(rail, reverse)?;
    let right = Spline::new(trim, false)?;
    let mut breaks = left.knots.clone();
    breaks.extend_from_slice(&right.knots);
    breaks.sort();
    breaks.dedup();
    let w0 = Q::from_float(*weights.first()?)?;
    let w1 = Q::from_float(*weights.get(1)?)?;
    let sign = Q::from_float(sign)?;
    let mut error = [Q::zero(), Q::zero()];
    for (l, r) in left.spans(&breaks)?.into_iter().zip(right.spans(&breaks)?) {
        let col = |p: &[Vec<Q>], k: usize| p.iter().map(|v| v[k].clone()).collect::<Vec<_>>();
        let (u, v, w) = (col(&r, 0), col(&r, 1), col(&r, 2));
        let d: Vec<_> = w
            .iter()
            .zip(&v)
            .map(|(h, y)| &w0 * (h - y) + &w1 * y)
            .collect();
        let y: Vec<_> = v.iter().map(|a| &sign * &w1 * a).collect();
        let projected = [product(&u, &d), product(&y, &w)];
        let den = product(&w, &d);
        let lw = col(&l, 3);
        let divisor = product(&lw, &den);
        for k in 0..2 {
            let a = product(&col(&l, k), &den);
            let b = product(&projected[k], &lw);
            for ((x, y), w) in a.into_iter().zip(b).zip(&divisor) {
                if w <= &Q::zero() {
                    return None;
                }
                error[k] = error[k].clone().max((x - y).abs() / w);
            }
        }
    }
    Some(error)
}
