//! Bounded, conservative verification of C(t) = S(P(t)) over a full interval.
//! Positive rational hulls cover every knot span. Exhaustion is inconclusive.
mod trimmed_boundary;
mod exact_trimmed;
pub use exact_trimmed::verify_exact_trimmed;
mod point_lift;
mod product_iso;
mod boundary_coefficients;
mod vertical_boundary;
mod rational_boundary_residual;
mod affine_bspline_lift;
mod oriented_bezier;
pub use point_lift::verify_exact_point;
use crate::distance_bounds::{Interval, box_distance};
use crate::{Result, check, curve::Curve, surface::Surface};
/// A 3D curve, its pcurve and the surface that carries it.
#[derive(Clone, Copy)]
struct CurveOnSurface<'a> {
    curve: &'a Curve,
    pcurve: &'a Curve,
    surface: &'a Surface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    WithinTolerance,
    Mismatch,
    Unresolved,
}
#[derive(Clone, Debug)]
pub struct Report {
    pub status: Status,
    pub cells: usize,
    /// Parameter in the normalized, forward pcurve traversal.
    pub witness: Option<f64>,
    /// Certified distance enclosure at the witness (only for Mismatch).
    pub witness_distance: Option<[f64; 2]>,
}

/// Moved to `curve_distance` so layer-2 code can use it (ADR 0012); kept here for callers.
pub(crate) use crate::curve_distance::curve_bounds;

pub(crate) fn mapped(c: &Curve, t: Interval, reversed: bool) -> Result<Interval> {
    mapped_range(c.domain(), t, reversed)
}
pub(crate) fn mapped_range(domain: [f64;2], t: Interval, reversed: bool) -> Result<Interval> {
    let [a,b] = domain;
    // The normalized clock is the native clock. Returning it directly keeps
    // the common case allocation-free and preserves the literal cell grid.
    if a == 0. && b == 1. && !reversed {
        return Ok(t);
    }
    if let Some(mapped) = short_mapped_range(a, b, t, reversed).or_else(|| exact_mapped_range(a, b, t, reversed)) {
        return mapped.intersect(a, b);
    }
    let t = if reversed {
        Interval::point(1.).sub(t)?.intersect(0., 1.)?
    } else {
        t
    };
    if a == 0. && b == 1. {
        return Ok(t);
    }
    if t.lo == 0. && t.hi == 0. {
        return Ok(Interval::point(a));
    }
    if t.lo == 1. && t.hi == 1. {
        return Ok(Interval::point(b));
    }
    Interval::point(a)
        .add(Interval::point(b).sub(Interval::point(a))?.mul(t)?)?
        .intersect(a, b)
}

/// The enclosure of `exact_mapped_range` from exact float expansions, without
/// allocation. Nothing when a magnitude leaves the range where products split
/// exactly, or when the rounding is not decided; the rational path then answers.
fn short_mapped_range(a: f64, b: f64, t: Interval, reversed: bool) -> Option<Interval> {
    const LARGEST: f64 = 1e140;
    const LEAST: f64 = 1e-140;
    if !(0. <= t.lo && t.lo <= t.hi && t.hi <= 1.) {
        return None;
    }
    let sum = |x: f64, y: f64| {
        let s = x + y;
        let v = s - x;
        (s, (x - (s - v)) + (y - v))
    };
    let product = |x: f64, y: f64| {
        let halves = |x: f64| {
            let c = 134_217_729. * x;
            let high = c - (c - x);
            (high, x - high)
        };
        let p = x * y;
        let ((xh, xl), (yh, yl)) = (halves(x), halves(y));
        (p, xl * yl - (((p - xh * yh) - xl * yh) - xh * yl))
    };
    let fits = |x: f64| x == 0. || (LEAST..=LARGEST).contains(&x.abs());
    // Nearest floats below and above `from + to * t - from * t`.
    let bounds = |from: f64, to: f64, t: f64| -> Option<[f64; 2]> {
        if ![from, to, t].into_iter().all(fits) {
            return None;
        }
        let ((p, pe), (q, qe)) = (product(to, t), product(-from, t));
        // A non-overlapping expansion in increasing magnitude: its largest
        // nonzero component carries the sign of the whole.
        let mut parts = [0.; 5];
        for (count, term) in [pe, qe, p, q, from].into_iter().enumerate() {
            let mut carry = term;
            for part in &mut parts[..count] {
                (carry, *part) = sum(carry, *part);
            }
            parts[count] = carry;
        }
        // Gather the leading float and the leading float of what it leaves.
        let gather = |parts: &mut [f64; 5]| {
            let mut leading = 0.;
            for part in parts.iter_mut().rev() {
                (leading, *part) = sum(leading, *part);
            }
            leading
        };
        let top = gather(&mut parts);
        let (top, left) = sum(top, gather(&mut parts));
        let others: f64 = parts.iter().map(|x| x.abs()).sum();
        if left == 0. {
            return (others == 0.).then_some([top, top]);
        }
        // A remainder that rounds away is under half a step on its side, so the
        // neighbour there bounds the value, and the rest cannot change its sign.
        let size = left.abs() + others;
        let away = if left > 0. { top + size } else { top - size };
        if away != top || others * 4. > left.abs() {
            return None;
        }
        Some(if left > 0. { [top, top.next_up()] } else { [top.next_down(), top] })
    };
    let [lower, upper] = if reversed {
        [bounds(b, a, t.hi)?, bounds(b, a, t.lo)?]
    } else {
        [bounds(a, b, t.lo)?, bounds(a, b, t.hi)?]
    };
    Interval::new(lower[0], upper[1]).ok()
}

