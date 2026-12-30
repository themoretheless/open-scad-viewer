//! Where two curves come together: single crossings, common ends and common
//! stretches. The whole length of both curves is searched.
use super::nodes::around;
use super::patches::{Arc, arcs, divided, meeting, meeting_there};
use super::*;
use nurbs_core::curve::Curve;

const SEEDS: usize = 8;
const CELLS: usize = 8_000;
const DEPTH: usize = 40;
/// How often a piece is divided before the curves are taken for touching.
const BESIDE: usize = 10;
/// Curves that touch at a known point come apart slowly; a crossing beside it that rises
/// less than this many times over the distance of one point is not told from it.
const RISE: f64 = 1e4;

/// Point and speed of a curve; next to a full knot when it has none there.
pub(super) fn moving(curve: &Curve, t: f64) -> Result<(V3, V3)> {
    let [a, b] = curve.domain();
    // The curves of both solids are valid, which every call would check again.
    let value = curve.evaluate_validated(t.clamp(a, b))?;
    let p = &value.point;
    let h = 1e-9 * (b - a);
    let d = match value.d1 {
        Some(d) => d,
        None => (curve.evaluate_validated(if t + h > b { t - h } else { t + h })?.d1)
            .ok_or_else(|| unsupported("An edge stands still at one of its points"))?,
    };
    Ok(([p[0], p[1], p[2]], [d[0], d[1], d[2]]))
}

/// Direction of a curve at a parameter.
pub(super) fn heading(curve: &Curve, t: f64) -> Result<V3> {
    unit(moving(curve, t)?.1)
        .ok_or_else(|| unsupported("An edge stands still at one of its points"))
}

/// The nearest point of a curve: parameter and distance.
pub(super) fn nearest(curve: &Curve, p: V3) -> Result<(f64, f64)> {
    let [a, b] = curve.domain();
    let mut marks = vec![a];
    marks.extend(curve.knots.iter().copied().filter(|&k| a < k && k < b));
    marks.push(b);
    marks.dedup();
    let mut best = (a, f64::INFINITY);
    let mut step = b - a;
    for w in marks.windows(2) {
        let n = if curve.degree == 1 { 1 } else { SEEDS };
        for i in 0..=n {
            let t = w[0] + (w[1] - w[0]) * i as f64 / n as f64;
            let far = dist(moving(curve, t)?.0, p);
            if far < best.1 {
                best = (t, far);
                step = (w[1] - w[0]) / n as f64;
            }
        }
    }
    // The distance falls along each Newton step or the step is halved.
    for _ in 0..60 {
        let (q, d) = moving(curve, best.0)?;
        let speed = dot(d, d);
        if speed <= 0. {
            break;
        }
        let full = dot(sub(p, q), d) / speed;
        let mut by = full.clamp(-step, step);
        let mut moved = false;
        while by.abs() > 1e-16 * (b - a) {
            let t = (best.0 + by).clamp(a, b);
            let far = dist(moving(curve, t)?.0, p);
            if far < best.1 {
                best = (t, far);
                moved = true;
                // Beside narrow knots the first step may be far too short.
                if by.abs() >= step && full.abs() > step {
                    step *= 4.;
                }
                break;
            }
            by *= 0.5;
        }
        if !moved {
            break;
        }
    }
    Ok(best)
}

/// Where two curves pass each other: parameters and distance.
fn passing(c: &Curve, d: &Curve, start: Uv) -> Result<(Uv, f64)> {
    let ([a0, a1], [b0, b1]) = (c.domain(), d.domain());
    let mut x = start;
    for _ in 0..30 {
        let ((p, dp), (q, dq)) = (moving(c, x[0])?, moving(d, x[1])?);
        let gap = sub(q, p);
        let (aa, ab, bb) = (dot(dp, dp), dot(dp, dq), dot(dq, dq));
        let det = aa * bb - ab * ab;
        if det <= 1e-14 * aa * bb {
            break;
        }
        let (r, s) = (dot(gap, dp), dot(gap, dq));
        let by = [(r * bb - s * ab) / det, (r * ab - s * aa) / det];
        let next = [(x[0] + by[0]).clamp(a0, a1), (x[1] + by[1]).clamp(b0, b1)];
        let small = (next[0] - x[0]).abs() <= 1e-15 * (a1 - a0)
            && (next[1] - x[1]).abs() <= 1e-15 * (b1 - b0);
        x = next;
        if small {
            break;
        }
    }
    let far = dist(moving(c, x[0])?.0, moving(d, x[1])?.0);
    Ok((x, far))
}

