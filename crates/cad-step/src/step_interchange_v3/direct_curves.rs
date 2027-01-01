//! AP242 direct edge curves and their certified surface pullbacks.
//! Direct EDGE_CURVE geometry carries no authored UV curve; the spatial curve
//! is bounded by its vertices and pulled back within the declared tolerance.
use super::*;

fn direct_circle_arc(
    origin: &[f64],
    x: &[f64],
    y: &[f64],
    [major, minor]: [f64; 2],
    start: f64,
    mut end: f64,
) -> Result<Curve> {
    if !(major > 0. && minor > 0. && major.is_finite() && minor.is_finite()) {
        return Err(refuse("AP242 direct CIRCLE radius must be positive"));
    }
    while end <= start {
        end += std::f64::consts::TAU;
    }
    if end - start > std::f64::consts::TAU + 1e-10 {
        return Err(refuse("AP242 direct CIRCLE sweep exceeds one revolution"));
    }
    let pieces = ((end - start) / std::f64::consts::FRAC_PI_2).ceil().max(1.) as usize;
    let mut control_points = Vec::new();
    let mut weights = Vec::new();
    let mut knots = vec![0., 0., 0.];
    for piece in 0..pieces {
        let a = start + (end - start) * piece as f64 / pieces as f64;
        let b = start + (end - start) * (piece + 1) as f64 / pieces as f64;
        let middle = (a + b) / 2.;
        let weight = ((b - a) / 2.).cos();
        let point = |angle: f64, factor: f64| {
            (0..3)
                .map(|axis| {
                    origin[axis] + factor * (major * x[axis] * angle.cos() + minor * y[axis] * angle.sin())
                })
                .collect::<Vec<_>>()
        };
        if piece == 0 {
            control_points.push(point(a, 1.));
            weights.push(1.);
        }
        control_points.push(point(middle, 1. / weight));
        weights.push(weight);
        control_points.push(point(b, 1.));
        weights.push(1.);
        if piece + 1 < pieces {
            knots.extend([(piece + 1) as f64; 2]);
        }
    }
    knots.extend([pieces as f64; 3]);
    let curve = Curve {
        degree: 2,
        knots,
        control_points,
        weights,
        periodic: false,
    };
    curve.validate()?;
    Ok(curve)
}

/// Bound an AP242 direct LINE/CIRCLE/B-spline exclusively by its authored edge
/// vertices. The unbounded basis is never retained as an edge, and no
/// length-based trim is invented. Point inversion and branch selection are
/// unique per curve kind. A vertex may miss its curve by the declared
/// `tolerance_mm`; the curve itself stays as authored.
#[allow(clippy::too_many_arguments)]
pub(crate) fn direct_bounded_curve(
    entities: &BTreeMap<usize, Entity>,
    geometry: usize,
    start: &[f64],
    end: &[f64],
    closed: bool,
    same_sense: bool,
    scale: f64,
    tolerance_mm: f64,
) -> Result<Curve> {
    let near = tolerance_mm.clamp(1e-7, edge_refit::REACH_MM);
    let parts = components(entities, geometry)?;
    let mut direct_types = parts.iter().filter_map(|(kind, _)| {
        matches!(*kind, "LINE" | "CIRCLE" | "ELLIPSE" | "B_SPLINE_CURVE_WITH_KNOTS").then_some(*kind)
    });
    let kind = direct_types
        .next()
        .ok_or_else(|| refuse("AP242 direct EDGE_CURVE geometry must be LINE, CIRCLE, ELLIPSE or B-spline"))?;
    if direct_types.next().is_some() {
        return Err(refuse(
            "AP242 direct EDGE_CURVE has ambiguous curve components",
        ));
    }
    match kind {
        "LINE" => direct_line_curve(entities, &parts, start, end, same_sense, scale, near),
        "CIRCLE" => direct_circle_curve(
            entities, &parts, geometry, start, end, closed, same_sense, scale, near,
        ),
        "ELLIPSE" => direct_ellipse_curve(entities, &parts, start, end, closed, same_sense, scale, near),
        _ => direct_bspline_curve(entities, geometry, start, end, closed, same_sense, scale, near),
    }
}