/// Outward-rounded enclosure of `a + (b - a) * t` over both parameter bounds.
/// The affine image of a normalized parameter is computed in exact rational
/// arithmetic; evaluating the difference/product with interval arithmetic
/// instead widens every cell boundary and leaves boundaries that should sit on
/// a knot straddling both spans.
fn exact_mapped_range(a: f64, b: f64, t: Interval, reversed: bool) -> Option<Interval> {
    use num_rational::BigRational as Q;
    use num_traits::ToPrimitive;
    let exact = |x: f64| Q::from_float(x);
    let (qa, qb, qlo, qhi) = (exact(a)?, exact(b)?, exact(t.lo)?, exact(t.hi)?);
    let one = exact(1.)?;
    let (tlo, thi) = if reversed {
        (&one - &qhi, &one - &qlo)
    } else {
        (qlo, qhi)
    };
    let zero = exact(0.)?;
    if tlo < zero || thi > one || tlo > thi {
        return None;
    }
    let width = &qb - &qa;
    let round = |value: &Q| -> Option<(f64, f64)> {
        let approx = value.to_f64()?;
        if !approx.is_finite() {
            return None;
        }
        let nearest = exact(approx)?;
        Some(match nearest.cmp(value) {
            std::cmp::Ordering::Equal => (approx, approx),
            std::cmp::Ordering::Less => (approx, approx.next_up()),
            std::cmp::Ordering::Greater => (approx.next_down(), approx),
        })
    };
    let lower = &qa + &width * &tlo;
    let upper = &qa + &width * &thi;
    let (lo, _) = round(&lower)?;
    let (_, hi) = round(&upper)?;
    Interval::new(lo, hi).ok()
}

fn distance(
    c: &Curve,
    p: &Curve,
    s: &Surface,
    t: Interval,
    reversed: bool,
    source_interval: [f64;2],
) -> Result<Option<(f64, f64)>> {
    distance_from_ranges(
        c,
        p,
        s,
        mapped(c, t, reversed)?,
        mapped_range(source_interval, t, false)?,
    )
}

/// Distance boxes for explicit parameter ranges of the source curve and pcurve.
fn distance_from_ranges(
    c: &Curve,
    p: &Curve,
    s: &Surface,
    edge_range: Interval,
    uv_range: Interval,
) -> Result<Option<(f64, f64)>> {
    let edge = curve_bounds(c, edge_range)?;
    let uv = curve_bounds(p, uv_range)?;
    let domain = [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ];
    let Some(us) = crate::periodic_chart::charts(uv[0], domain[0], s.periodic_u || s.closed_u())? else {
        return Ok(None);
    };
    let Some(vs) = crate::periodic_chart::charts(uv[1], domain[1], s.periodic_v || s.closed_v())? else {
        return Ok(None);
    };
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for u in &us {
        for v in &vs {
            let patch = crate::surface_distance::rectangle_bounds(
                s,
                [[u.range.lo, u.range.hi], [v.range.lo, v.range.hi]],
            )?;
            for k in 0..3 {
                bounds[k][0] = bounds[k][0].min(patch[k][0]);
                bounds[k][1] = bounds[k][1].max(patch[k][1]);
            }
        }
    }
    let surface = bounds
        .into_iter()
        .map(|[lo, hi]| Interval::new(lo, hi))
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(box_distance(&edge, &surface)?))
}

