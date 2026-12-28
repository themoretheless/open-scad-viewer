//! One-sided clearance of retained closed solids. A separating projection
//! is sound for nonconvex bodies too. Failure to separate the convex hulls
//! does not imply contact. A toroidal enclosure can also separate linked
//! rings or a stock part from a shaft passing through its central hole.
mod assembly;
mod motion;
mod rotation;
pub use assembly::{Assembly, AssemblyPair, assemble};
pub use motion::{Motion, MotionInterval, translate};
pub use rotation::{Screw, Turn, TurnInterval, rotate};

use crate::{Error, Model, Result, solid_audit::audit_measured_solid};
use nurbs_core::interval_eval::{Interval as I, box_distance};
use nurbs_intersect::vec3::{add, dot, scale, sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Clear,
    VertexBelowMinimum,
    Inconclusive,
    WorkLimit,
}
#[derive(Clone, Debug)]
pub struct Clearance {
    pub decision: Decision,
    pub requested_mm: f64,
    /// A sufficient lower bound, not necessarily the minimum distance.
    pub lower_mm: f64,
    pub method: &'static str,
    /// A sampled upper bound between actual topological vertices.
    pub vertex_pair: Option<[usize; 2]>,
    pub vertex_upper_mm: Option<f64>,
    /// Counts inspected pole projections, vertex pairs and Bernstein
    /// rectangles. Validation of the fixed input is separate.
    pub work_used: usize,
    pub ring_cells: usize,
    pub radial_cells: usize,
    pub input_self_intersection_complete: [bool; 2],
}

fn invalid(message: &str) -> Error {
    Error::new("BREP_CLEARANCE_INVALID", message)
}

fn points(m: &Model) -> impl Iterator<Item = [f64; 3]> + '_ {
    m.faces
        .iter()
        .flat_map(|f| f.surface.control_points.iter().flatten())
        .chain(m.edges.iter().flat_map(|e| e.curve.control_points.iter()))
        .map(|p| [p[0], p[1], p[2]])
        .chain(m.vertices.iter().map(|v| v.point))
}

fn bounds(m: &Model) -> [I; 3] {
    let mut b = [I {
        lo: f64::INFINITY,
        hi: f64::NEG_INFINITY,
    }; 3];
    for p in points(m) {
        for i in 0..3 {
            b[i].lo = b[i].lo.min(p[i]);
            b[i].hi = b[i].hi.max(p[i]);
        }
    }
    b
}

// Minimum projection is bounded over *all* poles. The nominal minimizer
// is used only to propose the next search direction.
fn support(m: &Model, axis: [f64; 3], remaining: &mut usize) -> Result<Option<(I, [f64; 3])>> {
    let mut lo = f64::INFINITY;
    let mut witness = [0.; 3];
    let mut best = f64::INFINITY;
    for p in points(m) {
        if *remaining == 0 {
            return Ok(None);
        }
        *remaining -= 1;
        let mut bound = I::point(0.);
        for i in 0..3 {
            bound = bound.add(I::point(p[i]).mul(I::point(axis[i]))?)?;
        }
        lo = lo.min(bound.lo);
        let value = dot(p, axis);
        if value < best {
            best = value;
            witness = p;
        }
    }
    Ok(Some((I::point(lo), witness)))
}

fn improve(report: &mut Clearance, lower: f64, method: &'static str) -> bool {
    if lower > report.lower_mm {
        report.lower_mm = lower;
        report.method = method;
    }
    if report.lower_mm >= report.requested_mm {
        report.decision = Decision::Clear;
        true
    } else {
        false
    }
}