fn direct_line_curve(
    entities: &BTreeMap<usize, Entity>,
    parts: &[(&str, &[Value])],
    start: &[f64],
    end: &[f64],
    same_sense: bool,
    scale: f64,
    near: f64,
) -> Result<Curve> {
    let args = component(parts, "LINE").unwrap();
    if args.len() != 3 {
        return Err(refuse("LINE argument count mismatch"));
    }
    let origin = point(entities, one_ref(&args[1], "LINE point")?, 3, scale)?;
    let axis = vector(entities, one_ref(&args[2], "LINE vector")?, 3, scale)?;
    let length = axis[0].hypot(axis[1]).hypot(axis[2]);
    let direction = axis.iter().map(|x| x / length).collect::<Vec<_>>();
    let station = |p: &[f64]| -> Result<f64> {
        let t: f64 = (0..3).map(|i| (p[i] - origin[i]) * direction[i]).sum();
        let residual: f64 = (0..3)
            .map(|i| (p[i] - origin[i] - t * direction[i]).powi(2))
            .sum();
        if !t.is_finite() || !residual.is_finite() || residual > near * near {
            return Err(refuse(
                "AP242 direct EDGE_CURVE vertex is not uniquely on LINE: outside its support",
            ));
        }
        Ok(t)
    };
    let a = station(start)?;
    let b = station(end)?;
    if a == b || (b > a) != same_sense {
        return Err(refuse(
            "AP242 direct EDGE_CURVE vertex is not uniquely on LINE in the declared orientation: empty or reversed interval",
        ));
    }
    Curve::from_polyline(vec![start.to_vec(), end.to_vec()])
}

/// A general direct B-spline is authored in edge orientation when same_sense is
/// true; its clamped endpoints must be the edge vertices. Missing UV curves are
/// reconstructed by certified pullback later.
#[allow(clippy::too_many_arguments)]
fn direct_bspline_curve(
    entities: &BTreeMap<usize, Entity>,
    geometry: usize,
    start: &[f64],
    end: &[f64],
    one_vertex: bool,
    same_sense: bool,
    scale: f64,
    near: f64,
) -> Result<Curve> {
    let mut basis = curve_v5(entities, geometry, 3, scale, true)?;
    let [a, b] = basis.domain();
    if basis.periodic {
        // An edge has a start and an end, also when it is a whole closed curve.
        basis = basis.trim(a, b)?;
    }
    let first = basis.evaluate(a)?.point;
    let last = basis.evaluate(b)?.point;
    let error = |p: &[f64], q: &[f64]| -> f64 {
        p.iter().zip(q).map(|(x, y)| (x - y) * (x - y)).sum::<f64>().sqrt()
    };
    let scale_ref = start
        .iter()
        .chain(end)
        .chain(&first)
        .chain(&last)
        .fold(1.0_f64, |acc, value| acc.max(value.abs()));
    let limit = near.max(1e-9 * scale_ref);
    let one_place = one_vertex || error(start, end) <= 4. * f64::EPSILON * scale_ref;
    // The vertices may bound a part of a longer curve.
    let [from, to] = if same_sense { [start, end] } else { [end, start] };
    // On a closed curve two vertices near its start may bound a short arc or all but one, so
    // there only the nearest places tell. One vertex at both ends takes the whole curve.
    let miss = error(&first, from).max(error(&last, to));
    if miss <= limit && (one_place || error(&first, &last) > 2. * miss.max(1e-9 * scale_ref)) {
        return if same_sense { Ok(basis) } else { basis.reverse() };
    }
    if let (Some(mut from), Some(mut to)) = (parameter_near(&basis, from, limit)?, parameter_near(&basis, to, limit)?) {
        let least = 1e-9 * (b - a);
        let closed = error(&first, &last) <= limit;
        let between = (to - from).abs();
        if !one_place && (between <= least || closed && b - a - between <= least) {
            return Err(refuse("AP242 direct EDGE_CURVE is too short a part of its B-spline curve"));
        }
        // The start of a closed curve is its end as well.
        if closed && b - from <= least {
            from = a;
        }
        if closed && to - a <= least {
            to = b;
        }
        let part = if to - from > least {
            basis.trim(from, to)?
        } else if closed && (from - to > least || (from - to).abs() <= least) {
            joined(&basis.trim(from, b)?, &basis.trim(a, to)?)?
        } else {
            return Err(refuse("AP242 direct EDGE_CURVE takes no part of its B-spline curve"));
        };
        return if same_sense { Ok(part) } else { part.reverse() };
    }
    Err(refuse(
        "AP242 direct EDGE_CURVE vertex is not at the B-spline endpoints in the declared orientation",
    ))
}