/// Covers the natural domains of both curves using a common normalized
/// parameter. Reversal applies to the 3D curve, as for a reversed coedge.
/// Periodic surface axes use their periodic extension for lifted UV values.
/// Both chart images remain covered when a parameter interval crosses a seam.
pub fn verify(
    c: &Curve,
    p: &Curve,
    s: &Surface,
    reversed: bool,
    tolerance: f64,
    max_cells: usize,
) -> Result<Report> {
    p.validate()?;
    verify_on(c,p,s,reversed,p.domain(),tolerance,max_cells)
}
/// Full normalized world-curve traversal against an unchanged original pcurve
/// restricted only by an explicit source parameter interval. No trim proposal
/// or rounded extracted pcurve replaces the source definition.
pub fn verify_on(
    c: &Curve, p: &Curve, s: &Surface, reversed: bool,
    source_interval: [f64;2], tolerance: f64, max_cells: usize,
) -> Result<Report> {
    let report=verify_on_direct(c,p,s,reversed,source_interval,tolerance,max_cells)?;
    let curve=CurveOnSurface{curve:c,pcurve:p,surface:s};
    oriented_bezier::retry(curve,reversed,source_interval,tolerance,max_cells,report)
}
fn verify_on_direct(
    c: &Curve, p: &Curve, s: &Surface, reversed: bool,
    source_interval: [f64;2], tolerance: f64, max_cells: usize,
) -> Result<Report> {
    c.validate()?;
    p.validate()?;
    s.validate()?;
    check(
        c.control_points[0].len() == 3 && p.control_points[0].len() == 2,
        "Agreement needs a 3D curve and 2D pcurve",
    )?;
    check(
        tolerance.is_finite() && tolerance > 0.,
        "Agreement tolerance must be positive",
    )?;
    check(
        max_cells > 0 && max_cells <= 100_000,
        "Agreement cell budget must be in 1..100000",
    )?;
    check(source_interval.iter().all(|x|x.is_finite()) && source_interval[0]<source_interval[1]
        && source_interval[0]>=p.domain()[0] && source_interval[1]<=p.domain()[1],
        "Source pcurve interval must have positive width inside its original domain")?;
    let mut report = Report {
        status: Status::Unresolved,
        cells: 0,
        witness: None,
        witness_distance: None,
    };
    if source_interval==p.domain() {
        if structured_boundary::same_full_border(c,p,s,reversed) {
            report.status=Status::WithinTolerance; report.cells=1; return Ok(report);
        }
        if let Some(upper)=product_iso::upper(c,p,s,reversed)? {
            if upper<=tolerance {
                report.status=Status::WithinTolerance;
                report.cells=1;
                return Ok(report);
            }
        }
        // Try the correlated outward enclosure before expanding the exact
        // rational polynomial. This is the common single-span exchange case.
        if let Ok(Some(upper))=crate::curve_surface_composition::upper(c,p,s,reversed) {
            if upper<=tolerance {
                report.status=Status::WithinTolerance; report.cells=1; return Ok(report);
            }
        }
        let mut rational_work=rational_boundary_residual::Work::new(max_cells);
        if rational_boundary_residual::rational_plane_within(c,p,s,reversed,tolerance,
            &mut rational_work)==Some(true) {
            report.status=Status::WithinTolerance;report.cells=1;return Ok(report);
        }
        if rational_boundary_residual::affine_within(c,p,s,reversed,tolerance,
            &mut rational_work)==Some(true) {
            report.status=Status::WithinTolerance;report.cells=1;return Ok(report);
        }
        if let Some(boundary)=boundary_coefficients::inspect(c,p,s,reversed,tolerance,max_cells)? {
            if boundary.status==Status::WithinTolerance || boundary.cells==max_cells {return Ok(boundary);}
            report.cells=boundary.cells;
        }
        if report.cells<max_cells {
            if let Some(mut boundary)=vertical_boundary::inspect(c,p,s,reversed,tolerance,max_cells-report.cells)? {
                boundary.cells+=report.cells;
                if boundary.status==Status::WithinTolerance || boundary.cells==max_cells {return Ok(boundary);}
                report.cells=boundary.cells;
            }
        }
    }
    // Keep the common parameter correlated before trying Cartesian boxes.
    // An unavailable or numerically inconclusive optional bound falls back to
    // the full-span interval traversal; it never turns into a success.
    if source_interval!=p.domain() {
        let bound=crate::curve_surface_composition::upper_cell_on(c,p,s,reversed,[0.,1.],source_interval);
        if let Ok(Some(upper))=bound {
            if upper<=tolerance {
                report.status=Status::WithinTolerance; report.cells+=1; return Ok(report);
            }
        }
    }
    // Identical original clocks can be covered directly at their literal
    // knot endpoints. Normalizing then rounding each endpoint would straddle
    // adjacent knot spans and lose the correlated composition enclosure.
    if source_interval==p.domain() && !c.periodic && !p.periodic && c.domain() == p.domain()
        && [c,p].iter().all(|curve| curve.knots[..=curve.degree].iter().all(|&t|t==curve.domain()[0])
            && curve.knots[curve.control_points.len()..].iter().all(|&t|t==curve.domain()[1])) {
        let [a,b]=c.domain();
        let exact_mirror=|t:f64|->Option<f64> {
            fn add(x:f64,y:f64)->(f64,f64) {
                let sum=x+y;let v=sum-x;
                (sum,(x-(sum-v))+(y-v))
            }
            let (sum,e1)=add(a,b);let (value,e2)=add(sum,-t);
            (sum.is_finite() && value.is_finite() && e1==0. && e2==0.).then_some(value)
        };
        let affine_pcurve = !reversed && p.degree==1 && p.control_points.len()==2 && p.weights[0]==p.weights[1];
        let aligned=if reversed {
            c.degree==p.degree && c.knots.len()==p.knots.len()
                && c.knots.iter().rev().zip(&p.knots).all(|(&t,&u)|exact_mirror(t)==Some(u))
        }else{affine_pcurve || (c.degree==p.degree && c.knots==p.knots)};
        if aligned {
            let mut complete=true;
            // A single affine pcurve has no internal clock break. Retain the
            // original WORLD curve's literal knots even when its degree and
            // basis differ from that pcurve. These cells cover the complete
            // unchanged physical relation; no rounded normalized roots.
            let partition=if affine_pcurve {c} else {p};
            for i in partition.degree..partition.control_points.len() {
                let ends=[partition.knots[i],partition.knots[i+1]];
                if ends[0]==ends[1] {continue;}
                if report.cells==max_cells {return Ok(report);}
                report.cells+=1;
                let edge_ends=if reversed {
                    [Interval::point(exact_mirror(ends[0]).unwrap()),Interval::point(exact_mirror(ends[1]).unwrap())]
                }else{ends.map(Interval::point)};
                let upper=crate::curve_surface_composition::upper_mapped_cell(c,p,s,edge_ends,ends.map(Interval::point));
                if !matches!(upper,Ok(Some(upper)) if upper<=tolerance) {
                    // Outward endpoint mapping can touch the neighbouring
                    // surface chart. Bound short CLOSED end bands separately,
                    // leaving the full interior correlated on its own chart.
                    // The proposed partition grants nothing by itself.
                    let width=ends[1]-ends[0];
                    let x=ends[0]+width*2f64.powi(-28);
                    let y=ends[1]-width*2f64.powi(-28);
                    let mut proved=affine_pcurve && ends[0]<x && x<y && y<ends[1];
                    if proved {
                        for cell in [[ends[0],x],[x,y],[y,ends[1]]] {
                            if report.cells==max_cells {return Ok(report);}
                            report.cells+=1;
                            let bound=crate::curve_surface_composition::upper_mapped_cell(c,p,s,cell.map(Interval::point),cell.map(Interval::point));
                            if !matches!(bound,Ok(Some(upper)) if upper<=tolerance) {proved=false;break;}
                        }
                    }
                    if !proved {complete=false;break;}
                }
            }
            if complete {report.status=Status::WithinTolerance;return Ok(report);}
        }
    }
    // Identical native clocks need no normalized-to-source mapping at all.
    // Starting from each curve's literal knot breakpoints avoids splitting
    // every span out of a binary root cell and keeps the cell endpoints exact
    // at the authored knots.
    if !reversed && source_interval == p.domain() && p.domain() == c.domain()
        && !c.periodic && !p.periodic {
        let [a, b] = c.domain();
        let mut breaks = vec![a, b];
        for &knot in c.knots.iter().chain(p.knots.iter()) {
            if knot > a && knot < b {
                breaks.push(knot);
            }
        }
        breaks.sort_by(f64::total_cmp);
        breaks.dedup();
        let mut stack: Vec<[f64; 2]> = breaks
            .windows(2)
            .filter(|window| window[0] < window[1])
            .map(|window| [window[0], window[1]])
            .collect();
        while let Some([lo, hi]) = stack.pop() {
            if report.cells == max_cells {
                return Ok(report);
            }
            report.cells += 1;
            let ends = [Interval::point(lo), Interval::point(hi)];
            let cell_bound =
                crate::curve_surface_composition::upper_mapped_cell(c, p, s, ends, ends);
            if let Ok(Some(upper)) = cell_bound
                && upper <= tolerance
            {
                continue;
            }
            if let Some((_, upper)) = distance_from_ranges(
                c,
                p,
                s,
                Interval::new(lo, hi)?,
                Interval::new(lo, hi)?,
            )? && upper <= tolerance
            {
                continue;
            }
            let mid = lo + (hi - lo) * 0.5;
            if let Some((lower, upper)) = distance_from_ranges(
                c,
                p,
                s,
                Interval::point(mid),
                Interval::point(mid),
            )? && lower > tolerance
            {
                report.status = Status::Mismatch;
                report.witness = Some((mid - a) / (b - a));
                report.witness_distance = Some([lower, upper]);
                return Ok(report);
            }
            if mid == lo || mid == hi {
                return Ok(report);
            }
            stack.push([mid, hi]);
            stack.push([lo, mid]);
        }
        report.status = Status::WithinTolerance;
        return Ok(report);
    }
    let mut stack = vec![[0., 1.]];
    while let Some([lo, hi]) = stack.pop() {
        if report.cells == max_cells {
            return Ok(report);
        }
        report.cells += 1;
        let cell_bound = if source_interval==p.domain() {
            crate::curve_surface_composition::upper_cell(c,p,s,reversed,[lo,hi])
        } else {
            crate::curve_surface_composition::upper_cell_on(c,p,s,reversed,[lo,hi],source_interval)
        };
        if let Ok(Some(upper)) = cell_bound {
            if upper <= tolerance {
                continue;
            }
        }
        if let Some((_, upper)) = distance(c, p, s, Interval::new(lo, hi)?, reversed, source_interval)? {
            if upper <= tolerance {
                continue;
            }
        }
        let mid = lo + (hi - lo) * 0.5;
        if let Some((lower, upper)) = distance(c, p, s, Interval::point(mid), reversed, source_interval)? {
            if lower > tolerance {
                report.status = Status::Mismatch;
                report.witness = Some(mid);
                report.witness_distance = Some([lower, upper]);
                return Ok(report);
            }
        }
        if mid == lo || mid == hi {
            return Ok(report);
        }
        stack.push([mid, hi]);
        stack.push([lo, mid]);
    }
    report.status = Status::WithinTolerance;
    Ok(report)
}