/// Search for a separating plane using Gilbert's minimum-norm update.
/// No numerical convergence assumption enters the lower bound.
fn planes(
    a: &Model,
    b: &Model,
    shifts: &[[I; 3]],
    mut v: [f64; 3],
    r: &mut Clearance,
    left: &mut usize,
) -> Result<()> {
    for _ in 0..48 {
        let size = v.iter().copied().map(f64::abs).fold(0., f64::max);
        if !size.is_finite() || size < 1e-150 {
            break;
        }
        let axis = scale(v, 1. / size);
        let Some((x, p)) = support(a, axis, left)? else {
            break;
        };
        let Some((y, q)) = support(b, axis.map(|x| -x), left)? else {
            break;
        };
        let mut shift = [0.; 3];
        let mut lower = if shifts.is_empty() { 0. } else { f64::INFINITY };
        for s in shifts {
            if *left == 0 {
                return Ok(());
            }
            *left -= 1;
            let mut z = I::point(0.);
            for k in 0..3 {
                z = z.add(s[k].mul(I::point(axis[k]))?)?;
            }
            if z.lo < lower {
                lower = z.lo;
                shift = s.map(|v| v.lo * 0.5 + v.hi * 0.5);
            }
        }
        let gap = x.add(y)?.add(I::point(lower))?.lo;
        if gap > 0. {
            let (_, n) = box_distance(&axis.map(I::point), &[I::point(0.); 3])?;
            if improve(r, I::point(gap).div(I::point(n))?.lo, "projection") {
                break;
            }
        }
        let d = sub(sub(add(p, shift), q), v);
        let dd = dot(d, d);
        if dd <= 0. || !dd.is_finite() {
            break;
        }
        let step = (-dot(v, d) / dd).clamp(0., 1.);
        if step <= 1e-15 {
            break;
        }
        v = add(v, scale(d, step));
    }
    Ok(())
}

/// Prove a requested distance between nominal solids. The audit and
/// continuous lift checks are reported independently of global embedding.
/// A near vertex pair refutes the requested gap but does not prove overlap.
pub fn check(a: &Model, b: &Model, minimum_mm: f64, max_work: usize) -> Result<Clearance> {
    validate_limits(minimum_mm, max_work)?;
    let inputs = [Input::new(a)?, Input::new(b)?];
    evaluate(&inputs[0], &inputs[1], minimum_mm, max_work, false)
}

fn validate_limits(minimum_mm: f64, max_work: usize) -> Result<()> {
    if !(minimum_mm.is_finite() && minimum_mm > 0.) || !(1..=1_000_000).contains(&max_work) {
        return Err(invalid(
            "Use a positive finite clearance and 1..1000000 work units",
        ));
    }
    Ok(())
}

struct Input<'a> {
    model: &'a Model,
    hull: [I; 3],
    complete: bool,
}
impl<'a> Input<'a> {
    fn new(m: &'a Model) -> Result<Self> {
        if m.bodies.is_empty()
            || m.shells.iter().any(|s| !s.closed)
            || m.faces
                .iter()
                .flat_map(|f| f.surface.weights.iter().flatten())
                .any(|w| *w <= 0.)
            || m.edges
                .iter()
                .flat_map(|e| &e.curve.weights)
                .any(|w| *w <= 0.)
        {
            return Err(invalid(
                "Clearance needs nonempty closed positive-weight solids",
            ));
        }
        m.validate_continuous(200_000)?;
        Ok(Self {
            model: m,
            hull: bounds(m),
            complete: audit_measured_solid(m)?.self_intersection_complete,
        })
    }
}

fn initial(minimum_mm: f64, input_self_intersection_complete: [bool; 2]) -> Clearance {
    Clearance {
        decision: Decision::Inconclusive,
        requested_mm: minimum_mm,
        lower_mm: 0.,
        method: "none",
        vertex_pair: None,
        vertex_upper_mm: None,
        work_used: 0,
        ring_cells: 0,
        radial_cells: 0,
        input_self_intersection_complete,
    }
}

