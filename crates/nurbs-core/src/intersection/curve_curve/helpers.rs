//! Curve/curve subdivision helpers: contact classification and clipping.
use super::*;

pub(super) fn tangent_sine(first: &Curve, second: &Curve, t: f64, u: f64) -> Result<f64> {
    let mut best: f64 = 0.;
    for va in curve_tangents(first, t)? {
        for vb in curve_tangents(second, u)? {
            let la = norm3(va);
            let lb = norm3(vb);
            if !la.is_finite() || !lb.is_finite() || la <= 0. || lb <= 0. {
                continue;
            }
            let c = cross3(va.map(|x| x / la), vb.map(|x| x / lb));
            best = best.max(norm3(c));
        }
    }
    Ok(best)
}

/// Contact class from derivative vanishing order of the relative curve.
pub(super) fn contact_class(
    first: &Curve,
    second: &Curve,
    t: f64,
    u: f64,
    floor: f64,
) -> Result<ContactClass> {
    let sine = tangent_sine(first, second, t, u)?;
    if sine > TRANSVERSE_SINE {
        return Ok(ContactClass::Transverse);
    }
    let ja = first.evaluate(t)?;
    let jb = second.evaluate(u)?;
    let Some(ref a1) = ja.d1 else {
        return Ok(ContactClass::UnresolvedConditioning);
    };
    let Some(ref b1) = jb.d1 else {
        return Ok(ContactClass::UnresolvedConditioning);
    };
    let va = point3(a1)?;
    let vb = point3(b1)?;
    let la = norm3(va);
    let lb = norm3(vb);
    if !la.is_finite() || !lb.is_finite() || la <= floor || lb <= floor {
        return Ok(ContactClass::PoleOrSingular);
    }
    // Align second tangent to first; relative second derivative decides parity.
    let scale = la / lb;
    let aligned = vb.map(|x| x * scale);
    let relative1 = [va[0] - aligned[0], va[1] - aligned[1], va[2] - aligned[2]];
    if norm3(relative1) > floor {
        // Near-parallel but first-order residual: odd contact (crossing tangency).
        return Ok(ContactClass::OddTangency);
    }
    match (&ja.d2, &jb.d2) {
        (Some(a2), Some(b2)) => {
            let ra = point3(a2)?;
            let rb = point3(b2)?;
            let relative2 = [
                ra[0] - rb[0] * scale,
                ra[1] - rb[1] * scale,
                ra[2] - rb[2] * scale,
            ];
            if norm3(relative2) > floor {
                Ok(ContactClass::EvenTangency)
            } else {
                Ok(ContactClass::HigherOrderContact)
            }
        }
        _ => Ok(ContactClass::OddTangency),
    }
}

pub(super) fn proportional_homogeneous(a: &[[f64; 4]], b: &[[f64; 4]], tol: f64) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut scale = None;
    for (pa, pb) in a.iter().zip(b) {
        for axis in 0..4 {
            if pa[axis].abs() <= tol && pb[axis].abs() <= tol {
                continue;
            }
            if pa[axis].abs() <= tol || pb[axis].abs() <= tol {
                return false;
            }
            let ratio = pa[axis] / pb[axis];
            match scale {
                None => scale = Some(ratio),
                Some(s) if (ratio - s).abs() > tol.max(s.abs() * 1e-9) => return false,
                _ => {}
            }
        }
    }
    scale.is_some()
}

pub(super) fn collinear_direction(h: &[[f64; 4]]) -> Option<[f64; 3]> {
    let origin = [h[0][0] / h[0][3], h[0][1] / h[0][3], h[0][2] / h[0][3]];
    let mut direction = None;
    for p in &h[1..] {
        let point = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
        let d = [
            point[0] - origin[0],
            point[1] - origin[1],
            point[2] - origin[2],
        ];
        if norm3(d) <= 1e-14 {
            continue;
        }
        match direction {
            None => direction = Some(d),
            Some(dir) => {
                if norm3(cross3(dir, d)) > 1e-9 * norm3(dir) * norm3(d) {
                    return None;
                }
            }
        }
    }
    direction.map(|d| {
        let n = norm3(d).max(f64::from_bits(1));
        d.map(|x| x / n)
    })
}

pub(super) fn project_line_parameter(point: [f64; 3], origin: [f64; 3], direction: [f64; 3]) -> f64 {
    dot3(
        [
            point[0] - origin[0],
            point[1] - origin[1],
            point[2] - origin[2],
        ],
        direction,
    )
}

pub(super) type CurveSpanPending = (
    [f64; 2],
    [f64; 2],
    Option<Vec<[f64; 4]>>,
    Option<Vec<[f64; 4]>>,
    usize,
);

pub(super) struct CurveIntersectionBox<'a> {
    pub(super) first: &'a Curve,
    pub(super) second: &'a Curve,
    pub(super) ta: [f64; 2],
    pub(super) tb: [f64; 2],
    pub(super) ha: &'a [[f64; 4]],
    pub(super) hb: &'a [[f64; 4]],
    pub(super) floor: f64,
}