/// Exact identity over normalized traversal, including supported literal C0
/// boundary restrictions and signed coordinate identity planes.
/// None means this representation or its chart-domain inclusion is unproven.
/// A returned decision distinguishes exact equality, difference and work limits.
pub fn verify_exact(c: &Curve, p: &Curve, s: &Surface, reversed: bool, max_work: u64)
    -> Result<Option<cad_predicates::BezierIdentityDecision>> {
    verify_exact_impl(c,p,s,reversed,max_work,true)
}
/// Homogeneous cross-product identity of a formal Bezier composition. This
/// report proves neither denominator positivity nor source chart membership.
/// A geometry caller must independently prove the actual restriction in-chart.
pub struct AlgebraicCompositionIdentity {
    pub outcome: cad_predicates::BezierIdentity,
    pub work_used: u64,
    pub context: cad_predicates::ContextIdentity,
}
pub fn verify_exact_algebraic(c:&Curve,p:&Curve,s:&Surface,reversed:bool,max_work:u64)
    -> Result<Option<AlgebraicCompositionIdentity>> {
    Ok(verify_exact_impl(c,p,s,reversed,max_work,false)?.map(|r|AlgebraicCompositionIdentity {
        outcome:r.outcome,work_used:r.work_used,context:r.context,
    }))
}
fn verify_exact_impl(c:&Curve,p:&Curve,s:&Surface,reversed:bool,max_work:u64,require_chart:bool)
    -> Result<Option<cad_predicates::BezierIdentityDecision>> {
    use cad_predicates::{AuthoredScalar, Limits, PredicateContext, SourceArena, ToleranceContext};
    c.validate()?;p.validate()?;s.validate()?;
    check(c.control_points[0].len()==3 && p.control_points[0].len()==2,"Agreement needs a 3D curve and 2D pcurve")?;
    if require_chart {
        if let Some(identity)=structured_boundary::verify(c,p,s,reversed,max_work)? {return Ok(Some(identity));}
        // The complete clamped owner can prove mismatches between distinct
        // normalized bases. The periodic/nonclamped trace owner may only
        // decline such a basis, so it must not preempt this stronger proof.
        if let Some(identity)=owned_boundary::verify(c,p,s,reversed,max_work)? {return Ok(Some(identity));}
        if let Some(identity)=bspline_trace::verify(c,p,s,reversed,max_work)? {return Ok(Some(identity));}
        if let Some(identity)=affine_bspline_lift::verify(c,p,s,reversed,max_work)? {return Ok(Some(identity));}
        if s.periodic_u || s.periodic_v || !trimmed_boundary::uv_clamped(p) {
            if let Some(identity) = trimmed_boundary::verify(c, p, s, reversed, c.domain(), p.domain(), max_work)? {
                return Ok(Some(identity));
            }
        }
    }
    let bezier=|knots:&[f64],degree:usize,n:usize| n==degree+1
        && knots[..=degree].iter().all(|x|*x==knots[degree])
        && knots[n..].iter().all(|x|*x==knots[n]);
    if !bezier(&c.knots,c.degree,c.control_points.len())
        || !bezier(&s.knots_u,s.degree_u,s.control_points.len())
        || !bezier(&s.knots_v,s.degree_v,s.control_points[0].len()) {
        if let Some(identity)=exact_natural_nurbs_boundary(c,p,s,reversed,max_work)? {return Ok(Some(identity));}
    }
    if c.periodic || p.periodic || s.periodic_u || s.periodic_v
        || c.degree>32 || p.degree>8 || s.degree_u>8 || s.degree_v>8
        || !bezier(&c.knots,c.degree,c.control_points.len())
        || !bezier(&p.knots,p.degree,p.control_points.len())
        || !bezier(&s.knots_u,s.degree_u,s.control_points.len())
        || !bezier(&s.knots_v,s.degree_v,s.control_points[0].len()) {
        return if require_chart {partial_boundary::verify(c,p,s,reversed,max_work)} else {Ok(None)};
    }
    let domain=[[s.knots_u[s.degree_u],s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v],s.knots_v[s.control_points[0].len()]]];
    // Positive rational weights put the entire pcurve in its control hull.
    if require_chart && p.control_points.iter().any(|v|(0..2).any(|k|v[k]<domain[k][0]||v[k]>domain[k][1])) {return Ok(None);}
    if p.degree==1&&p.weights[0]==p.weights[1] {
        for fixed in 0..2 {for end in 0..2 {
            let free=1-fixed;let a=&p.control_points[0];let b=&p.control_points[1];
            if a[fixed]!=domain[fixed][end]||b[fixed]!=a[fixed]{continue;}
            let forward=a[free]==domain[free][0]&&b[free]==domain[free][1];
            let backward=a[free]==domain[free][1]&&b[free]==domain[free][0];
            if !forward&&!backward{continue;}
            let size=[s.control_points.len(),s.control_points[0].len()];
            let row=if end==0{0}else{size[fixed]-1};let count=size[free];
            let mut values=Vec::new();
            for i in 0..c.control_points.len(){let i=if reversed{c.control_points.len()-1-i}else{i};values.extend(c.control_points[i].iter().copied());values.push(c.weights[i]);}
            for i in 0..count {
                let i=if backward{count-1-i}else{i};let (u,v)=if fixed==0{(row,i)}else{(i,row)};
                values.extend(s.control_points[u][v].iter().copied());values.push(s.weights[u][v]);
            }
            let source=SourceArena::authored("natural-bezier-boundary",1,values.into_iter().map(|v|AuthoredScalar::Binary64Bits(v.to_bits())).collect()).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid natural boundary source"))?;
            let mut index=0;let mut leaf=||{let r=source.leaf(index).unwrap();index+=1;r};
            let first:Vec<_>=(0..c.control_points.len()).map(|_|std::array::from_fn(|_|leaf())).collect();
            let second:Vec<_>=(0..count).map(|_|std::array::from_fn(|_|leaf())).collect();
            let tolerance=ToleranceContext::default_valid();let mut ctx=PredicateContext::new(&source,&tolerance,Limits{max_work,..Limits::default()},None);
            return cad_predicates::rational_bezier_identity(&mut ctx,&first,&second).map(Some).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid natural boundary identity request"));
        }}
    }
    // A coordinate identity plane needs no polynomial surface composition.
    // Recognize the exact authored chart, then lift pcurve controls by copying
    // original numbers only. No fitted plane or rounded affine inverse is used.
    if s.degree_u==1&&s.degree_v==1&&s.weights.iter().flatten().all(|w|*w==s.weights[0][0]) {
        for axes in [[0,1],[0,2],[1,0],[1,2],[2,0],[2,1]] {
            let fixed=3-axes[0]-axes[1];let height=s.control_points[0][0][fixed];
            let identity=(0..2).all(|u|(0..2).all(|v| {
                let point=&s.control_points[u][v];
                point[axes[0]]==domain[0][u]&&point[axes[1]]==domain[1][v]&&point[fixed]==height
            }));
            if !identity{continue;}
            let mut values=Vec::new();
            for i in 0..c.control_points.len(){let i=if reversed{c.control_points.len()-1-i}else{i};values.extend(c.control_points[i].iter().copied());values.push(c.weights[i]);}
            for (point,weight) in p.control_points.iter().zip(&p.weights){
                let mut lifted=[height;3];lifted[axes[0]]=point[0];lifted[axes[1]]=point[1];values.extend(lifted);values.push(*weight);
            }
            let source=SourceArena::authored("identity-plane-boundary",1,values.into_iter().map(|v|AuthoredScalar::Binary64Bits(v.to_bits())).collect()).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid identity plane source"))?;
            let mut index=0;let mut leaf=||{let r=source.leaf(index).unwrap();index+=1;r};
            let first:Vec<_>=(0..c.control_points.len()).map(|_|std::array::from_fn(|_|leaf())).collect();
            let second:Vec<_>=(0..p.control_points.len()).map(|_|std::array::from_fn(|_|leaf())).collect();
            let tolerance=ToleranceContext::default_valid();let mut ctx=PredicateContext::new(&source,&tolerance,Limits{max_work,..Limits::default()},None);
            return cad_predicates::rational_bezier_identity(&mut ctx,&first,&second).map(Some).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid identity plane boundary request"));
        }
    }
    let mut values=Vec::new();
    for i in 0..c.control_points.len() {
        let i=if reversed {c.control_points.len()-1-i}else{i};
        values.extend(c.control_points[i].iter().copied());values.push(c.weights[i]);
    }
    for (v,w) in p.control_points.iter().zip(&p.weights){values.extend(v.iter().copied());values.push(*w);}
    for (row,weights) in s.control_points.iter().zip(&s.weights){for (v,w) in row.iter().zip(weights){values.extend(v.iter().copied());values.push(*w);}}
    values.extend(domain.into_iter().flatten());
    let source=SourceArena::authored("curve-surface-agreement",1,values.into_iter().map(|v|AuthoredScalar::Binary64Bits(v.to_bits())).collect())
        .map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid authored composition source"))?;
    let mut index=0;let mut leaf=||{let r=source.leaf(index).unwrap();index+=1;r};
    let cc:Vec<_>=(0..c.control_points.len()).map(|_|std::array::from_fn(|_|leaf())).collect();
    let pp:Vec<_>=(0..p.control_points.len()).map(|_|std::array::from_fn(|_|leaf())).collect();
    let ss:Vec<Vec<_>>=s.control_points.iter().map(|row|row.iter().map(|_|std::array::from_fn(|_|leaf())).collect()).collect();
    let dd=std::array::from_fn(|_|std::array::from_fn(|_|leaf()));
    let tolerance=ToleranceContext::default_valid();
    let mut ctx=PredicateContext::new(&source,&tolerance,Limits{max_work,..Limits::default()},None);
    // A constant-weight linear pcurve spanning one full tensor boundary is
    // exactly normalized affine traversal of that boundary Bezier curve.
    // Keep the complete immutable source arena/context and shared work limit;
    // compare authored boundary controls, never a rounded extracted curve.
    if p.degree==1 && p.weights[0]==p.weights[1] {
        let a=&p.control_points[0];let b=&p.control_points[1];
        for axis in 0..2 {
            let fixed=1-axis;
            if a[fixed]!=b[fixed] {continue;}
            let at=if a[fixed]==domain[fixed][0] {0}
                else if a[fixed]==domain[fixed][1] {if fixed==0 {ss.len()-1} else {ss[0].len()-1}}
                else {continue;};
            let forward=a[axis]==domain[axis][0] && b[axis]==domain[axis][1];
            let backward=a[axis]==domain[axis][1] && b[axis]==domain[axis][0];
            let degree=if axis==0 {s.degree_u} else {s.degree_v};
            if (!forward && !backward) || c.degree!=degree {continue;}
            let mut boundary=if axis==0 {ss.iter().map(|row|row[at]).collect::<Vec<_>>()}
                else {ss[at].clone()};
            if backward {boundary.reverse();}
            return cad_predicates::rational_bezier_identity(&mut ctx,&cc,&boundary)
                .map(Some).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid tensor boundary identity request"));
        }
    }
    cad_predicates::rational_bezier_composition_identity(&mut ctx,&cc,&pp,&ss,dd)
        .map(Some).map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid composition identity request"))
}
// A clamped tensor endpoint restricts exactly to its original control row.
// Matching the complete univariate knot basis and authored controls/weights
// proves a multi-span trace, without rounded knot insertion or composition.
// The subsequent predicate sees identical coefficients or constant-weight
// polynomial rows. Global constant weights cancel in every NURBS basis. Its
// Bezier identity binds the immutable source/context and charges exact work;
// arbitrary different NURBS coefficient sequences are never equated.
fn exact_natural_nurbs_boundary(c:&Curve,p:&Curve,s:&Surface,reversed:bool,max_work:u64)
    -> Result<Option<cad_predicates::BezierIdentityDecision>> {
    use cad_predicates::{AuthoredScalar,Limits,PredicateContext,SourceArena,ToleranceContext};
    let clamped=|k:&[f64],d:usize,n:usize|k[..=d].iter().all(|x|*x==k[d])
        && k[n..].iter().all(|x|*x==k[n])&&k[d+1]>k[d]&&k[n-1]<k[n];
    let continuous=|k:&[f64],d:usize,n:usize|{
        let mut i=d+1;
        while i<n {let mut end=i+1;while end<n&&k[end]==k[i]{end+=1;}
            if k[i]>k[d]&&k[i]<k[n]&&end-i>d{return false;}i=end;}
        true
    };
    if c.periodic||p.periodic||s.periodic_u||s.periodic_v||p.degree!=1
        ||p.control_points.len()!=2||p.weights[0]!=p.weights[1]
        ||p.knots!=[0.,0.,1.,1.]||c.domain()!=[0.,1.]
        ||c.control_points.len()>33||s.degree_u>8||s.degree_v>8
        ||!clamped(&c.knots,c.degree,c.control_points.len())
        ||!clamped(&s.knots_u,s.degree_u,s.control_points.len())
        ||!clamped(&s.knots_v,s.degree_v,s.control_points[0].len())
        ||!continuous(&s.knots_u,s.degree_u,s.control_points.len())
        ||!continuous(&s.knots_v,s.degree_v,s.control_points[0].len()) {return Ok(None);}
    let sizes=[s.control_points.len(),s.control_points[0].len()];
    let degrees=[s.degree_u,s.degree_v];let knots=[&s.knots_u,&s.knots_v];
    for fixed in 0..2 {for end in 0..2 {
        let free=1-fixed;let a=&p.control_points[0];let b=&p.control_points[1];
        if a[fixed]!=knots[fixed][if end==0{degrees[fixed]}else{sizes[fixed]}]
            ||b[fixed]!=a[fixed]||knots[free][degrees[free]]!=0.||knots[free][sizes[free]]!=1.
            ||c.degree!=degrees[free]||c.control_points.len()!=sizes[free] {continue;}
        let backward=if a[free]==0.&&b[free]==1.{false}
            else if a[free]==1.&&b[free]==0.{true}else{continue};
        let mirror=reversed!=backward;
        if c.knots.len()!=knots[free].len() {continue;}
        let same_basis=c.knots.iter().enumerate().all(|(i,&x)|{
            if !mirror{return x==knots[free][i];}
            let y=knots[free][c.knots.len()-1-i];
            // TwoSum residual: rounded x+y==1 alone is not exact mirroring.
            let sum=x+y;let vy=sum-x;
            sum==1.&&(x-(sum-vy))+(y-vy)==0.
        });
        if !same_basis {continue;}
        let row=if end==0{0}else{sizes[fixed]-1};
        let indices=|i|if fixed==0{(row,i)}else{(i,row)};
        let polynomial=c.weights.iter().all(|&w|w==c.weights[0])
            &&(0..sizes[free]).all(|i|{let(u,v)=indices(i);let(a,b)=indices(0);s.weights[u][v]==s.weights[a][b]});
        let same_controls=(0..sizes[free]).all(|i|{
            let ci=if mirror{sizes[free]-1-i}else{i};let(u,v)=indices(i);
            c.control_points[ci]==s.control_points[u][v]&&(c.weights[ci]==s.weights[u][v]||polynomial)
        });
        if !same_controls {continue;}
        let mut values=Vec::new();
        for i in 0..sizes[free] {let ci=if mirror{sizes[free]-1-i}else{i};
            values.extend(c.control_points[ci].iter().copied());values.push(c.weights[ci]);}
        for i in 0..sizes[free] {let(u,v)=indices(i);values.extend(s.control_points[u][v].iter().copied());values.push(s.weights[u][v]);}
        // Bind the complete basis and traversal to the proof context as well.
        values.extend(c.knots.iter().copied());values.extend(s.knots_u.iter().copied());values.extend(s.knots_v.iter().copied());
        values.extend(p.knots.iter().copied());values.extend(p.control_points.iter().flatten().copied());values.extend(p.weights.iter().copied());
        values.extend([c.degree as f64,s.degree_u as f64,s.degree_v as f64,reversed as u8 as f64]);
        let source=SourceArena::authored("natural-multispan-nurbs-boundary",1,values.into_iter().map(|v|AuthoredScalar::Binary64Bits(v.to_bits())).collect())
            .map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid NURBS boundary source"))?;
        let mut index=0;let mut leaf=||{let r=source.leaf(index).unwrap();index+=1;r};
        let first:Vec<_>=(0..sizes[free]).map(|_|std::array::from_fn(|_|leaf())).collect();
        let second:Vec<_>=(0..sizes[free]).map(|_|std::array::from_fn(|_|leaf())).collect();
        let tolerance=ToleranceContext::default_valid();let mut ctx=PredicateContext::new(&source,&tolerance,Limits{max_work,..Limits::default()},None);
        return cad_predicates::rational_bezier_identity(&mut ctx,&first,&second).map(Some)
            .map_err(|_|crate::Error::new("NURBS_INVALID_INPUT","Invalid NURBS boundary identity request"));
    }}
    Ok(None)
}
#[cfg(test)]
#[path="../tests/curve_surface_agreement_tests.rs"]
mod tests;