/// Where two curves touch: next to a piece of the first one its direction turns over that
/// of the second one while they are within `near`.
fn touch(c: &Curve, d: &Curve, piece: Uv, near: f64) -> Result<Option<Uv>> {
    let [a, b] = c.domain();
    let wide = piece[1] - piece[0];
    let mut range = [(piece[0] - wide).max(a), (piece[1] + wide).min(b)];
    let turn = |t: f64| -> Result<V3> {
        let (p, along) = moving(c, t)?;
        let (s, _) = nearest(d, p)?;
        Ok(cross(along, moving(d, s)?.1))
    };
    let first = turn(range[0])?;
    if dot(first, turn(range[1])?) >= 0. {
        return Ok(None);
    }
    for _ in 0..60 {
        let t = range[0].midpoint(range[1]);
        range[usize::from(dot(first, turn(t)?) < 0.)] = t;
    }
    let t = range[0].midpoint(range[1]);
    let (s, far) = nearest(d, moving(c, t)?.0)?;
    Ok((far <= near).then_some([t, s]))
}

/// Pairs of parameters where two curves are within `near`: every crossing,
/// and the ends of every common stretch.
pub(super) fn contacts(
    c: &Curve,
    d: &Curve,
    near: f64,
    guard: &mut BudgetGuard,
) -> Result<Vec<Uv>> {
    let mut out: Vec<Uv> = Vec::new();
    for t in c.domain() {
        let (s, far) = nearest(d, moving(c, t)?.0)?;
        if far <= near {
            out.push([t, s]);
        }
    }
    for s in d.domain() {
        let (t, far) = nearest(c, moving(d, s)?.0)?;
        if far <= near {
            out.push([t, s]);
        }
    }
    let settled = |out: &mut Vec<Uv>| -> Result<()> {
        out.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut kept: Vec<Uv> = Vec::new();
        for x in out.drain(..) {
            let p = moving(c, x[0])?.0;
            let mut same = false;
            for y in &kept {
                // The two ends of a closed curve are one point twice.
                let far = (x[0] - y[0]).abs() > 0.5 * (c.domain()[1] - c.domain()[0])
                    || (x[1] - y[1]).abs() > 0.5 * (d.domain()[1] - d.domain()[0]);
                same |= !far && dist(moving(c, y[0])?.0, p) <= 2. * near;
            }
            if !same {
                kept.push(x);
            }
        }
        *out = kept;
        Ok(())
    };
    settled(&mut out)?;
    for w in out.windows(2) {
        // A line through the start of a circle meets it again halfway around.
        let mut common = true;
        for part in [0.5, 0.29, 0.77] {
            let p = moving(c, w[0][0] + part * (w[1][0] - w[0][0]))?.0;
            common = common && nearest(d, p)?.1 <= near;
        }
        if common {
            return Ok(out);
        }
    }
    let mut open: Vec<(Arc, Arc)> = Vec::new();
    let (first, second) = (arcs(c, c.domain())?, arcs(d, d.domain())?);
    let [own, theirs] =
        [&first, &second].map(|all| all.iter().map(|a| around(&a.hull)).collect::<Vec<_>>());
    let pairs = meeting(&own, &theirs, near)
        .ok_or_else(|| unsupported("Two edges have too many pieces next to each other"))?;
    for (i, j) in pairs {
        open.push((first[i].clone(), second[j].clone()));
    }
    let mut ends: Vec<V3> = (out.iter())
        .map(|x| Ok(moving(c, x[0])?.0))
        .collect::<Result<_>>()?;
    let mut cells = 0usize;
    while let Some((x, y)) = open.pop() {
        guard.tick()?;
        let middles = [&x.hull, &y.hull].map(|h| {
            let [low, high] = around(h);
            [0, 1, 2].map(|k| low[k].midpoint(high[k]))
        });
        let axes = [x.across(&y), unit(sub(middles[1], middles[0]))];
        if divided(&x.hull, &y.hull, &axes, near) {
            continue;
        }
        let known = |p: &V3| ends.iter().any(|q| dist(*p, *q) <= 4. * near);
        if x.hull.iter().all(known) || y.hull.iter().all(known) {
            continue;
        }
        cells += 1;
        if cells > CELLS || x.depth.max(y.depth) > DEPTH {
            return Err(unsupported("Two edges touch instead of crossing"));
        }
        if x.crosses(&y) {
            let start = [
                x.range[0].midpoint(x.range[1]),
                y.range[0].midpoint(y.range[1]),
            ];
            let (at, far) = passing(c, d, start)?;
            if far <= near && x.reaches(at[0]) && y.reaches(at[1]) {
                out.push(at);
                continue;
            }
        }
        if meeting_there(&x, &y, &ends, RISE * near) {
            continue;
        }
        // Side by side for long: they may touch in between.
        if x.depth.max(y.depth) == BESIDE
            && let Some(at) = touch(c, d, x.range, near)?
        {
            let p = moving(c, at[0])?.0;
            if !ends.iter().any(|q| dist(p, *q) <= 2. * near) {
                ends.push(p);
                out.push(at);
            }
        }
        if x.size() >= y.size() {
            open.extend(x.split().map(|x| (x, y.clone())));
        } else {
            open.extend(y.split().map(|y| (x.clone(), y)));
        }
    }
    settled(&mut out)?;
    Ok(out)
}
