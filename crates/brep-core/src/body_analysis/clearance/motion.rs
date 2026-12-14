//! Continuous pure translation along a positive rational B-spline. Each
//! restricted span supplies an outward convex hull of displacements. The
//! whole hull must separate; isolated samples can only refute a clearance.
use super::{
    Clearance, Decision, Input, improve, initial, invalid, planes, points, validate_limits,
};
use crate::{Model, Result, solid_audit::audit_solid};
use nurbs_core::{
    curve::Curve,
    curve_distance::restricted_controls,
    interval_eval::{Interval as I, box_distance},
};
use nurbs_intersect::vec3::sub;

type V = [f64; 3];
type Box3 = [I; 3];
const MAX_INTERVALS: usize = 512;

#[derive(Clone, Debug)]
pub struct MotionInterval {
    pub span: usize,
    pub parameter: [f64; 2],
    pub clearance: Clearance,
    pub vertex_parameter: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Motion {
    pub model: Option<Model>,
    pub decision: Decision,
    pub requested_mm: f64,
    pub domain: [f64; 2],
    /// Path parameter through which the accepted prefix is proved. None
    /// when even the initial nonempty interval was not proved.
    pub certified_until: Option<f64>,
    pub lower_mm: Option<f64>,
    pub translation_mm: V,
    pub placement_error_mm: f64,
    pub intervals: Vec<MotionInterval>,
    pub cells: usize,
    pub work_used: usize,
    pub input_self_intersection_complete: [bool; 2],
}

fn triple(f: impl Fn(usize) -> Result<I>) -> Result<Box3> {
    Ok([f(0)?, f(1)?, f(2)?])
}
fn mid(x: I) -> f64 {
    0.5 * x.lo + 0.5 * x.hi
}
fn valid(c: &Curve) -> Result<()> {
    c.validate()?;
    let n = c.control_points.len();
    let d = c.degree;
    let [a, b] = c.domain();
    if c.periodic
        || !(1..=12).contains(&d)
        || n > 256
        || c.control_points[0].len() != 3
        || c.weights.iter().any(|&w| w <= 0.)
        || c.knots[..=d].iter().any(|&u| u != a)
        || c.knots[n..].iter().any(|&u| u != b)
        || c.knots[d..=n].windows(d + 1).any(|w| w[0] == w[d])
        || c.knots[d + 1] <= a
        || c.knots[n - 1] >= b
    {
        return Err(invalid(
            "Expected a continuous clamped positive 3D path of degree 1..12 with up to 256 poles",
        ));
    }
    Ok(())
}

/// The final model stores Cartesian poles rounded to binary64. Bound each
/// actual displacement against the mathematical endpoint difference. The
/// convexity of positive rational basis functions extends this enclosure
/// to every translated point with the same parameters and trim loops.
fn placed(m: &Model, c: &Curve) -> Result<(Model, V, Box3)> {
    let a = &c.control_points[0];
    let b = &c.control_points[c.control_points.len() - 1];
    let shift = std::array::from_fn(|k| b[k] - a[k]);
    let exact = triple(|k| I::point(b[k]).sub(I::point(a[k])))?;
    let mut out = m.clone();
    if !shift.iter().all(|v| v.is_finite()) {
        return Err(invalid("Translation exceeds numeric range"));
    }
    let apply = |p: &mut [f64]| {
        for k in 0..3 {
            p[k] += shift[k];
        }
    };
    for v in &mut out.vertices {
        apply(&mut v.point)
    }
    for e in &mut out.edges {
        for p in &mut e.curve.control_points {
            apply(p)
        }
    }
    for f in &mut out.faces {
        for p in f.surface.control_points.iter_mut().flatten() {
            apply(p)
        }
    }
    let mut err = [I::point(0.); 3];
    for (p, q) in points(m).zip(points(&out)) {
        for k in 0..3 {
            if !q[k].is_finite() {
                return Err(invalid("Placed pole exceeds numeric range"));
            }
            if shift[k] == 0. && a[k] == b[k] {
                continue;
            }
            let v = I::point(q[k]).sub(I::point(p[k]))?.sub(exact[k])?;
            err[k].lo = err[k].lo.min(v.lo);
            err[k].hi = err[k].hi.max(v.hi);
        }
    }
    Ok((out, shift, err))
}

fn offsets(c: &Curve, span: usize, t: I) -> Result<Vec<Box3>> {
    let origin = &c.control_points[span - c.degree];
    let delta = triple(|i| I::point(origin[i]).sub(I::point(c.control_points[0][i])))?;
    restricted_controls(c, span, t)?
        .into_iter()
        .map(|p| triple(|k| p[k].div(p[3])?.add(delta[k])))
        .collect()
}

struct Sweep<'a> {
    a: Input<'a>,
    b: Input<'a>,
    curve: &'a Curve,
    minimum: f64,
    error: Box3,
}