mod owned_boundary;
mod bspline_trace;
mod correspondence;
pub use correspondence::{
    CorrespondenceReport, verify_correspondence, verify_oriented_correspondence,
    verify_parameter_correspondence, verify_parameter_clocks, parameter_clock_error_bound,
};

/// Method proposes a definition only; admission comes from continuous evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiftMethod {
    AffineProposal,
    TensorComposition,
    IsoparametricProposal,
}
fn affine_lift_candidate(p: &Curve, s: &Surface) -> Result<Option<Curve>> {
    if p.periodic
        || s.periodic_u
        || s.periodic_v
        || s.degree_u != 1
        || s.degree_v != 1
        || s.control_points.len() != 2
        || s.control_points[0].len() != 2
        || s.weights.iter().flatten().any(|&w| w != s.weights[0][0])
    {
        return Ok(None);
    }
    let origin = &s.control_points[0][0];
    let a: [f64; 3] = std::array::from_fn(|k| s.control_points[1][0][k] - origin[k]);
    let b: [f64; 3] = std::array::from_fn(|k| s.control_points[0][1][k] - origin[k]);
    if (0..3).any(|k| s.control_points[1][1][k] - s.control_points[1][0][k] != b[k]) {
        return Ok(None);
    }
    let domain = [[s.knots_u[1], s.knots_u[2]], [s.knots_v[1], s.knots_v[2]]];
    if domain.iter().any(|d| !(d[1] - d[0]).is_finite()) {
        return Ok(None);
    }
    let mut curve = p.clone();
    curve.control_points = p
        .control_points
        .iter()
        .map(|q| {
            let u = (q[0] - domain[0][0]) / (domain[0][1] - domain[0][0]);
            let v = (q[1] - domain[1][0]) / (domain[1][1] - domain[1][0]);
            (0..3).map(|k| origin[k] + a[k] * u + b[k] * v).collect()
        })
        .collect();
    curve.validate()?;
    Ok(Some(curve))
}

