//! Which side of a boundary fragment is filled, by probes on both sides of its
//! middle that are proved clear of every other fragment.
use super::arrangement_ops as arrangement;
use super::{Result, controls, point_inside, refused};
use crate::Curve;

/// Side-probe distances, in tolerances; both must agree.
const PROBE_DISTANCES: [f64; 2] = [32., 64.];
/// Subdivision work allowed while separating side probes from other hulls.
const PROBE_WORK_BUDGET: usize = 100_000;
/// Subdivision depth allowed while separating a side probe from one hull.
const PROBE_SPLIT_DEPTH: usize = 40;
/// Roundoff multiple of the tangent-coordinate monotonicity test.
const TANGENT_ROUNDOFF: f64 = 256.;
/// Roundoff multiple of the probe/hull separation test.
const PROBE_ROUNDOFF: f64 = 512.;

/// Midpoint normal probe of one fragment.
struct NormalProbe {
    point: Vec<f64>,
    /// Scaled midpoint tangent.
    d: [f64; 2],
    length: f64,
    /// Unit left normal.
    n: [f64; 2],
}

impl NormalProbe {
    fn new(source: &Curve, tolerance: f64) -> Result<Self> {
        let interval = source.domain();
        let e = source.evaluate(interval[0] * 0.5 + interval[1] * 0.5)?;
        let raw =
            e.d1.ok_or_else(|| refused("Normalization tangent is unresolved"))?;
        let span = interval[1] - interval[0];
        let d = [raw[0] * span, raw[1] * span];
        let length = d[0].hypot(d[1]);
        if !length.is_finite() || length <= tolerance {
            return Err(refused("Normalization cusp is unresolved"));
        }
        Ok(Self {
            point: e.point,
            d,
            length,
            n: [-d[1] / length, d[0] / length],
        })
    }

    fn offset(&self, distance: f64) -> [f64; 2] {
        [
            self.point[0] + self.n[0] * distance,
            self.point[1] + self.n[1] * distance,
        ]
    }

    /// Ordered tangent-coordinate controls give a fast uniqueness proof.
    /// Unordered controls need not mean an ambiguous curve.
    fn tangent_monotone(&self, source: &Curve) -> Result<bool> {
        let d = self.d;
        Ok(controls(source)?.windows(2).all(|p| {
            if p[0] == p[1] {
                return true;
            }
            let value = (p[1][0] - p[0][0]) * d[0] + (p[1][1] - p[0][1]) * d[1];
            let round = TANGENT_ROUNDOFF
                * f64::EPSILON
                * ((p[0][0].abs() + p[1][0].abs()) * d[0].abs()
                    + (p[0][1].abs() + p[1][1].abs()) * d[1].abs());
            value > round
        }))
    }
}

/// Two distances must agree. Each winding call admits its decision only
/// after complete control-hull separation from the probe.
pub(super) fn material_sides(
    curves: &[Curve],
    i: usize,
    tolerance: f64,
    work: &mut usize,
) -> Result<(bool, bool)> {
    let source = &curves[i];
    let probe = NormalProbe::new(source, tolerance)?;
    let mut decision = None;
    for factor in PROBE_DISTANCES {
        let distance = factor * tolerance;
        let monotone = probe.tangent_monotone(source)?;
        let endpoints = [probe.offset(-distance), probe.offset(distance)];
        if !monotone && !crosses_once(source, &endpoints, &probe, tolerance)? {
            require_unique_probe_crossing(source, &endpoints, tolerance)?;
        }
        for (other_id, other) in curves.iter().enumerate() {
            if other_id != i {
                separate_probe(other, &endpoints, &probe, tolerance, work)?;
            }
        }
        let left = point_inside(curves, probe.offset(distance), tolerance)?;
        let right = point_inside(curves, probe.offset(-distance), tolerance)?;
        if decision.is_some_and(|v| v != (left, right)) {
            return Err(refused(
                "Normalization material side is tolerance-ambiguous",
            ));
        }
        decision = Some((left, right));
    }
    decision
        .ok_or_else(|| refused("Normalization side probes do not resolve the material boundary"))
}

