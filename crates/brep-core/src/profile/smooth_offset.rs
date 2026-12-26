//! Offset of a curved region as smooth curves.
//!
//! Lines and circles move exactly. Every other span is followed by cubics that
//! share position and tangent with the exact offset at their ends. Gaps at
//! corners are closed by exact arcs, overlaps are cut at the crossing. Where a
//! part of the boundary disappears, the moved boundary crosses itself instead,
//! and only its parts at the full distance from the source are kept. Nothing
//! here decides whether the result is the whole region offset: the caller
//! compares it with an independently built polygon by `stays_near`.
use crate::{Curve, Error, Result, bezier_profile};
use nurbs_core::intersection::{ContactClass, intersect_curve_curve_report};

type P2 = [f64; 2];
/// Curves of a result; the profile proofs take no more.
const MAX_CURVES: usize = 128;
/// Turning between two spans that still counts as smooth.
const SMOOTH: f64 = 1e-7;

fn refused(message: &str) -> Error {
    Error::new("BREP_UNSUPPORTED_SMOOTH_OFFSET", message)
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn apart(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Point, unit direction, and derivative of the offset at a parameter.
struct Moved {
    source: P2,
    along: P2,
    point: P2,
    slope: P2,
}

fn moved(curve: &Curve, t: f64, distance: f64) -> Result<Moved> {
    let (moved, growth) = moved_anyway(curve, t, distance)?;
    if growth <= 1e-3 {
        return Err(refused("The boundary turns tighter than the offset"));
    }
    Ok(moved)
}

/// The same where the boundary may turn tighter than the offset, with the
/// speed of the offset relative to that of the source.
fn moved_anyway(curve: &Curve, t: f64, distance: f64) -> Result<(Moved, f64)> {
    let [low, high] = curve.domain();
    let at = curve.evaluate(t.clamp(low, high))?;
    let (Some(d1), Some(d2)) = (at.d1, at.d2) else {
        return Err(refused("The boundary has no direction at a point"));
    };
    let speed = d1[0].hypot(d1[1]);
    if !speed.is_finite() || speed <= 1e-9 {
        return Err(refused("The boundary has no direction at a point"));
    }
    // A direction along an axis is kept exact, so that the pieces around it
    // run one way.
    let along = [d1[0] / speed, d1[1] / speed].map(|v| if v.abs() < 1e-12 { 0. } else { v });
    let curvature = cross([d1[0], d1[1]], [d2[0], d2[1]]) / speed.powi(3);
    let growth = 1. + distance * curvature;
    if !growth.is_finite() {
        return Err(refused("The boundary has no direction at a point"));
    }
    let source = [at.point[0], at.point[1]];
    let moved = Moved {
        source,
        along,
        point: [
            source[0] + distance * along[1],
            source[1] - distance * along[0],
        ],
        slope: along.map(|v| v * speed * growth),
    };
    Ok((moved, growth))
}

fn bezier(degree: usize, points: Vec<P2>, weights: Vec<f64>) -> Curve {
    Curve {
        degree,
        knots: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights,
        periodic: false,
    }
}

fn first(curve: &Curve) -> Option<P2> {
    curve.control_points.first().map(|p| [p[0], p[1]])
}
fn last(curve: &Curve) -> Option<P2> {
    curve.control_points.last().map(|p| [p[0], p[1]])
}

/// The exact offset of a straight or circular span.
fn exact(curve: &Curve, distance: f64) -> Result<Option<Curve>> {
    let [low, high] = curve.domain();
    let at = |i: usize| low + (high - low) * i as f64 / 8.;
    let samples = (0..=8)
        .map(|i| moved(curve, at(i), 0.))
        .collect::<Result<Vec<_>>>()?;
    let (start, end) = (&samples[0], &samples[8]);
    let size = apart(start.source, end.source).max(apart(start.source, samples[4].source));
    let shift = |by: P2| {
        let mut out = curve.clone();
        for p in &mut out.control_points {
            p[0] += by[0];
            p[1] += by[1];
        }
        out
    };
    let straight = curve.control_points.iter().all(|p| {
        let p = [p[0] - start.source[0], p[1] - start.source[1]];
        cross(p, start.along).abs() <= 1e-12 * size
    });
    if straight {
        return Ok(Some(shift([
            distance * start.along[1],
            -distance * start.along[0],
        ])));
    }
    if curve.degree != 2 {
        return Ok(None);
    }
    // The normals of a circle meet in its centre.
    let turn = cross(start.along, samples[4].along);
    if turn.abs() < 1e-9 {
        return Ok(None);
    }
    let chord = [
        samples[4].source[0] - start.source[0],
        samples[4].source[1] - start.source[1],
    ];
    let radius = dot(chord, samples[4].along) / turn;
    let centre = [
        start.source[0] - radius * start.along[1],
        start.source[1] + radius * start.along[0],
    ];
    if samples
        .iter()
        .any(|s| (apart(s.source, centre) - radius.abs()).abs() > 1e-11 * radius.abs().max(size))
    {
        return Ok(None);
    }
    let factor = (radius + distance) / radius;
    if factor <= 1e-3 {
        return Err(refused("The boundary turns tighter than the offset"));
    }
    let mut out = curve.clone();
    for p in &mut out.control_points {
        for axis in 0..2 {
            p[axis] = centre[axis] + (p[axis] - centre[axis]) * factor;
        }
    }
    Ok(Some(out))
}

/// The cubic with the ends and end directions of the offset that follows it
/// closest between them, and how far it leaves it.
fn fit(curve: &Curve, ends: [f64; 2], distance: f64) -> Result<Option<(Curve, f64)>> {
    const SAMPLES: usize = 9;
    let [low, high] = ends;
    let (a, b) = (moved(curve, low, distance)?, moved(curve, high, distance)?);
    if dot(a.along, b.along) < 0.3 {
        return Ok(None);
    }
    let chord = apart(a.point, b.point);
    let third = (high - low) / 3.;
    let mut handles = [&a, &b].map(|end| end.slope[0].hypot(end.slope[1]) * third);
    let cubic = |handles: [f64; 2]| {
        let at = |end: &Moved, by: f64| {
            [
                end.point[0] + by * end.along[0],
                end.point[1] + by * end.along[1],
            ]
        };
        [a.point, at(&a, handles[0]), at(&b, -handles[1]), b.point]
    };
    let place = |points: &[P2; 4], s: f64| {
        let r = 1. - s;
        let w = [r * r * r, 3. * r * r * s, 3. * r * s * s, s * s * s];
        [0, 1].map(|axis| (0..4).map(|i| w[i] * points[i][axis]).sum::<f64>())
    };
    // The parameter of the offset next to each sample slides along with it.
    let mut near = [0.; SAMPLES];
    for (i, t) in near.iter_mut().enumerate() {
        *t = low + (high - low) * (i + 1) as f64 / (SAMPLES + 1) as f64;
    }
    let mut worst = f64::INFINITY;
    for round in 0..8 {
        let points = cubic(handles);
        let mut normal = [[0.; 2]; 2];
        let mut right = [0.; 2];
        let mut far = 0_f64;
        for (i, t) in near.iter_mut().enumerate() {
            let s = (i + 1) as f64 / (SAMPLES + 1) as f64;
            let p = place(&points, s);
            let mut exact = moved(curve, *t, distance)?;
            for _ in 0..2 {
                let slide = dot(exact.along, [p[0] - exact.point[0], p[1] - exact.point[1]]);
                let speed = exact.slope[0].hypot(exact.slope[1]);
                *t = (*t + slide / speed).clamp(low, high);
                exact = moved(curve, *t, distance)?;
            }
            let off = cross(exact.along, [p[0] - exact.point[0], p[1] - exact.point[1]]);
            far = far.max(apart(p, exact.point));
            let r = 1. - s;
            let row = [
                3. * r * r * s * cross(exact.along, a.along),
                -3. * r * s * s * cross(exact.along, b.along),
            ];
            for j in 0..2 {
                right[j] -= row[j] * off;
                for k in 0..2 {
                    normal[j][k] += row[j] * row[k];
                }
            }
        }
        worst = far;
        let determinant = normal[0][0] * normal[1][1] - normal[0][1] * normal[1][0];
        if round == 7 || determinant <= 1e-14 * normal[0][0] * normal[1][1] {
            break;
        }
        let step = [
            (right[0] * normal[1][1] - right[1] * normal[0][1]) / determinant,
            (right[1] * normal[0][0] - right[0] * normal[1][0]) / determinant,
        ];
        let next = [handles[0] + step[0], handles[1] + step[1]];
        if next.iter().any(|h| !(0.05 * chord..=chord).contains(h)) {
            break;
        }
        handles = next;
    }
    let points = cubic(handles);
    Ok(Some((bezier(3, points.to_vec(), vec![1.; 4]), worst)))
}

/// Cubics within `accuracy` of the offset of `curve` between two parameters.
fn follow(
    curve: &Curve,
    ends: [f64; 2],
    distance: f64,
    accuracy: f64,
    depth: u8,
    out: &mut Vec<Curve>,
) -> Result<()> {
    let [low, high] = ends;
    if let Some((mut cubic, worst)) = fit(curve, ends, distance)?
        && worst <= accuracy
    {
        if let Some(start) = out.last().and_then(last) {
            cubic.control_points[0] = start.to_vec();
        }
        out.push(cubic);
        return Ok(());
    }
    if depth == 0 || out.len() >= MAX_CURVES {
        return Err(refused("The offset needs too many curves"));
    }
    let middle = (low + high) / 2.;
    follow(curve, [low, middle], distance, accuracy, depth - 1, out)?;
    follow(curve, [middle, high], distance, accuracy, depth - 1, out)
}

/// Parameters of a span where it runs along an axis, between its ends.
fn turning_points(curve: &Curve) -> Result<Vec<f64>> {
    const STEPS: usize = 16;
    let [low, high] = curve.domain();
    let at = |i: usize| low + (high - low) * i as f64 / STEPS as f64;
    let along = |t: f64| moved(curve, t, 0.).map(|m| m.along);
    let samples = (0..=STEPS)
        .map(|i| along(at(i)))
        .collect::<Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for axis in 0..2 {
        for i in 0..STEPS {
            if i > 0 && samples[i][axis] == 0. {
                out.push(at(i));
            }
            if samples[i][axis] * samples[i + 1][axis] >= 0. {
                continue;
            }
            let (mut a, mut b) = (at(i), at(i + 1));
            for _ in 0..60 {
                let middle = (a + b) / 2.;
                if along(middle)?[axis] * samples[i][axis] > 0. {
                    a = middle;
                } else {
                    b = middle;
                }
            }
            out.push(b);
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * (high - low));
    out.retain(|t| *t - low > 1e-9 * (high - low) && high - *t > 1e-9 * (high - low));
    Ok(out)
}

/// One smooth span of the source and the curves of its offset.
struct Span {
    ends: [Moved; 2],
    curves: Vec<Curve>,
}

fn span(curve: &Curve, distance: f64, accuracy: f64) -> Result<Span> {
    let [low, high] = curve.domain();
    let ends = [moved(curve, low, distance)?, moved(curve, high, distance)?];
    let mut curves = Vec::new();
    if let Some(curve) = exact(curve, distance)? {
        curves.push(curve);
    } else {
        let mut from = low;
        for to in turning_points(curve)?.into_iter().chain([high]) {
            follow(curve, [from, to], distance, accuracy, 10, &mut curves)?;
            from = to;
        }
    }
    Ok(Span { ends, curves })
}

/// The moved span with a chord in place of every part that turns tighter than
/// the offset: nothing of such a part remains.
fn span_anyway(curve: &Curve, distance: f64, accuracy: f64) -> Result<Span> {
    const STEPS: usize = 64;
    /// Relative speed below which the offset is no longer followed.
    const SLOW: f64 = 0.02;
    if let Ok(span) = span(curve, distance, accuracy) {
        return Ok(span);
    }
    let [low, high] = curve.domain();
    let at = |i: usize| low + (high - low) * i as f64 / STEPS as f64;
    let good = |t: f64| Ok::<_, Error>(moved_anyway(curve, t, distance)?.1 > SLOW);
    let mut stops = turning_points(curve)?;
    let mut previous = good(low)?;
    for i in 0..STEPS {
        let next = good(at(i + 1))?;
        if next != previous {
            // Stop on the side that is still followed.
            let (mut a, mut b) = (at(i), at(i + 1));
            for _ in 0..50 {
                let middle = (a + b) / 2.;
                if good(middle)? == previous {
                    a = middle;
                } else {
                    b = middle;
                }
            }
            stops.push(if previous { a } else { b });
        }
        previous = next;
    }
    stops.push(high);
    stops.sort_by(f64::total_cmp);
    let mut curves: Vec<Curve> = Vec::new();
    let mut from = low;
    for to in stops {
        if to - from <= 1e-9 * (high - low) {
            continue;
        }
        if good((from + to) / 2.)? {
            follow(curve, [from, to], distance, accuracy, 10, &mut curves)?;
        } else {
            let start = match curves.last().and_then(last) {
                Some(start) => start,
                None => moved_anyway(curve, from, distance)?.0.point,
            };
            let end = moved_anyway(curve, to, distance)?.0.point;
            curves.push(bezier(1, vec![start, end], vec![1.; 2]));
        }
        from = to;
    }
    Ok(Span {
        ends: [
            moved_anyway(curve, low, distance)?.0,
            moved_anyway(curve, high, distance)?.0,
        ],
        curves,
    })
}

/// Arcs about a corner of the source from one moved end to the other.
fn arcs(centre: P2, from: P2, to: P2, turn: f64) -> Vec<Curve> {
    let count = if turn.abs() > std::f64::consts::FRAC_PI_2 + 1e-9 {
        2
    } else {
        1
    };
    let half = turn / count as f64 / 2.;
    let radius = [from[0] - centre[0], from[1] - centre[1]];
    let turned = |angle: f64, scale: f64| {
        let (sin, cos) = angle.sin_cos();
        [
            centre[0] + scale * (cos * radius[0] - sin * radius[1]),
            centre[1] + scale * (sin * radius[0] + cos * radius[1]),
        ]
    };
    (0..count)
        .map(|i| {
            let start = 2. * half * i as f64;
            let a = if i == 0 { from } else { turned(start, 1.) };
            let b = if i + 1 == count {
                to
            } else {
                turned(start + 2. * half, 1.)
            };
            let middle = turned(start + half, 1. / half.cos());
            bezier(2, vec![a, middle, b], vec![1., half.cos(), 1.])
        })
        .collect()
}

fn lift(curve: &Curve) -> Curve {
    let mut curve = curve.clone();
    for p in &mut curve.control_points {
        p.push(0.);
    }
    curve
}

/// Cut two overlapping runs at the crossing next to their common corner.
fn cut(before: &mut Vec<Curve>, after: &mut Vec<Curve>, tolerance: f64) -> Result<()> {
    let mut pairs: Vec<_> = (0..before.len())
        .flat_map(|i| (0..after.len()).map(move |j| (i, j)))
        .collect();
    let count = before.len();
    pairs.sort_by_key(|(i, j)| (count - 1 - i) + j);
    for (i, j) in pairs {
        let report = intersect_curve_curve_report(&lift(&before[i]), &lift(&after[j]), None)?;
        if !report.report.unresolved.is_empty() {
            return Err(refused("A corner of the offset is unresolved"));
        }
        // The crossing nearest to the corner along the first run.
        let Some(event) = report
            .report
            .components
            .iter()
            .max_by(|a, b| a.first.total_cmp(&b.first))
        else {
            continue;
        };
        if event.contact != ContactClass::Transverse || event.residual > tolerance {
            return Err(refused("A corner of the offset is unresolved"));
        }
        let mut kept = before[i].trim(before[i].domain()[0], event.first)?;
        let mut rest = after[j].trim(event.second, after[j].domain()[1])?;
        let (Some(a), Some(b)) = (last(&kept), first(&rest)) else {
            return Err(refused("A corner of the offset is unresolved"));
        };
        let point = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        if let Some(p) = kept.control_points.last_mut() {
            *p = point.to_vec();
        }
        rest.control_points[0] = point.to_vec();
        before.truncate(i);
        before.push(kept);
        after.splice(..=j, [rest]);
        return Ok(());
    }
    Err(refused("A part of the boundary disappears"))
}

/// Move a boundary with the material on its left outwards by `distance`.
/// With `crossing`, overlaps at corners stay and lead through the corner.
fn move_wire(
    wire: &[Curve],
    distance: f64,
    accuracy: f64,
    tolerance: f64,
    crossing: bool,
) -> Result<Vec<Curve>> {
    let mut spans = Vec::new();
    for curve in wire {
        let [low, high] = curve.domain();
        let mut knots: Vec<f64> = curve
            .knots
            .iter()
            .copied()
            .filter(|k| (low..=high).contains(k))
            .collect();
        knots.dedup();
        let mut pieces = knots
            .windows(2)
            .map(|k| curve.trim(k[0], k[1]))
            .collect::<nurbs_core::Result<Vec<_>>>()?;
        bezier_profile::rejoin(curve, &mut pieces);
        for piece in &pieces {
            spans.push(if crossing {
                span_anyway(piece, distance, accuracy)?
            } else {
                span(piece, distance, accuracy)?
            });
        }
        if spans.len() > MAX_CURVES {
            return Err(refused("The offset needs too many curves"));
        }
    }
    let count = spans.len();
    let mut joints: Vec<Vec<Curve>> = Vec::with_capacity(count);
    for i in 0..count {
        let next = (i + 1) % count;
        let (a, b) = (&spans[i].ends[1], &spans[next].ends[0]);
        if apart(a.source, b.source) > tolerance {
            return Err(refused("The boundary is not closed"));
        }
        let turn = cross(a.along, b.along).atan2(dot(a.along, b.along));
        if turn.abs() <= SMOOTH && apart(a.point, b.point) <= tolerance {
            let point = b.point.to_vec();
            if let Some(p) = spans[i]
                .curves
                .last_mut()
                .and_then(|c| c.control_points.last_mut())
            {
                *p = point.clone();
            }
            if let Some(c) = spans[next].curves.first_mut() {
                c.control_points[0] = point;
            }
            joints.push(Vec::new());
        } else if turn.abs() > std::f64::consts::PI - 1e-6 {
            return Err(refused("The boundary turns back at a corner"));
        } else if turn * distance > 0. {
            let ends = [
                spans[i].curves.last().and_then(last),
                spans[next].curves.first().and_then(first),
            ];
            let [Some(from), Some(to)] = ends else {
                return Err(refused("A part of the boundary disappears"));
            };
            joints.push(arcs(a.source, from, to, turn));
        } else if crossing {
            let ends = [
                spans[i].curves.last().and_then(last),
                spans[next].curves.first().and_then(first),
            ];
            let [Some(from), Some(to)] = ends else {
                return Err(refused("A part of the boundary disappears"));
            };
            let through = |a: P2, b: P2| bezier(1, vec![a, b], vec![1.; 2]);
            joints.push(vec![through(from, a.source), through(a.source, to)]);
        } else {
            if i == next {
                return Err(refused("A part of the boundary disappears"));
            }
            let mut before = std::mem::take(&mut spans[i].curves);
            let mut after = std::mem::take(&mut spans[next].curves);
            cut(&mut before, &mut after, tolerance)?;
            spans[i].curves = before;
            spans[next].curves = after;
            joints.push(Vec::new());
        }
    }
    Ok(spans
        .into_iter()
        .zip(joints)
        .flat_map(|(span, joint)| span.curves.into_iter().chain(joint))
        .collect())
}

/// Distance from a point to the source, whose curves are given with points at
/// even steps of their parameters.
fn distance_to(p: P2, source: &[(Curve, Vec<P2>)]) -> Result<f64> {
    let mut best = f64::INFINITY;
    for (curve, points) in source {
        let far: Vec<f64> = points.iter().map(|q| apart(p, *q)).collect();
        let [low, high] = curve.domain();
        let last = points.len() - 1;
        for i in 0..=last {
            let (before, after) = (i.saturating_sub(1), (i + 1).min(last));
            // Only a nearest point can lead below the best distance so far.
            let reach = apart(points[before], points[after]);
            if far[i] > far[before] || far[i] > far[after] || far[i] - reach > best {
                continue;
            }
            let at = |t: f64| -> Result<f64> {
                let q = curve.evaluate(t.clamp(low, high))?.point;
                Ok(apart(p, [q[0], q[1]]))
            };
            let step = (high - low) / last as f64;
            let (mut a, mut b) = (low + step * before as f64, low + step * after as f64);
            for _ in 0..40 {
                let third = (b - a) / 3.;
                if at(a + third)? < at(b - third)? {
                    b -= third;
                } else {
                    a += third;
                }
            }
            best = best.min(at((a + b) / 2.)?).min(far[i]);
        }
    }
    Ok(best)
}

/// The boundaries of a region moved by `distance`, outwards where it is
/// positive.
pub fn offset(
    loops: &[Vec<Curve>],
    distance: f64,
    accuracy: f64,
    tolerance: f64,
) -> Result<Vec<Vec<Curve>>> {
    if !(distance.is_finite() && distance != 0. && accuracy.is_finite() && accuracy > 0.) {
        return Err(refused("The offset needs a distance and an accuracy"));
    }
    let loops = bezier_profile::orient_even_odd(
        &bezier_profile::one_way_spans(loops, tolerance)?,
        tolerance,
    )?;
    let moved = |crossing: bool| {
        loops
            .iter()
            .map(|wire| move_wire(wire, distance, accuracy, tolerance, crossing))
            .collect::<Result<Vec<_>>>()
    };
    let checked = |moved: Vec<Vec<Curve>>| {
        if moved.iter().map(Vec::len).sum::<usize>() > MAX_CURVES {
            return Err(refused("The offset needs too many curves"));
        }
        if moved.is_empty() {
            return Err(refused("Nothing remains of the region"));
        }
        bezier_profile::validate_profile(&moved, tolerance)?;
        Ok(moved)
    };
    moved(false).and_then(checked).or_else(|_| {
        let source = sampled(loops.iter().flatten())?;
        // The rest of the moved boundary lies nearer to another part of the
        // source; the score of a part tells by how much.
        let parts = bezier_profile::scored_parts(&moved(true)?, tolerance, |part| {
            Ok(distance_to(middle_of(part)?, &source)? - distance.abs())
        })?;
        const SLACK: f64 = 4.;
        // A short part at a shallow crossing is nearer by less than the
        // accuracy, and with a wrong choice the boundary does not close.
        let kept = |slack: f64, single: bool| -> Result<Vec<Vec<Curve>>> {
            let kept =
                bezier_profile::assemble_parts(&parts, -slack * accuracy, single, tolerance)?;
            let kept = checked(kept)?;
            // What was dropped in doubt must run along the result.
            let result = sampled(kept.iter().flatten())?;
            for (part, score) in &parts {
                if *score >= -SLACK * accuracy
                    && distance_to(middle_of(part)?, &result)? > 4. * SLACK * accuracy
                {
                    return Err(refused("A part of the boundary disappears"));
                }
            }
            Ok(kept)
        };
        kept(SLACK, false).or_else(|first| {
            [4., 2., 1., 0.5, 0.25]
                .into_iter()
                .find_map(|slack| kept(slack, true).ok())
                .ok_or(first)
        })
    })
}

fn middle_of(curve: &Curve) -> Result<P2> {
    let [low, high] = curve.domain();
    let p = curve.evaluate((low + high) / 2.)?.point;
    Ok([p[0], p[1]])
}

/// Curves with points at even steps of their parameters, for `distance_to`.
fn sampled<'a>(curves: impl Iterator<Item = &'a Curve>) -> Result<Vec<(Curve, Vec<P2>)>> {
    const STEPS: usize = 32;
    curves
        .map(|curve| {
            let [low, high] = curve.domain();
            let points = (0..=STEPS)
                .map(|i| {
                    let t = low + (high - low) * i as f64 / STEPS as f64;
                    let p = curve.evaluate(t.min(high))?.point;
                    Ok([p[0], p[1]])
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((curve.clone(), points))
        })
        .collect()
}

/// A boundary as a chain of points, and how far the curves leave its chords.
fn chain(wire: &[Curve]) -> Result<(Vec<P2>, f64)> {
    let mut points = Vec::new();
    let mut sag = 0_f64;
    for curve in wire {
        if curve.degree == 1 {
            points.extend(curve.control_points.iter().map(|p| [p[0], p[1]]));
            points.pop();
            continue;
        }
        const STEPS: usize = 48;
        let [low, high] = curve.domain();
        let step = (high - low) / STEPS as f64;
        for i in 0..STEPS {
            let from = low + step * i as f64;
            let ends = [from, from + step].map(|t| curve.evaluate(t.min(high)));
            let [a, b] = ends;
            let (a, b) = (a?, b?);
            let middle = curve.evaluate(from + step / 2.)?.point;
            points.push([a.point[0], a.point[1]]);
            let chord = [
                (a.point[0] + b.point[0]) / 2.,
                (a.point[1] + b.point[1]) / 2.,
            ];
            // Twice the middle deviation: these pieces have no inner detail.
            sag = sag.max(2. * apart(chord, [middle[0], middle[1]]));
        }
    }
    Ok((points, sag))
}

fn to_segment(p: P2, a: P2, b: P2) -> f64 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let length = dot(along, along);
    let t = if length > 0. {
        (dot([p[0] - a[0], p[1] - a[1]], along) / length).clamp(0., 1.)
    } else {
        0.
    };
    apart(p, [a[0] + t * along[0], a[1] + t * along[1]])
}

/// Whether every point of the closed chain `a` lies within `limit` of `b`.
fn within(a: &[P2], b: &[P2], limit: f64) -> bool {
    fn covered(p: P2, q: P2, chain: &[P2], limit: f64, depth: u8) -> bool {
        // Distance to one segment is convex, so its ends bound the whole.
        let single = (0..chain.len()).any(|i| {
            let (c, d) = (chain[i], chain[(i + 1) % chain.len()]);
            to_segment(p, c, d) <= limit && to_segment(q, c, d) <= limit
        });
        if single || depth == 0 {
            return single;
        }
        let middle = [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2.];
        covered(p, middle, chain, limit, depth - 1) && covered(middle, q, chain, limit, depth - 1)
    }
    (0..a.len()).all(|i| covered(a[i], a[(i + 1) % a.len()], b, limit, 12))
}

/// Whether the boundaries of `curves` and `polygons` pair up, each within
/// `limit` of the other along its whole length.
pub fn stays_near(curves: &[Vec<Curve>], polygons: &[Vec<Curve>], limit: f64) -> Result<bool> {
    if curves.len() != polygons.len() {
        return Ok(false);
    }
    let mut free = polygons
        .iter()
        .map(|wire| chain(wire).map(|c| c.0))
        .collect::<Result<Vec<_>>>()?;
    for wire in curves {
        let (points, sag) = chain(wire)?;
        let limit = limit - sag;
        let Some(&start) = points.first() else {
            return Ok(false);
        };
        let gap = |ring: &Vec<P2>| {
            (0..ring.len()).fold(f64::INFINITY, |gap, i| {
                gap.min(to_segment(start, ring[i], ring[(i + 1) % ring.len()]))
            })
        };
        let Some(at) = (0..free.len()).min_by(|&i, &j| gap(&free[i]).total_cmp(&gap(&free[j])))
        else {
            return Ok(false);
        };
        let ring = free.swap_remove(at);
        if limit <= 0. || !within(&points, &ring, limit) || !within(&ring, &points, limit) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
#[path = "smooth_offset_tests.rs"]
mod tests;