pub struct LiftReport {
    /// Present only after the actual returned coefficients pass full agreement.
    pub curve: Option<Curve>,
    pub evidence: Option<Report>,
    pub method: Option<LiftMethod>,
    pub cells: usize,
}
/// Lift a chart curve into 3D. Optional owned endpoints are authored before the
/// full-interval check, so endpoint edits never inherit an obsolete certificate.
/// Unsupported composition may propose original isoparametric restrictions;
/// these still must match the complete ORIGINAL pcurve/surface within tolerance.
/// No fit sample, exact-identity claim or silent pcurve change grants admission.
pub fn lift(
    p: &Curve,
    s: &Surface,
    endpoints: Option<[[f64; 3]; 2]>,
    tolerance: f64,
    max_cells: usize,
) -> Result<LiftReport> {
    p.validate()?;
    s.validate()?;
    check(
        p.control_points[0].len() == 2
            && s.control_points[0][0].len() == 3
            && tolerance.is_finite()
            && tolerance > 0.
            && max_cells <= 100000
            && endpoints
                .as_ref()
                .is_none_or(|ps| ps.iter().flatten().all(|x| x.is_finite())),
        "Lift requires 2D/3D definitions, finite endpoints and bounded positive tolerance",
    )?;
    let mut out = LiftReport {
        curve: None,
        evidence: None,
        method: None,
        cells: 0,
    };
    if max_cells == 0 {
        return Ok(out);
    }
    let mut candidates = Vec::new();
    if let Some(c)=product_iso::candidate(p,s)? {
        candidates.push((LiftMethod::IsoparametricProposal,c));
    }
    let mut extended_tensor = None;
    // An affine support can retain the original pcurve degree and poles.
    // Prefer that compact proposal; the same full original-source admission
    // still follows all endpoint edits below.
    if let Some(c) = affine_lift_candidate(p, s)? {
        candidates.push((LiftMethod::AffineProposal, c));
    }
    if let Some(c) = crate::curve_surface_composition::trace_candidate(p, s)? {
        if p.degree==1 && p.control_points.len()==2 && s.degree_u+s.degree_v>8 {
            // Preserve compact already-supported iso proposals. The expanded
            // tensor trace is tried afterward, with the same original proof.
            extended_tensor=Some((LiftMethod::TensorComposition,c));
        }else{
            candidates.push((LiftMethod::TensorComposition, c));
        }
    }
    if p.degree == 1 && p.control_points.len() == 2 && !p.periodic && !s.periodic_u && !s.periodic_v
    {
        for fixed in 0..2 {
            let a = p.control_points[0][1 - fixed];
            let b = p.control_points[1][1 - fixed];
            if a == b {
                continue;
            }
            let value = p.control_points[0][fixed] * 0.5 + p.control_points[1][fixed] * 0.5;
            let axis = if fixed == 0 {
                crate::surface::Axis::U
            } else {
                crate::surface::Axis::V
            };
            let d = if fixed == 0 {
                [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]]
            } else {
                [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]]
            };
            let free = if fixed == 0 {
                [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]]
            } else {
                [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]]
            };
            if value < d[0] || value > d[1] || a.min(b) < free[0] || a.max(b) > free[1] {
                continue;
            }
            let mut c = s.iso(axis, value)?.trim(a.min(b), a.max(b))?;
            if a > b {
                c = c.reverse()?;
            }
            candidates.push((LiftMethod::IsoparametricProposal, c));
        }
    }
    candidates.extend(extended_tensor);
    for (method, mut c) in candidates {
        if out.cells == max_cells {
            break;
        }
        if let Some(ps) = endpoints {
            let last = c.control_points.len() - 1;
            c.control_points[0] = ps[0].to_vec();
            c.control_points[last] = ps[1].to_vec();
            product_iso::author_owned_station(&mut c,p,s,ps)?;
        }
        let evidence = verify(&c, p, s, false, tolerance, max_cells - out.cells)?;
        out.cells += evidence.cells;
        let accepted = evidence.status == Status::WithinTolerance;
        out.evidence = Some(evidence);
        if accepted {
            out.curve = Some(c);
            out.method = Some(method);
            break;
        }
    }
    Ok(out)
}

