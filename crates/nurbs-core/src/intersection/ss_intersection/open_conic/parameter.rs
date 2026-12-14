//! Enumerate the real conic by directions of all lines through a known
//! boundary point. Between successive rim events an affine branch cannot
//! enter or leave the compact square, including at a projective pole.
use super::{Arc, Budget, H, Point, Poly, Q, Result, bounded, ensure, error, integer};
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;

fn in_unit(v: &Q) -> bool {
    !v.is_negative() && *v <= Q::one()
}

fn roots(a: &Q, b: &Q, c: &Q) -> Result<Vec<Q>> {
    if a.is_zero() {
        if b.is_zero() {
            ensure(!c.is_zero(), "A whole side is coincident")?;
            return Ok(vec![]);
        }
        return Ok(Some(-c / b).filter(in_unit).into_iter().collect());
    }
    let denominator = a + a;
    let d = b * b - &denominator * (c + c);
    if d.is_negative() {
        return Ok(vec![]);
    }
    let vertex = -b / &denominator;
    let end = a + b + c;
    if (c * &end).is_positive() && (!in_unit(&vertex) || (a * c).is_negative()) {
        return Ok(vec![]);
    }
    let s = Q::new(d.numer().sqrt(), d.denom().sqrt());
    ensure(
        &s * &s == d,
        "A non-rational rim event requires algebraic isolation",
    )?;
    Ok([(-b - &s) / &denominator, (-b + s) / denominator]
        .into_iter()
        .filter(in_unit)
        .collect())
}

fn crossings(poly: &Poly) -> Result<BTreeSet<Point>> {
    let mut points = BTreeSet::new();
    for x in [Q::zero(), Q::one()] {
        for axis in 0..2 {
            let [c, b, a] = [0, 1, 2].map(|j| {
                let at = |i: usize| if axis == 0 { &poly[i][j] } else { &poly[j][i] };
                at(0) + &x * (at(1) + &x * at(2))
            });
            for y in roots(&a, &b, &c)? {
                points.insert(if axis == 0 {
                    [x.clone(), y]
                } else {
                    [y, x.clone()]
                });
            }
        }
    }
    ensure(
        points.len() >= 2 && points.len() % 2 == 0,
        "No paired transverse conic events",
    )?;
    Ok(points)
}

fn point(h: &H) -> Point {
    [&h[0] / &h[2], &h[1] / &h[2]]
}
fn inside(h: &H) -> bool {
    !h[2].is_zero() && point(h).iter().all(|v| v.is_positive() && *v < Q::one())
}

fn mid(a: &H, b: &H) -> H {
    std::array::from_fn(|i| (&a[i] + &b[i]) / integer(2))
}
fn split(mut arc: Arc, depth: usize, out: &mut Vec<Arc>, work: &mut Budget) -> Result<()> {
    work.charge(16)?;
    ensure(
        arc.iter().flatten().all(bounded),
        "Conic coefficient size exceeds limit",
    )?;
    if arc[0][2].is_negative() {
        for v in arc.iter_mut().flatten() {
            *v = -v.clone();
        }
    }
    if arc
        .iter()
        .all(|h| h[2].is_positive() && point(h).iter().all(in_unit))
    {
        out.push(arc);
        return Ok(());
    }
    ensure(
        depth < 16,
        "Failed to separate a positive conic hull from a rim",
    )?;
    let left = mid(&arc[0], &arc[1]);
    let right = mid(&arc[1], &arc[2]);
    let m = mid(&left, &right);
    let [a, _, b] = arc;
    split([a, left, m.clone()], depth + 1, out, work)?;
    split([m, right, b], depth + 1, out, work)
}

pub(super) fn branches(poly: &Poly, work: &mut Budget) -> Result<Vec<Vec<Arc>>> {
    work.charge(144)?;
    let (a, b, c) = (&poly[2][0], &poly[1][1], &poly[0][2]);
    let (d, e, f) = (&poly[1][0], &poly[0][1], &poly[0][0]);
    let det = integer(4) * a * c * f + b * d * e - a * e * e - c * d * d - b * b * f;
    ensure(!det.is_zero(), "The conic is degenerate")?;
    let events = crossings(poly)?;
    let p = events.first().ok_or_else(|| error("No rational anchor"))?;
    let grad = [
        (a + a) * &p[0] + b * &p[1] + d,
        (c + c) * &p[1] + b * &p[0] + e,
    ];
    let mut slopes = BTreeSet::from([Q::zero()]);
    for t in &events {
        // At the anchor the second intersection is the anchor itself
        // precisely on its tangent. All other points give a unique secant.
        let [dx, dy] = if p == t {
            [-&grad[1], grad[0].clone()]
        } else {
            [&t[0] - &p[0], &t[1] - &p[1]]
        };
        if !dx.is_zero() {
            slopes.insert(dy / dx);
        }
    }
    let mut directions = vec![[Q::zero(), -Q::one()]];
    directions.extend(slopes.into_iter().map(|m| [Q::one(), m]));
    directions.push([Q::zero(), Q::one()]);
    let h = |[x, y]: &Point| {
        let w = a * x * x + b * x * y + c * y * y;
        let l = &grad[0] * x + &grad[1] * y;
        [&p[0] * &w - &l * x, &p[1] * &w - l * y, w]
    };
    let mut spans = Vec::new();
    for window in directions.windows(2) {
        work.charge(52)?;
        let m = h(&[&window[0][0] + &window[1][0], &window[0][1] + &window[1][1]]);
        if !inside(&m) {
            spans.push(vec![]);
            continue;
        }
        let first = h(&window[0]);
        let last = h(&window[1]);
        let middle = std::array::from_fn(|i| (&m[i] - &first[i] - &last[i]) / integer(2));
        let mut arcs = vec![];
        split([first, middle, last], 0, &mut arcs, work)?;
        spans.push(arcs);
    }
    let start = spans
        .iter()
        .position(Vec::is_empty)
        .ok_or_else(|| error("Interior rim contact"))?;
    spans.rotate_left(start);
    let mut branches = Vec::new();
    let mut current = vec![];
    let mut ends = BTreeSet::new();
    for mut segment in spans.into_iter().chain(std::iter::once(vec![])) {
        if !segment.is_empty() {
            current.append(&mut segment);
            continue;
        }
        if current.is_empty() {
            continue;
        }
        ends.insert(point(&current[0][0]));
        ends.insert(point(&current[current.len() - 1][2]));
        branches.push(std::mem::take(&mut current));
    }
    ensure(
        ends == events && branches.len() * 2 == events.len(),
        "Isolated or interior rim contact",
    )?;
    Ok(branches)
}