impl Sweep<'_> {
    fn cell(&self, span: usize, t: I, budget: usize) -> Result<MotionInterval> {
        let mut cell = MotionInterval {
            span,
            parameter: [t.lo, t.hi],
            vertex_parameter: None,
            clearance: initial(self.minimum, [self.a.complete, self.b.complete]),
        };
        let r = &mut cell.clearance;
        let cost = self.curve.degree + 1;
        if budget < cost {
            r.decision = Decision::WorkLimit;
            return Ok(cell);
        }
        let mut left = budget - cost;
        let mut shifts = offsets(self.curve, span, t)?;
        let mut hull = [I {
            lo: f64::INFINITY,
            hi: f64::NEG_INFINITY,
        }; 3];
        for p in &mut shifts {
            for k in 0..3 {
                p[k] = p[k].add(self.error[k])?;
                hull[k].lo = hull[k].lo.min(p[k].lo);
                hull[k].hi = hull[k].hi.max(p[k].hi);
            }
        }
        let x = triple(|k| self.a.hull[k].add(hull[k]))?;
        let y = self.b.hull;
        if improve(r, box_distance(&x, &y)?.0, "controlBox") {
            r.work_used = cost;
            return Ok(cell);
        }
        let (a, b) = (self.a.model, self.b.model);
        let mut checks = (left / 4).min(4096);
        // Endpoints and midpoint are actual path positions. Never treat
        // an interior control point as a position reached on the path.
        'witness: for at in [mid(t), t.lo, t.hi] {
            if checks < 2 {
                break;
            }
            let d = offsets(self.curve, span, I::point(at))?[0];
            checks -= 1;
            left -= 1;
            for (i, v) in a.vertices.iter().enumerate() {
                let p = triple(|k| I::point(v.point[k]).add(d[k]))?;
                for (j, q) in b.vertices.iter().enumerate() {
                    if checks == 0 {
                        break 'witness;
                    }
                    left -= 1;
                    checks -= 1;
                    let hi = box_distance(&p, &q.point.map(I::point))?.1;
                    if r.vertex_upper_mm.is_none_or(|prev| hi < prev) {
                        r.vertex_upper_mm = Some(hi);
                        r.vertex_pair = Some([i, j]);
                        cell.vertex_parameter = Some(at);
                    }
                    if hi < self.minimum {
                        r.decision = Decision::VertexBelowMinimum;
                        r.work_used = budget - left;
                        return Ok(cell);
                    }
                }
            }
        }
        if a.faces.iter().chain(&b.faces).any(|f| !f.holes.is_empty()) {
            let (lower, spent, exhausted) = crate::intersection::pairs::radial_clearance(
                a,
                b,
                self.minimum,
                left.min(32768),
                &shifts,
            )?;
            left -= spent;
            r.radial_cells = spent;
            if !improve(r, lower, "radialEnvelope") && exhausted {
                r.decision = Decision::WorkLimit;
            }
        }
        if r.decision != Decision::Clear {
            planes(a, b, &shifts, sub(x.map(mid), y.map(mid)), r, &mut left)?;
        }
        if r.vertex_upper_mm.is_some_and(|upper| upper < r.lower_mm) {
            return Err(invalid("A path witness contradicts the swept clearance"));
        }
        if left == 0 && r.decision == Decision::Inconclusive {
            r.decision = Decision::WorkLimit;
        }
        r.work_used = budget - left;
        Ok(cell)
    }
}

/// Move by C(t)-C(start) with fixed orientation. Publish the translated
/// original B-rep only when the required gap holds on every knot interval.
/// A rejected interval is the first unresolved one, not a contact time.
pub fn translate(
    moving: &Model,
    fixed: &Model,
    path: &Curve,
    minimum_mm: f64,
    max_work: usize,
) -> Result<Motion> {
    validate_limits(minimum_mm, max_work)?;
    valid(path)?;
    let a = Input::new(moving)?;
    let b = Input::new(fixed)?;
    let (model, translation_mm, error) = placed(moving, path)?;
    let mut result = Motion {
        model: None,
        decision: Decision::Inconclusive,
        requested_mm: minimum_mm,
        domain: path.domain(),
        certified_until: None,
        lower_mm: None,
        translation_mm,
        placement_error_mm: box_distance(&error, &[I::point(0.); 3])?.1,
        intervals: Vec::new(),
        cells: 0,
        work_used: 0,
        input_self_intersection_complete: [a.complete, b.complete],
    };
    let sweep = Sweep {
        a,
        b,
        curve: path,
        minimum: minimum_mm,
        error,
    };
    let mut lower = f64::INFINITY;
    for span in path.degree..path.control_points.len() {
        let range = I::new(path.knots[span], path.knots[span + 1])?;
        if range.lo == range.hi {
            continue;
        }
        let mut stack = vec![(range, 0usize)];
        while let Some((t, depth)) = stack.pop() {
            let remaining = max_work - result.work_used;
            let budget = if result.cells >= MAX_INTERVALS {
                0
            } else {
                remaining
            };
            let cell = sweep.cell(span, t, budget)?;
            result.cells += usize::from(budget >= path.degree + 1);
            result.work_used += cell.clearance.work_used;
            let midpoint = mid(t);
            if cell.clearance.decision == Decision::Inconclusive
                && depth < 18
                && midpoint > t.lo
                && midpoint < t.hi
            {
                stack.push((I::new(midpoint, t.hi)?, depth + 1));
                stack.push((I::new(t.lo, midpoint)?, depth + 1));
                continue;
            }
            let decision = cell.clearance.decision;
            lower = lower.min(cell.clearance.lower_mm);
            result.intervals.push(cell);
            if decision != Decision::Clear {
                result.decision = decision;
                return Ok(result);
            }
            result.certified_until = Some(t.hi);
        }
    }
    model.validate_continuous(200_000)?;
    audit_solid(&model)?;
    result.model = Some(model);
    result.lower_mm = Some(lower);
    result.decision = Decision::Clear;
    Ok(result)
}