mod structured_boundary;
mod partial_boundary;
mod line_image;
pub use line_image::verify_axis_line_image;

mod projective_image;
pub use projective_image::verify_projective_image;

#[cfg(test)]
mod exact_affine_mapping_tests {
    use super::*;
    use num_rational::BigRational as Q;

    fn contains(interval: Interval, value: &Q) -> bool {
        let lo = Q::from_float(interval.lo).unwrap();
        let hi = Q::from_float(interval.hi).unwrap();
        lo <= *value && *value <= hi
    }

    #[test]
    fn the_short_range_equals_the_rational_one() {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut decided = 0;
        for i in 0..20_000 {
            let scale = 10f64.powi(i % 25 - 12);
            let a = (next() - 0.5) * scale;
            let b = a + next() * [1., scale, 1e-9][i as usize % 3];
            let mut t = [next(), next()];
            if i % 5 == 0 {
                t = t.map(|t| (t * 64.).floor() / 64.);
            }
            if i % 7 == 0 {
                t = [0., 1.];
            }
            t.sort_by(f64::total_cmp);
            let t = Interval::new(t[0], t[1]).unwrap();
            for reversed in [false, true] {
                if let Some(short) = short_mapped_range(a, b, t, reversed) {
                    decided += 1;
                    assert_eq!(Some(short), exact_mapped_range(a, b, t, reversed), "{a} {b} {t:?} {reversed}");
                }
            }
        }
        assert!(decided > 36_000, "{decided}");
    }

