//! Compare source Bezier spans at the same normalized traversal parameter.
use super::*;

struct Span {
    start: Q,
    end: Q,
    controls: Net,
}

fn spans(c: &Curve, reverse: bool, work: &mut Work) -> Option<Vec<Span>> {
    let degree = c.degree;
    if c.periodic
        || !(1..=12).contains(&degree)
        || c.control_points.len() > 256
        || c.control_points.first()?.len() != 3
    {
        return None;
    }
    let [lo, hi] = c.domain();
    let mut out = Vec::new();
    let mut i = 0;
    let mut previous = None;
    while i < c.knots.len() {
        let value = c.knots[i];
        let count = c.knots[i..].iter().take_while(|&&k| k == value).count();
        let endpoint = i == 0 || i + count == c.knots.len();
        if count != degree + usize::from(endpoint) {
            return None;
        }
        let mut t = ratio(value, lo, hi, work)?;
        if reverse {
            t = Q::one() - t;
        }
        if let Some(start) = previous {
            let offset = out.len() * degree;
            let range = offset..=offset + degree;
            let mut controls = net(
                c.control_points.get(range.clone())?,
                c.weights.get(range)?,
                work,
            )?;
            if reverse {
                controls.reverse();
                out.push(Span {
                    start: t.clone(),
                    end: start,
                    controls,
                });
            } else {
                out.push(Span {
                    start,
                    end: t.clone(),
                    controls,
                });
            }
        }
        previous = Some(t);
        i += count;
    }
    if reverse {
        out.reverse();
    }
    Some(out)
}

fn window(span: &Span, start: &Q, end: &Q, work: &mut Work) -> Option<Net> {
    if start == &span.start && end == &span.end {
        return Some(span.controls.clone());
    }
    let width = &span.end - &span.start;
    restrict(
        &span.controls,
        &((start - &span.start) / &width),
        &((end - &span.start) / width),
        work,
    )
}

pub(super) fn within(
    a: &Curve,
    b: &Curve,
    reverse: bool,
    tol: f64,
    work: &mut Work,
) -> Option<bool> {
    let a = spans(a, false, work)?;
    let b = spans(b, reverse, work)?;
    compare_spans(&a, &b, tol, work)
}

fn compare_spans(a: &[Span], b: &[Span], tol: f64, work: &mut Work) -> Option<bool> {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let left = (&a[i].start).max(&b[j].start);
        let right = (&a[i].end).min(&b[j].end);
        let x = window(&a[i], left, right, work)?;
        let y = window(&b[j], left, right, work)?;
        if !compare(&x, &y, tol, work)? {
            let half = Q::new(1.into(), 2.into());
            for (lo, hi) in [(Q::zero(), half.clone()), (half, Q::one())] {
                let x = restrict(&x, &lo, &hi, work)?;
                let y = restrict(&y, &lo, &hi, work)?;
                if !compare(&x, &y, tol, work)? {
                    return Some(false);
                }
            }
        }
        let advance_a = &a[i].end == right;
        let advance_b = &b[j].end == right;
        i += usize::from(advance_a);
        j += usize::from(advance_b);
    }
    Some(i == a.len() && j == b.len() && !a.is_empty())
}

/// Exact homogeneous restriction of a ruled chart to a constant-v line.
/// End parameters must be source knots; interior knots retain their exact clocks.
pub(crate) fn ruled_iso(
    c: &Curve,
    p: &Curve,
    s: &Surface,
    reversed: bool,
    tol: f64,
    work: &mut Work,
) -> Option<bool> {
    if p.periodic
        || p.degree != 1
        || p.control_points.len() != 2
        || p.weights[0] != p.weights[1]
        || p.knots[0] != p.knots[1]
        || p.knots[2] != p.knots[3]
        || s.periodic_u
        || s.periodic_v
        || s.degree_v != 1
        || s.knots_v.len() != 4
        || s.knots_v[0] != s.knots_v[1]
        || s.knots_v[2] != s.knots_v[3]
        || !(1..=12).contains(&s.degree_u)
        || s.control_points.len() > 256
    {
        return None;
    }
    let a = &p.control_points[usize::from(reversed)];
    let b = &p.control_points[usize::from(!reversed)];
    if a[1] != b[1] || a[0] == b[0] || !s.knots_u.contains(&a[0]) || !s.knots_u.contains(&b[0]) {
        return None;
    }
    let v = ratio(a[1], s.knots_v[1], s.knots_v[2], work)?;
    if v < Q::zero() || v > Q::one() {
        return None;
    }
    let complement = Q::one() - &v;
    let mut knots = s.knots_u.clone();
    knots.dedup();
    let degree = s.degree_u;
    if knots.iter().enumerate().any(|(i, k)| {
        s.knots_u.iter().filter(|x| *x == k).count()
            != degree + usize::from(i == 0 || i + 1 == knots.len())
    }) {
        return None;
    }
    let mut trace = Vec::new();
    for (index, pair) in knots.windows(2).enumerate() {
        if pair[0] < a[0].min(b[0]) || pair[1] > a[0].max(b[0]) {
            continue;
        }
        let mut controls = Vec::new();
        for row in index * degree..=index * degree + degree {
            let h = net(&s.control_points[row], &s.weights[row], work)?;
            let mut point = std::array::from_fn(|_| Q::zero());
            for (k, value) in point.iter_mut().enumerate() {
                let left = work.mul(&complement, &h[0][k])?;
                let right = work.mul(&v, &h[1][k])?;
                *value = work.add(&left, &right)?;
            }
            controls.push(point);
        }
        let mut start = ratio(pair[0], a[0], b[0], work)?;
        let mut end = ratio(pair[1], a[0], b[0], work)?;
        if start > end {
            std::mem::swap(&mut start, &mut end);
            controls.reverse();
        }
        trace.push(Span {
            start,
            end,
            controls,
        });
    }
    if a[0] > b[0] {
        trace.reverse();
    }
    compare_spans(&spans(c, false, work)?, &trace, tol, work)
}