/// Prove that all parts of the fragment which could meet the probe run along
/// the tangent there, so that it crosses the probe once.
fn crosses_once(
    source: &Curve,
    endpoints: &[[f64; 2]; 2],
    probe: &NormalProbe,
    tolerance: f64,
) -> Result<bool> {
    let tangent = [probe.d[0] / probe.length, probe.d[1] / probe.length];
    // Parts next to each other; a gap between two runs would allow a return.
    let mut run = 0;
    let mut open = false;
    let mut pending = vec![(source.clone(), 0usize)];
    while let Some((part, depth)) = pending.pop() {
        let hull = controls(&part)?;
        let away = [[1., 0.], [0., 1.], tangent]
            .into_iter()
            .any(|axis| hull_separated_along(&hull, endpoints, axis, tolerance));
        if away || probe.tangent_monotone(&part)? {
            if !away && !open {
                run += 1;
            }
            open = !away;
            continue;
        }
        if depth > PROBE_SPLIT_DEPTH {
            return Ok(false);
        }
        let [a, b] = part.domain();
        let [left, right] = part.split(a * 0.5 + b * 0.5)?;
        pending.push((right, depth + 1));
        pending.push((left, depth + 1));
    }
    Ok(run == 1)
}

/// Count intersections with the actual represented finite probe. This uses
/// original curve coordinates and weights, not rounded rotated controls. An
/// uncertain census cannot become an empty or unique intersection report.
fn require_unique_probe_crossing(
    source: &Curve,
    endpoints: &[[f64; 2]; 2],
    tolerance: f64,
) -> Result<()> {
    let probe = Curve::from_polyline(endpoints.iter().map(|p| p.to_vec()).collect())?;
    let unique = matches!(
        nurbs_core::intersection::planar_scalar::intersect(source, &probe, tolerance)?,
        Some(nurbs_core::intersection::planar_scalar::Relation::Points(points))
            if points.len() == 1 && points[0].multiplicity == 1
    );
    if unique {
        Ok(())
    } else {
        Err(refused(
            "Normalization normal-probe uniqueness is unresolved",
        ))
    }
}

/// Subdivide `other` until every piece's control hull is separated from the
/// probe segment along a coordinate axis or the probe tangent.
fn separate_probe(
    other: &Curve,
    endpoints: &[[f64; 2]; 2],
    probe: &NormalProbe,
    tolerance: f64,
    work: &mut usize,
) -> Result<()> {
    let tangent = [probe.d[0] / probe.length, probe.d[1] / probe.length];
    let mut pending = vec![(other.clone(), 0usize)];
    while let Some((part, depth)) = pending.pop() {
        *work += 1;
        if *work > PROBE_WORK_BUDGET || depth > PROBE_SPLIT_DEPTH {
            return Err(refused("Normalization probe separation budget exceeded"));
        }
        let hull = controls(&part)?;
        if [[1., 0.], [0., 1.], tangent]
            .into_iter()
            .any(|axis| hull_separated_along(&hull, endpoints, axis, tolerance))
        {
            continue;
        }
        let [a, b] = part.domain();
        let [left, right] = part.split(a * 0.5 + b * 0.5)?;
        pending.push((right, depth + 1));
        pending.push((left, depth + 1));
    }
    Ok(())
}

fn hull_separated_along(
    hull: &[[f64; 2]],
    endpoints: &[[f64; 2]; 2],
    axis: [f64; 2],
    tolerance: f64,
) -> bool {
    let bounds = |points: &[[f64; 2]]| {
        points
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| {
                let v = p[0] * axis[0] + p[1] * axis[1];
                [r[0].min(v), r[1].max(v)]
            })
    };
    let a = bounds(hull);
    let b = bounds(endpoints);
    let round = PROBE_ROUNDOFF
        * f64::EPSILON
        * hull
            .iter()
            .flatten()
            .chain(endpoints.iter().flatten())
            .map(|v| v.abs())
            .fold(1., f64::max);
    let gap = arrangement::HULL_GAP * tolerance;
    a[1] + gap + round < b[0] || b[1] + gap + round < a[0]
}