/// Two parts of one closed curve that meet at its seam, one after the other.
fn joined(before: &Curve, after: &Curve) -> Result<Curve> {
    let (degree, split) = (before.degree, before.domain()[1]);
    let shift = split - after.domain()[0];
    // The weights at the seam may differ, a common factor changes nothing.
    let weight = |c: &Curve, i: usize| c.weights.get(i).copied().unwrap_or(1.);
    let factor = weight(before, before.control_points.len() - 1) / weight(after, 0);
    let mut out = before.clone();
    out.knots.truncate(before.knots.len() - 1);
    out.knots.extend(after.knots[degree + 1..].iter().map(|t| t + shift));
    out.control_points.extend_from_slice(&after.control_points[1..]);
    out.weights = (0..before.control_points.len()).map(|i| weight(before, i)).collect();
    out.weights.extend((1..after.control_points.len()).map(|i| factor * weight(after, i)));
    out.validate()?;
    Ok(out)
}

/// Parameter of the curve point nearest to `target`, if it is within `limit`.
pub(super) fn parameter_near(curve: &Curve, target: &[f64], limit: f64) -> Result<Option<f64>> {
    const CELLS_PER_SPAN: usize = 16;
    let [a, b] = curve.domain();
    let miss = |t: f64| -> Result<f64> {
        let p = curve.evaluate(t)?.point;
        Ok(p.iter().zip(target).fold(0_f64, |sum, (x, y)| sum.hypot(x - y)))
    };
    let cells = CELLS_PER_SPAN * curve.control_points.len();
    let station = |i: usize| if i == cells { b } else { a + (b - a) * i as f64 / cells as f64 };
    let mut best = (0, f64::INFINITY);
    for i in 0..=cells {
        let distance = miss(station(i))?;
        if distance < best.1 {
            best = (i, distance);
        }
    }
    let mut nearest = (station(best.0), best.1);
    // The start of a closed curve is its end, and the point may lie beside either.
    let other = if best.0 == 0 { cells } else if best.0 == cells { 0 } else { best.0 };
    for i in [best.0, other] {
        let (mut low, mut high) = (station(i.saturating_sub(1)), station((i + 1).min(cells)));
        for _ in 0..100 {
            let [left, right] = [low + (high - low) / 3., high - (high - low) / 3.];
            if miss(left)? <= miss(right)? { high = right } else { low = left }
        }
        for t in [low, high] {
            let distance = miss(t)?;
            if distance < nearest.1 {
                nearest = (t, distance);
            }
        }
    }
    Ok((nearest.1 <= limit).then_some(nearest.0))
}