fn evaluate(
    first: &Input<'_>,
    second: &Input<'_>,
    minimum_mm: f64,
    max_work: usize,
    fast: bool,
) -> Result<Clearance> {
    let (a, b) = (first.model, second.model);
    let mut r = initial(minimum_mm, [first.complete, second.complete]);
    if max_work == 0 {
        r.decision = Decision::WorkLimit;
        return Ok(r);
    }
    let (x, y) = (first.hull, second.hull);
    let box_lower = box_distance(&x, &y)?.0;
    if fast && improve(&mut r, box_lower, "controlBox") {
        r.work_used = 1;
        return Ok(r);
    }
    let mut left = max_work - 1;
    let mut checks = (left / 4).min(4096);
    'vertices: for (i, p) in a.vertices.iter().enumerate() {
        for (j, q) in b.vertices.iter().enumerate() {
            if checks == 0 {
                break 'vertices;
            }
            left -= 1;
            checks -= 1;
            let (_, hi) = box_distance(&p.point.map(I::point), &q.point.map(I::point))?;
            if r.vertex_upper_mm.is_none_or(|best| hi < best) {
                r.vertex_upper_mm = Some(hi);
                r.vertex_pair = Some([i, j]);
            }
        }
    }
    if !improve(&mut r, box_lower, "controlBox")
        && r.vertex_upper_mm.is_none_or(|upper| upper >= minimum_mm)
    {
        if a.faces.len() == 16 || b.faces.len() == 16 {
            let (ok, cells, exhausted) =
                crate::intersection::pairs::ring_clearance(a, b, minimum_mm, left.min(8192))?;
            left -= cells;
            r.ring_cells = cells;
            if ok {
                improve(&mut r, minimum_mm, "ringEnvelope");
            } else if exhausted {
                r.decision = Decision::WorkLimit;
            }
        }
        if r.decision != Decision::Clear
            && a.faces.iter().chain(&b.faces).any(|f| !f.holes.is_empty())
        {
            let (lower, cells, exhausted) = crate::intersection::pairs::radial_clearance(
                a,
                b,
                minimum_mm,
                left.min(32768),
                &[],
            )?;
            left -= cells;
            r.radial_cells = cells;
            if !improve(&mut r, lower, "radialEnvelope") && exhausted {
                r.decision = Decision::WorkLimit;
            }
        }
        if r.decision != Decision::Clear {
            let mid = |i: I| i.lo * 0.5 + i.hi * 0.5;
            let v = sub(x.map(mid), y.map(mid));
            planes(a, b, &[], v, &mut r, &mut left)?;
        }
    }
    if r.vertex_upper_mm.is_some_and(|upper| upper < r.lower_mm) {
        return Err(invalid("A vertex contradicts the separation enclosure"));
    }
    if r.vertex_upper_mm.is_some_and(|upper| upper < minimum_mm) {
        r.decision = Decision::VertexBelowMinimum;
    } else if left == 0 && r.decision == Decision::Inconclusive {
        r.decision = Decision::WorkLimit;
    }
    r.work_used = max_work - left;
    Ok(r)
}

/// Only remove a potential interaction after proving the required gap.
/// Running out of work returns control to the ordinary multi-body solver.
pub(crate) fn possible_contacts(
    left: &[Model],
    right: &[Model],
    minimum: f64,
) -> Result<Option<Vec<Vec<usize>>>> {
    let a = left.iter().map(Input::new).collect::<Result<Vec<_>>>()?;
    let b = right.iter().map(Input::new).collect::<Result<Vec<_>>>()?;
    let mut work = 1_000_000usize;
    let mut graph = Vec::with_capacity(a.len());
    for x in &a {
        let mut adjacent = Vec::new();
        for (j, y) in b.iter().enumerate() {
            if work == 0 {
                return Ok(None);
            }
            let report = evaluate(x, y, minimum, work.min(100_000), true)?;
            work -= report.work_used;
            if report.decision != Decision::Clear {
                adjacent.push(j);
            }
        }
        graph.push(adjacent);
    }
    Ok(Some(graph))
}