    #[test]
    fn dyadic_knots_stay_exact_and_arbitrary_ratios_stay_enclosed() {
        let at_knot = mapped_range([0., 2.], Interval::point(1. / 16.), false).unwrap();
        assert_eq!(at_knot, Interval::point(1. / 8.));
        let reversed = mapped_range([0., 2.], Interval::point(1. / 16.), true).unwrap();
        assert_eq!(reversed, Interval::point(2. - 1. / 8.));

        let domains = [
            [0., 1.],
            [0., 2.],
            [0., 4.],
            [-3., 5.],
            [0.1, 2.7],
            [1e-6, 7.3e5],
            [-1e8, 3.5],
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for [a, b] in domains {
            for _ in 0..64 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let t = (state >> 11) as f64 / (1u64 << 53) as f64;
                for reversed in [false, true] {
                    let interval = mapped_range([a, b], Interval::point(t), reversed).unwrap();
                    let normalized = if reversed { 1. - t } else { t };
                    let exact = Q::from_float(a).unwrap()
                        + (Q::from_float(b).unwrap() - Q::from_float(a).unwrap())
                            * Q::from_float(normalized).unwrap();
                    assert!(contains(interval, &exact), "{a} {b} {t} {reversed} -> {interval:?}");
                    assert!(interval.lo >= a && interval.hi <= b);
                }
            }
        }
    }
}
