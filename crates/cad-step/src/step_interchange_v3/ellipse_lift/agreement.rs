//! Continuous comparison of a file's angular UV spline with the height of a
//! cylindrical plane section h(u) = c + a cos u + b sin u. All operations on
//! the spline and polynomial enclosures round outwards. No log or trig library
//! error estimate enters the comparison.
use super::*;
use nurbs_core::interval_eval::Interval as I;

const ORDER: usize = 40;
const LIMIT: f64 = 5e-6;
type Pair = [I; 2];

fn num(a: f64) -> I {
    I::point(a)
}
fn magnitude(x: I) -> f64 {
    x.lo.abs().max(x.hi.abs())
}
fn mix(a: I, b: I, t: I) -> Result<I> {
    a.mul(num(1.).sub(t)?)?.add(b.mul(t)?)
}

/// Restrict a nonrational B-spline to one Bézier span by successive
/// evaluations of its polar form. Avoid fitting at sampled parameters.
fn bezier(pc: &Curve, j: usize, angle: f64, length: f64) -> Result<Vec<Pair>> {
    let d = pc.degree;
    let k = &pc.knots;
    let base = pc.control_points[j - d..=j]
        .iter()
        .map(|p| Ok([num(p[0]).mul(num(angle))?, num(p[1]).mul(num(length))?]))
        .collect::<Result<Vec<Pair>>>()?;
    let mut out = Vec::with_capacity(d + 1);
    for i in 0..=d {
        let mut row = base.clone();
        for r in 1..=d {
            let x = num(k[j + usize::from(r > d - i)]);
            for l in (r..=d).rev() {
                let start = num(k[j - d + l]);
                let t = x.sub(start)?.div(num(k[j + 1 + l - r]).sub(start)?)?;
                for axis in 0..2 {
                    row[l][axis] = mix(row[l - 1][axis], row[l][axis], t)?;
                }
            }
        }
        out.push(row[d]);
    }
    Ok(out)
}

/// Multiply a Bernstein polynomial by an affine function, and add a
/// constant. Handles both Horner evaluation and ordinary degree elevation.
fn step(source: &[I], a: I, b: I, c: I) -> Result<Vec<I>> {
    let n = source.len();
    let mut target = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let mut x = c;
        if i < n {
            let w = num((n - i) as f64).div(num(n as f64))?;
            x = x.add(source[i].mul(a)?.mul(w)?)?;
        }
        if i > 0 {
            let w = num(i as f64).div(num(n as f64))?;
            x = x.add(source[i - 1].mul(b)?.mul(w)?)?;
        }
        target.push(x);
    }
    Ok(target)
}

fn certify(p: &[Pair], h: [f64; 3]) -> Result<()> {
    let [c, x, y] = h;
    let n = p.len() - 1;
    let a = p[0][0];
    let b = p[n][0];
    if magnitude(a).max(magnitude(b)) > 7. {
        return Err(refuse("Elliptic parameter path exceeds one chart"));
    }
    // |h'| <= |x| + |y|. Bound the difference between actual angle and
    // the affine segment joining the two ends in the same Bernstein basis.
    let mut deviation = 0_f64;
    for (i, &[u, _]) in p.iter().enumerate() {
        let t = num(i as f64).div(num(n as f64))?;
        deviation = deviation.max(magnitude(u.sub(mix(a, b, t)?)?));
    }
    // Taylor remainder is bounded by (|x|+|y|)*7^41/41! < 1.34e-15*(|x|+|y|).
    let extra = num(x.abs())
        .add(num(y.abs()))?
        .mul(num(deviation).add(num(1.34e-15))?)?
        .hi;
    let mut coeff = Vec::with_capacity(ORDER + 1);
    let mut factorial = num(1.);
    for k in 0..=ORDER {
        if k > 0 {
            factorial = factorial.mul(num(k as f64))?;
        }
        let t = num([x, y, -x, -y][k % 4]).div(factorial)?;
        coeff.push(if k == 0 { t.add(num(c))? } else { t });
    }
    let mut expected = vec![coeff[ORDER]];
    for k in (0..ORDER).rev() {
        expected = step(&expected, a, b, coeff[k])?;
    }
    let mut actual = p.iter().map(|p| p[1]).collect::<Vec<_>>();
    for _ in n..ORDER {
        actual = step(&actual, num(1.), num(1.), num(0.))?;
    }
    for (g, f) in actual.into_iter().zip(expected) {
        if num(magnitude(g.sub(f)?)).add(num(extra))?.hi > LIMIT {
            return Err(refuse(
                "Angular STEP pcurve does not certify the elliptic cylinder section",
            ));
        }
    }
    Ok(())
}

pub(super) fn verify(pc: &Curve, angle: f64, length: f64, h: [f64; 3]) -> Result<usize> {
    let n = pc.control_points.len();
    let d = pc.degree;
    let [lo, hi] = pc.domain();
    if pc.periodic
        || !(1..=16).contains(&d)
        || n > 512
        || pc.control_points.iter().any(|p| p.len() != 2)
        || pc.weights.iter().any(|w| *w != pc.weights[0])
        || pc.knots[0] != lo
        || pc.knots[n + d] != hi
        || h.iter().any(|x| !x.is_finite())
    {
        return Err(refuse(
            "Expected a finite clamped polynomial angular pcurve",
        ));
    }
    let u0 = pc.control_points[0][0] * angle;
    let u1 = pc.control_points[n - 1][0] * angle;
    let sign = (u1 - u0).signum();
    if u0.min(u1).abs() > 1e-10
        || (u0.max(u1) - TAU).abs() > 1e-10
        || !pc
            .control_points
            .windows(2)
            .all(|p| sign * (p[1][0] - p[0][0]) > 0.)
        || pc.knots[d + 1..n].windows(d + 1).any(|k| k[0] == k[d])
    {
        return Err(refuse(
            "Elliptic parameter path must cover one continuous revolution",
        ));
    }
    let mut count = 0;
    for j in d..n {
        if pc.knots[j] < pc.knots[j + 1] {
            let span = bezier(pc, j, angle, length)?;
            certify(&span, h)?;
            count += 1;
        }
    }
    Ok(count)
}