#[allow(clippy::too_many_arguments)]
fn direct_circle_curve(
    entities: &BTreeMap<usize, Entity>,
    parts: &[(&str, &[Value])],
    geometry: usize,
    start: &[f64],
    end: &[f64],
    closed: bool,
    same_sense: bool,
    scale: f64,
    near: f64,
) -> Result<Curve> {
    // The bounded circle is rebuilt analytically below; still validate the
    // authored basis first so malformed basis entities fail before trimming.
    let _ = curve_v5(entities, geometry, 3, scale, true)?;
    if closed {
        // A closed circle must still start at the edge's start vertex: the
        // authored frame is not necessarily that vertex. Rebuilding the conic
        // around the vertex direction keeps the same analytic circle with an
        // exact seam.
        let args = component(parts, "CIRCLE")
            .ok_or_else(|| refuse("AP242 direct CIRCLE component is missing"))?;
        let (origin, x, y) = axis2(
            entities,
            one_ref(&args[1], "closed CIRCLE placement")?,
            3,
            scale,
        )?;
        let radius = number(&args[2], "closed CIRCLE radius")? * scale;
        let axis = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let rel = [
            start[0] - origin[0],
            start[1] - origin[1],
            start[2] - origin[2],
        ];
        let axial: f64 = rel.iter().zip(&axis).map(|(left, right)| left * right).sum();
        let radial = [
            rel[0] - axial * axis[0],
            rel[1] - axial * axis[1],
            rel[2] - axial * axis[2],
        ];
        let length = radial[0].hypot(radial[1]).hypot(radial[2]);
        let tolerance = near.max(1e-7 * radius);
        if !length.is_finite() || length == 0. || (length - radius).abs() > tolerance {
            return Err(refuse(
                "AP242 direct closed CIRCLE start vertex is not on its support",
            ));
        }
        let unit = [radial[0] / length, radial[1] / length, radial[2] / length];
        let normal = [
            axis[1] * unit[2] - axis[2] * unit[1],
            axis[2] * unit[0] - axis[0] * unit[2],
            axis[0] * unit[1] - axis[1] * unit[0],
        ];
        let mut rebuilt = conic_curve(&origin, &unit, &normal, radius, radius)?;
        if !same_sense {
            rebuilt = rebuilt.reverse()?;
        }
        return Ok(rebuilt);
    }
    let args = component(parts, "CIRCLE")
        .ok_or_else(|| refuse("AP242 direct CIRCLE component is missing"))?;
    let (origin, x, y) = axis2(
        entities,
        one_ref(&args[1], "direct CIRCLE placement")?,
        3,
        scale,
    )?;
    let radius = number(&args[2], "direct CIRCLE radius")? * scale;
    if !radius.is_finite() || radius <= 0. {
        return Err(refuse("AP242 direct CIRCLE radius must be positive"));
    }
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    let parameter = |target: &[f64]| -> Result<f64> {
        let relative = std::array::from_fn::<_, 3, _>(|axis| target[axis] - origin[axis]);
        let dot = |axis: &[f64]| relative.iter().zip(axis).map(|(a, b)| a * b).sum::<f64>();
        let u = dot(&x);
        let v = dot(&y);
        let residual = (u * u + v * v).sqrt() - radius;
        if !residual.is_finite() || residual.hypot(dot(&z)) > near {
            return Err(refuse(
                "AP242 direct CIRCLE vertex is not on the authored circle",
            ));
        }
        let mut angle = v.atan2(u);
        if !same_sense {
            angle = -angle;
        }
        if angle < 0. {
            angle += std::f64::consts::TAU;
        }
        Ok(angle)
    };
    let start_parameter = parameter(start)?;
    let end_parameter = parameter(end)?;
    let mut y = y;
    if !same_sense {
        y.iter_mut().for_each(|value| *value = -*value);
    }
    direct_circle_arc(&origin, &x, &y, [radius; 2], start_parameter, end_parameter)
}

