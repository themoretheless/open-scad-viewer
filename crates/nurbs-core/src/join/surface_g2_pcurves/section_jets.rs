//! Correlated transverse jets across a common rational Bezier section.
//! A local change of transverse parameter and homogeneous scale is chosen at
//! one endpoint. Its residual is enclosed on the entire requested interval.
use super::*;
use crate::surface_measure::jets;

type H = [I; 4];

fn eligible(s: &Surface, p: &Curve, reverse: bool, u: f64) -> bool {
    let clamped = |knots: &[f64], d: usize| {
        knots.len() == 2 * (d + 1)
            && knots[..=d].iter().all(|&k| k == 0.)
            && knots[d + 1..].iter().all(|&k| k == 1.)
    };
    !s.periodic_u
        && !s.periodic_v
        && (2..=8).contains(&s.degree_u)
        && (2..=5).contains(&s.degree_v)
        && clamped(&s.knots_u, s.degree_u)
        && clamped(&s.knots_v, s.degree_v)
        && !p.periodic
        && p.degree == 1
        && clamped(&p.knots, 1)
        && p.weights[0] == p.weights[1]
        && p.control_points[usize::from(reverse)] == [u, 0.]
        && p.control_points[usize::from(!reverse)] == [u, 1.]
}

fn row(s: &Surface, i: usize, j: usize) -> Result<H> {
    let w = I::point(s.weights[i][j]);
    let mut out = [w; 4];
    for (k, item) in out[..3].iter_mut().enumerate() {
        *item = w.mul(I::point(s.control_points[i][j][k]))?;
    }
    Ok(out)
}

fn transverse(s: &Surface, end: bool, j: usize) -> Result<[H; 3]> {
    let p = s.degree_u;
    let [a, b, c] = if end { [p, p - 1, p - 2] } else { [0, 1, 2] };
    let h = row(s, a, j)?;
    let near = row(s, b, j)?;
    let far = row(s, c, j)?;
    let mut result = [h; 3];
    for k in 0..4 {
        result[1][k] =
            near[k]
                .sub(h[k])?
                .mul(I::point(if end { -(p as f64) } else { p as f64 }))?;
        result[2][k] = far[k]
            .sub(near[k])?
            .sub(near[k].sub(h[k])?)?
            .mul(I::point((p * (p - 1)) as f64))?;
    }
    Ok(result)
}

fn eval(rows: &[H], range: [f64; 2]) -> Result<H> {
    let mut values = rows.to_vec();
    let t = I::new(range[0], range[1])?;
    for count in (1..rows.len()).rev() {
        for i in 0..count {
            for k in 0..4 {
                values[i][k] = values[i][k].add(t.mul(values[i + 1][k].sub(values[i][k])?)?)?;
            }
        }
    }
    for k in 0..4 {
        values[0][k] = values[0][k].intersect(
            rows.iter().map(|h| h[k].lo).fold(f64::INFINITY, f64::min),
            rows.iter()
                .map(|h| h[k].hi)
                .fold(f64::NEG_INFINITY, f64::max),
        )?;
    }
    Ok(values[0])
}

pub(super) fn upper(
    charts: SeamCharts<'_>,
    range: [f64; 2],
    work: &mut usize,
    max: usize,
) -> Result<Option<[f64; 2]>> {
    let [a, b] = charts.s;
    if !eligible(a, charts.p[0], charts.reverse[0], 1.)
        || !eligible(b, charts.p[1], charts.reverse[1], 0.)
        || a.control_points.last() != b.control_points.first()
        || a.weights.last() != b.weights.first()
        || max.saturating_sub(*work) < 4
    {
        return Ok(None);
    }
    *work += 4;
    let side = |s: &Surface, u: f64, v: [f64; 2]| {
        jets::calculate_partial_stable_up_to(s, [s.degree_u, s.degree_v], [[u, u], v], [None; 2], 2)
    };
    let left = side(a, 1., [0., 0.])?;
    let right = side(b, 0., [0., 0.])?;
    let mid = |i: I| i.lo * 0.5 + i.hi * 0.5;
    let k = (0..3)
        .max_by(|&i, &j| {
            mid(right[1][0][i])
                .abs()
                .total_cmp(&mid(right[1][0][j]).abs())
        })
        .unwrap();
    let speed = mid(right[1][0][k]);
    let scale = mid(left[1][0][k]) / speed;
    let acceleration = (mid(left[2][0][k]) - scale * scale * mid(right[2][0][k])) / speed;
    if !(scale > 0. && scale.is_finite() && acceleration.is_finite()) {
        return Ok(None);
    }
    let scale = I::point(scale);
    let acceleration = I::point(acceleration);
    let square = scale.mul(scale)?;
    let l = transverse(a, true, 0)?;
    let r = transverse(b, false, 0)?;
    let gauge = I::point(mid(l[1][3].sub(scale.mul(r[1][3])?)?.div(l[0][3])?));
    let twice = I::point(2.);
    let mixed = acceleration.add(twice.mul(gauge)?.mul(scale)?)?;
    let gauge2 = I::point(mid(l[2][3]
        .sub(square.mul(r[2][3])?)?
        .sub(mixed.mul(r[1][3])?)?
        .div(l[0][3])?));
    let zero = [I::point(0.); 4];
    let rows = a.degree_v + 1;
    let mut h = vec![zero; rows];
    let mut first = vec![zero; rows];
    let mut second = vec![zero; rows];
    let mut new_u = vec![zero; rows];
    for j in 0..rows {
        let l = transverse(a, true, j)?;
        let r = transverse(b, false, j)?;
        h[j] = l[0];
        for k in 0..4 {
            new_u[j][k] = scale.mul(r[1][k])?.add(gauge.mul(r[0][k])?)?;
            first[j][k] = new_u[j][k].sub(l[1][k])?;
            second[j][k] = square
                .mul(r[2][k])?
                .add(mixed.mul(r[1][k])?)?
                .add(gauge2.mul(r[0][k])?)?
                .sub(l[2][k])?;
        }
    }
    let derivative = |values: &[H]| -> Result<H> {
        let mut d = vec![zero; rows - 1];
        for j in 0..rows - 1 {
            for k in 0..4 {
                d[j][k] = I::point(a.degree_v as f64).mul(values[j + 1][k].sub(values[j][k])?)?;
            }
        }
        eval(&d, range)
    };
    let w = eval(&h, range)?[3];
    let wv = derivative(&h)?[3];
    let wu = eval(&new_u, range)?[3];
    let uv = derivative(&first)?;
    let u = eval(&first, range)?;
    let uu = eval(&second, range)?;
    let base = side(a, 1., range)?;
    let mut delta = [[[I::point(0.); 3]; 4]; 4];
    for k in 0..3 {
        let p = base[0][0][k];
        let du = u[k].sub(p.mul(u[3])?)?.div(w)?;
        delta[1][0][k] = du;
        delta[1][1][k] = uv[k]
            .sub(p.mul(uv[3])?)?
            .sub(base[0][1][k].mul(u[3])?)?
            .sub(du.mul(wv)?)?
            .div(w)?;
        delta[2][0][k] = uu[k]
            .sub(p.mul(uu[3])?)?
            .sub(twice.mul(base[1][0][k].mul(u[3])?.add(du.mul(wu)?)?)?)?
            .div(w)?;
    }
    Ok(crate::surface_collar::world_difference_bounds(&base, &delta, 10000)?.0)
}