pub(super) fn push_point(report: &mut CurveCurveReport, component: CcComponent) {
    let duplicate = report.components.iter().any(|c| {
        c.kind == CurveCurveComponentKind::Point
            && c.first == component.first
            && c.second == component.second
            && c.first_wrap == component.first_wrap
            && c.second_wrap == component.second_wrap
    });
    if !duplicate {
        report.components.push(component);
    }
}

/// Cheap conservative separation test on authored homogeneous control hulls.
/// The precise interval enclosure is a subset of this hull, so a disjoint hull
/// result implies the precise `curves_excluded` result; callers only run the
/// interval enclosure when these hulls overlap.
pub(super) fn hulls_disjoint(a: &[[f64; 4]], b: &[[f64; 4]]) -> bool {
    let hull = |points: &[[f64; 4]]| {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in points {
            for axis in 0..3 {
                let x = p[axis] / p[3];
                lo[axis] = lo[axis].min(next_down(x));
                hi[axis] = hi[axis].max(next_up(x));
            }
        }
        [lo, hi]
    };
    let ra = hull(a);
    let rb = hull(b);
    (0..3).any(|axis| ra[1][axis] < rb[0][axis] || rb[1][axis] < ra[0][axis])
}

/// Homogeneous Bernstein control hull of one complete original knot span.
/// `Curve::trim` materializes the span as a clamped Bézier piece, whose control
/// points are Bernstein coefficients; subdividing those with de Casteljau is a
/// valid enclosure of both halves. Active B-spline controls are NOT Bernstein
/// coefficients unless the span is clamped at both ends, so they cannot be
/// subdivided directly. The trim happens once per span, never per span pair.
pub(super) fn span_hull(curve: &Curve, interval: [f64; 2]) -> Result<Vec<[f64; 4]>> {
    let piece = curve.trim(interval[0], interval[1])?;
    homogeneous4(&piece)
}

/// Fat-line clip pre-filter decision for one queued box.
pub(super) enum ClipDecision {
    /// No clip was accepted; fall through to bisection.
    Continue,
    /// The fat-line band separated the pieces.
    Excluded,
    /// Both parameter intervals shrank; requeue the clipped box.
    Shrunk { ta: [f64; 2], tb: [f64; 2] },
}

pub(super) fn clip_decision(
    first_open: &Curve,
    second_open: &Curve,
    ta: [f64; 2],
    tb: [f64; 2],
    ha: &[[f64; 4]],
    hb: &[[f64; 4]],
    clip_budget: usize,
) -> Result<ClipDecision> {
    let mut budget = clip_budget;
    match bezier_clip::clip_pair_with_hulls(first_open, second_open, ta, tb, ha, hb, &mut budget)? {
        None => Ok(ClipDecision::Excluded),
        Some([na0, na1, nb0, nb1]) => {
            let shrink = ((na1 - na0) / (ta[1] - ta[0])).max((nb1 - nb0) / (tb[1] - tb[0]));
            // Only accept a real shrink (geometric decay preserves the
            // termination argument); otherwise fall through to bisect.
            if shrink < 0.8
                && ta[0] <= na0
                && na0 < na1
                && na1 <= ta[1]
                && tb[0] <= nb0
                && nb0 < nb1
                && nb1 <= tb[1]
            {
                Ok(ClipDecision::Shrunk { ta: [na0, na1], tb: [nb0, nb1] })
            } else {
                Ok(ClipDecision::Continue)
            }
        }
    }
}

/// Build the per-box view consumed by contact and resolution helpers.
pub(super) fn make_box<'a>(
    first: &'a Curve,
    second: &'a Curve,
    ta: [f64; 2],
    tb: [f64; 2],
    ha: &'a [[f64; 4]],
    hb: &'a [[f64; 4]],
    floor: f64,
) -> CurveIntersectionBox<'a> {
    CurveIntersectionBox {
        first,
        second,
        ta,
        tb,
        ha,
        hb,
        floor,
    }
}

/// Midpoints and splittability of one parameter box.
pub(super) struct BoxGeometry {
    pub(super) width_a: f64,
    pub(super) width_b: f64,
    pub(super) tm: f64,
    pub(super) um: f64,
    pub(super) can_a: bool,
    pub(super) can_b: bool,
}

pub(super) fn box_geometry(ta: [f64; 2], tb: [f64; 2]) -> BoxGeometry {
    let width_a = ta[1] - ta[0];
    let width_b = tb[1] - tb[0];
    let tm = ta[0] + width_a * 0.5;
    let um = tb[0] + width_b * 0.5;
    BoxGeometry {
        width_a,
        width_b,
        tm,
        um,
        can_a: tm > ta[0] && tm < ta[1],
        can_b: um > tb[0] && um < tb[1],
    }
}
