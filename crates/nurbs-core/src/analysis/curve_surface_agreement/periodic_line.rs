//! Exact straight traces on uniformly weighted bilinear periodic charts.
use super::*;
use cad_predicates::{
    AuthoredScalar, BezierIdentity, BezierIdentityDecision, Limits, PredicateContext, SourceArena,
    ToleranceContext,
};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;

pub(super) fn verify(
    world: &Curve,
    uv: &Curve,
    surface: &Surface,
    reverse: bool,
    world_range: [f64; 2],
    uv_range: [f64; 2],
    max_work: u64,
) -> Result<Option<BezierIdentityDecision>> {
    let linear = |curve: &Curve| {
        !curve.periodic && curve.degree == 1 && curve.control_points.len() == 2
            && curve.weights[0] == curve.weights[1]
    };
    let periodic = [surface.periodic_u, surface.periodic_v];
    if !periodic.into_iter().any(|flag| flag)
        || !linear(world) || !linear(uv)
        || surface.degree_u != 1 || surface.degree_v != 1
        || surface.weights.iter().flatten().any(|&w| w != surface.weights[0][0])
    {
        return Ok(None);
    }
    let knots = [&surface.knots_u, &surface.knots_v];
    let counts = [surface.control_points.len(), surface.control_points[0].len()];
    if counts.into_iter().any(|n| n > 64) {
        return Ok(None);
    }
    for axis in 0..2 {
        if periodic[axis] && crate::periodic_trim::verify_surface_seam_identity(surface, axis)?.is_none() {
            return Ok(None);
        }
    }
    let q = |v| Q::from_float(v).unwrap();
    let lerp = |a: &Q, b: &Q, t: &Q| a + (b - a) * t;
    let direction = |range: [f64; 2], domain: [f64; 2], reverse| {
        range.map(|v| {
            let t = (q(v) - q(domain[0])) / (q(domain[1]) - q(domain[0]));
            if reverse { q(1.) - t } else { t }
        })
    };
    let uv_clock = direction(uv_range, uv.domain(), false);
    let world_clock = direction(world_range, world.domain(), reverse);
    let uv_line: [[Q; 2]; 2] = std::array::from_fn(|axis| uv_clock.each_ref().map(|t|
        lerp(&q(uv.control_points[0][axis]), &q(uv.control_points[1][axis]), t)
    ));
    let mut breaks = vec![q(0.), q(1.)];
    let mut work = (counts[0] * counts[1] + knots.iter().map(|k| k.len()).sum::<usize>()) as u64;
    let periods = [0, 1].map(|axis| q(knots[axis][counts[axis]]) - q(knots[axis][1]));
    for axis in 0..2 {
        let line = &uv_line[axis];
        let lo = line[0].clone().min(line[1].clone());
        let hi = line[0].clone().max(line[1].clone());
        let anchor = q(knots[axis][1]);
        let period = &periods[axis];
        let tiles = if periodic[axis] {
            let start = ((&lo - &anchor) / period).floor().to_integer().to_i32();
            let end = ((&hi - &anchor) / period).floor().to_integer().to_i32();
            let (Some(start), Some(end)) = (start, end) else { return Ok(None); };
            if i64::from(end) - i64::from(start) > 4 { return Ok(None); }
            start..=end
        } else {
            if lo < anchor || hi > &anchor + period { return Ok(None); }
            0..=0
        };
        if lo == hi { continue; }
        for tile in tiles {
            let shift = period * Q::from_integer(tile.into());
            for &knot in &knots[axis][1..=counts[axis]] {
                work += 1;
                if work >= max_work { return Ok(None); }
                let knot = q(knot) + &shift;
                if lo < knot && knot < hi {
                    breaks.push((knot - &line[0]) / (&line[1] - &line[0]));
                }
            }
        }
    }
    breaks.sort();
    breaks.dedup();
    work += 128 * (breaks.len() - 1) as u64;
    if work > max_work { return Ok(None); }
    for sub in breaks.windows(2) {
        let middle = (&sub[0] + &sub[1]) / q(2.);
        let mut shifts = [q(0.), q(0.)];
        let mut spans = [0; 2];
        for axis in 0..2 {
            let middle_uv = lerp(&uv_line[axis][0], &uv_line[axis][1], &middle);
            let lower = q(knots[axis][1]);
            if periodic[axis] {
                shifts[axis] = ((&middle_uv - lower) / &periods[axis]).floor() * &periods[axis];
            }
            let native = middle_uv - &shifts[axis];
            let Some(span) = (1..counts[axis]).rev().find(|&i| {
                knots[axis][i] < knots[axis][i + 1]
                    && q(knots[axis][i]) <= native && native <= q(knots[axis][i + 1])
            }) else { return Ok(None); };
            spans[axis] = span;
        }
        // Within each original span the bilinear composition has degree at
        // most two. Equality at three distinct exact stations proves identity.
        for t in [&sub[0], &middle, &sub[1]] {
            let local = [0, 1].map(|axis| {
                let low = q(knots[axis][spans[axis]]);
                let high = q(knots[axis][spans[axis] + 1]);
                let native = lerp(&uv_line[axis][0], &uv_line[axis][1], t) - &shifts[axis];
                (native - &low) / (high - low)
            });
            if local.iter().any(|x| *x < q(0.) || *x > q(1.)) { return Ok(None); }
            let world_t = lerp(&world_clock[0], &world_clock[1], t);
            let [u, v] = spans;
            for k in 0..3 {
                let row = |i| lerp(&q(surface.control_points[i][v - 1][k]), &q(surface.control_points[i][v][k]), &local[1]);
                let actual = lerp(&row(u - 1), &row(u), &local[0]);
                let expected = lerp(&q(world.control_points[0][k]), &q(world.control_points[1][k]), &world_t);
                if actual != expected { return Ok(None); }
            }
        }
    }
    let values = world.control_points.iter().chain(&uv.control_points).chain(surface.control_points.iter().flatten())
        .flatten().copied()
        .chain(world.weights.iter().chain(&uv.weights).chain(surface.weights.iter().flatten()).copied())
        .chain(world.knots.iter().chain(&uv.knots).chain(&surface.knots_u).chain(&surface.knots_v).copied())
        .chain(world_range).chain(uv_range).chain([f64::from(reverse), f64::from(periodic[0]), f64::from(periodic[1])]);
    let source = SourceArena::authored("periodic-bilinear-line-trace", 1, values.map(|x| AuthoredScalar::Binary64Bits(x.to_bits())).collect())
        .map_err(|_| crate::input("Invalid exact periodic line source"))?;
    let tolerance = ToleranceContext::default_valid();
    let ctx = PredicateContext::new(&source, &tolerance, Limits { max_work, ..Limits::default() }, None);
    Ok(Some(BezierIdentityDecision { outcome: BezierIdentity::Equal, work_used: work, context: ctx.identity() }))
}