/// The authored ellipse between its vertices. A closed one starts at its vertex.
#[allow(clippy::too_many_arguments)]
fn direct_ellipse_curve(
    entities: &BTreeMap<usize, Entity>,
    parts: &[(&str, &[Value])],
    start: &[f64],
    end: &[f64],
    closed: bool,
    same_sense: bool,
    scale: f64,
    near: f64,
) -> Result<Curve> {
    let args = component(parts, "ELLIPSE").ok_or_else(|| refuse("AP242 direct ELLIPSE component is missing"))?;
    if args.len() != 4 {
        return Err(refuse("ELLIPSE argument count mismatch"));
    }
    let (origin, x, mut y) = axis2(entities, one_ref(&args[1], "direct ELLIPSE placement")?, 3, scale)?;
    let radii = [
        number(&args[2], "direct ELLIPSE semi-axis")? * scale,
        number(&args[3], "direct ELLIPSE semi-axis")? * scale,
    ];
    if !radii.iter().all(|r| r.is_finite() && *r > 0.) {
        return Err(refuse("AP242 direct ELLIPSE semi-axes must be positive"));
    }
    if !same_sense {
        y.iter_mut().for_each(|value| *value = -*value);
    }
    let parameter = |target: &[f64]| -> Result<f64> {
        let along = |axis: &[f64]| (0..3).map(|i| (target[i] - origin[i]) * axis[i]).sum::<f64>();
        let angle = (along(&y) / radii[1]).atan2(along(&x) / radii[0]);
        let miss = (0..3)
            .map(|i| origin[i] + radii[0] * x[i] * angle.cos() + radii[1] * y[i] * angle.sin() - target[i])
            .fold(0_f64, |sum, d| sum.hypot(d));
        if !miss.is_finite() || miss > near {
            return Err(refuse("AP242 direct ELLIPSE vertex is not on the authored ellipse"));
        }
        Ok(angle.rem_euclid(std::f64::consts::TAU))
    };
    let first = parameter(start)?;
    let last = if closed { first + std::f64::consts::TAU } else { parameter(end)? };
    direct_circle_arc(&origin, &x, &y, radii, first, last)
}

fn direct_project(c3: &Curve, surface: &Surface, tolerance_mm: f64, cells: usize) -> Result<nurbs_core::curve_pullback::Report> {
    let report = nurbs_core::curve_pullback::project(
        c3,
        surface,
        nurbs_core::curve_pullback::Limits {
            tolerance: tolerance_mm.clamp(1e-10, 1e-2),
            max_segments: 256,
            max_iterations: 32,
            agreement_cells: cells,
        },
    )
    .map_err(|error| {
        refuse(format!(
            "AP242 direct EDGE_CURVE surface pullback failed: {}",
            error.message
        ))
    })?;
    Ok(report)
}

/// Seed a direct ruling from each authored quarter-turn chart. The trimmed
/// chart only proposes UV coordinates in the original parameter system; the
/// complete original-surface correspondence check below remains authoritative.
fn direct_quarter_seed_chart(surface: &Surface, piece: usize) -> Option<Surface> {
    if piece >= 4
        || surface.degree_u != 2
        || surface.control_points.len() != 9
        || surface.knots_u.len() != 12
        || surface.control_points[0] != surface.control_points[8]
        || surface.weights[0] != surface.weights[8]
    {
        return None;
    }
    let start = surface.knots_u[2];
    let end = surface.knots_u[9];
    let span = (end - start) / 4.;
    if !span.is_finite()
        || span <= 0.
        || (0..4).any(|piece| surface.knots_u[2 + piece * 2] != start + piece as f64 * span)
    {
        return None;
    }
    surface
        .trim([
            start + piece as f64 * span,
            start + (piece + 1) as f64 * span,
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.knots_v.len() - surface.degree_v - 1],
        ])
        .ok()
}

/// Shift a direct-edge pcurve by whole closed-chart periods so its control
/// hull lies in the authored chart. This preserves every lifted point while
/// letting downstream solid analysis evaluate the raw surface without
/// periodic wrapping.
fn fold_periodic_pcurve(pcurve: &mut Curve, surface: &Surface) -> (bool, bool) {
    let mut shifted = false;
    let mut did_snap = false;
    let axes = [
        (
            surface.periodic_u || surface.closed_u(),
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ),
        (
            surface.periodic_v || surface.closed_v(),
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ),
    ];
    for (axis, (enabled, lo, hi)) in axes.into_iter().enumerate() {
        if !enabled {
            continue;
        }
        let period = hi - lo;
        if !(period > 0. && period.is_finite()) {
            continue;
        }
        let min = pcurve.control_points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
        let max = pcurve.control_points.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
        if min >= lo - 1e-9 && max <= hi + 1e-9 {
            continue;
        }
        let mut best = 0_f64;
        let mut best_overflow = f64::INFINITY;
        for step in -4_i32..=4 {
            let shift = f64::from(step) * period;
            let overflow = (lo - (min + shift)).max(0.).max((max + shift) - hi);
            if overflow < best_overflow - 1e-12 {
                best_overflow = overflow;
                best = shift;
            }
        }
        if best != 0. {
            shifted = true;
            for point in &mut pcurve.control_points {
                point[axis] += best;
            }
        }
        for point in &mut pcurve.control_points {
            let value = point[axis];
            let target = if (value - lo).abs() <= 1e-9 {
                lo
            } else if (value - hi).abs() <= 1e-9 {
                hi
            } else if value > lo - 1e-9 && value < lo {
                lo
            } else if value > hi && value < hi + 1e-9 {
                hi
            } else {
                value
            };
            if target != value {
                point[axis] = target;
                did_snap = true;
            }
        }
    }
    (shifted, did_snap)
}

/// Accuracy of a rebuilt curve on a face. A file that is less accurate itself is
/// followed no closer than it allows, but only where this is out of reach.
const CLOSE_MM: f64 = 1e-5;
/// Work for one proof; the close try has a coarser one behind it and gives up earlier.
const PROOF_CELLS: usize = 100_000;
const CLOSE_CELLS: usize = 10_000;

pub fn direct_edge_pcurve(c3: &Curve, surface: &Surface, reversed: bool, tolerance_mm: f64) -> Result<Curve> {
    if tolerance_mm > CLOSE_MM
        && let Ok(close) = edge_pcurve_within(c3, surface, reversed, CLOSE_MM, CLOSE_CELLS)
    {
        return Ok(close);
    }
    edge_pcurve_within(c3, surface, reversed, tolerance_mm, PROOF_CELLS)
}

fn edge_pcurve_within(c3: &Curve, surface: &Surface, reversed: bool, tolerance_mm: f64, cells: usize) -> Result<Curve> {
    let mut projection = direct_project(c3, surface, tolerance_mm, cells)?;
    let mut used_chart = false;
    for piece in 0..4 {
        if projection.within_tolerance {
            break;
        }
        let Some(chart) = direct_quarter_seed_chart(surface, piece) else {
            break;
        };
        let alternative = direct_project(c3, &chart, tolerance_mm, cells)?;
        if alternative.within_tolerance {
            projection = alternative;
            used_chart = true;
        }
    }
    if !projection.within_tolerance {
        return Err(refuse(
            "AP242 direct EDGE_CURVE surface pullback was not certified",
        ));
    }
    let mut pcurve = projection
        .pcurve
        .ok_or_else(|| refuse("AP242 direct EDGE_CURVE certified pullback has no pcurve"))?;
    if reversed {
        pcurve = pcurve.reverse()?;
    }
    let (_shifted, snapped) = fold_periodic_pcurve(&mut pcurve, surface);
    // The pullback admission already proved full-domain correspondence of
    // these exact control points. A whole-period shift inside a closed chart
    // denotes the same surface image; only a chart-seeded proposal, an
    // orientation change or a snapped pole alters what was proven.
    if used_chart || reversed || snapped {
        verify_correspondence_within(
            c3,
            &pcurve,
            surface,
            reversed,
            false,
            false,
            tolerance_mm.clamp(1e-10, 1e-2),
        )?;
    } else {
        super::correspondence::validated_trim(c3, &pcurve, surface, reversed, false, false)?;
    }
    Ok(pcurve)
}
