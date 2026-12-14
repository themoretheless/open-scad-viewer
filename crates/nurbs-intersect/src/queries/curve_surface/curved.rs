//! Finite original-source curve/surface contacts. A converged distance to
//! one point is insufficient evidence for either existence or completeness.
use super::*;
use nurbs_core::intersection::certified_curve_surface::all_in_window_bounded;

type Box3 = [[f64; 2]; 3];
type Contacts = Report<CurveSurfaceComponent>;

fn flat(b: Box3) -> [f64; 6] {
    let [[a, b], [c, d], [e, f]] = b;
    [a, b, c, d, e, f]
}

pub(super) struct Root {
    pub(super) parameters: Box3,
    pub(super) position: Box3,
    pub(super) contact: Contact,
    pub(super) orientation: Option<i8>,
}

fn admit(c: &Curve, s: &Surface, options: Options, root: Root, out: &mut Contacts) -> Result<()> {
    let b = root.parameters;
    if b.iter()
        .any(|[lo, hi]| hi - lo > options.parameter_tolerance)
    {
        out.unresolved(
            flat(b),
            if out.boxes_visited >= options.max_boxes {
                UnresolvedReason::BudgetExceeded
            } else {
                UnresolvedReason::NearCoincidence
            },
        );
        return Ok(());
    }
    let [t, u, v] = b.map(|[a, b]| a.midpoint(b));
    let p = point3(&c.evaluate(t)?.point);
    let [x, y, z] = sub(p, s.evaluate(u, v)?.point);
    let residual = x.hypot(y).hypot(z);
    if !residual.is_finite() || residual > options.distance_tolerance {
        out.unresolved(flat(b), UnresolvedReason::NearCoincidence);
        return Ok(());
    }
    out.components.push(CurveSurfaceComponent::Point {
        curve: CurvePoint {
            parameter: t,
            parameter_interval: b[0],
            point: p,
            // The point structure is shared with planar contacts. Bound its
            // normal distance conservatively by the entire 3D residual.
            plane_residual: residual,
            contact: root.contact,
        },
        uv: [u, v],
        surface_residual: residual,
        enclosure: Some(CurveSurfaceEnclosure {
            uv_box: [b[1][0], b[1][1], b[2][0], b[2][1]],
            crossing_sign: root.orientation,
            position_bounds: root.position,
        }),
    });
    Ok(())
}

pub(super) fn intersect(c: &Curve, s: &Surface, options: Options) -> Result<Contacts> {
    let [u0, u1, v0, v1] = surface_domain(s);
    let window = [c.domain(), [u0, u1], [v0, v1]];
    let mut out = Contacts::default();
    let (lo, hi) = crate::nurbs_ss::bbox(s);
    if (0..3).any(|i| {
        c.control_points.iter().all(|p| p[i] < lo[i])
            || c.control_points.iter().all(|p| p[i] > hi[i])
    }) {
        out.boxes_visited = 1;
        out.bernstein_excluded = 1;
        return Ok(out);
    }
    if c.periodic
        || s.periodic_u
        || s.periodic_v
        || (c.degree + 1)
            .saturating_mul(s.degree_u + 1)
            .saturating_mul(s.degree_v + 1)
            > 4096
    {
        out.unresolved(flat(window), UnresolvedReason::UnsupportedSurface);
        return Ok(out);
    }
    // A one-dimensional overlap cannot be enumerated by an isolated-root
    // search. Avoid spending the entire allowance rediscovering this fact.
    if (0..3).any(|k| lo[k] == hi[k] && c.control_points.iter().all(|p| p[k] == lo[k])) {
        out.boxes_visited = 1;
        out.unresolved(flat(window), UnresolvedReason::CoincidentTrim);
        return Ok(out);
    }
    let roots = match all_in_window_bounded(c, s, window, options.max_boxes, options.max_depth) {
        Ok(roots) => roots,
        Err(e) if e.code == nurbs_numerics::RESOURCE_LIMIT => {
            out.unresolved(flat(window), UnresolvedReason::BudgetExceeded);
            return Ok(out);
        }
        Err(e) => return Err(e),
    };
    out.boxes_visited = roots.cells;
    out.bernstein_excluded = roots.excluded;
    if !roots.complete
        && let Some(exact) = super::quadric::contacts(c, s, options, &mut out.boxes_visited)?
    {
        for root in exact {
            admit(c, s, options, root, &mut out)?;
        }
        sort_contacts(&mut out);
        return Ok(out);
    }
    for b in roots.unresolved {
        let reason = if roots.cells == options.max_boxes {
            UnresolvedReason::BudgetExceeded
        } else if b
            .iter()
            .zip(window)
            .any(|(r, w)| r[0] == w[0] || r[1] == w[1])
        {
            UnresolvedReason::BoundaryCrossing
        } else {
            UnresolvedReason::TangencyOrMultipleRoot
        };
        out.unresolved(flat(b), reason);
    }
    for r in roots.roots {
        admit(
            c,
            s,
            options,
            Root {
                parameters: r.parameter_box,
                position: r.position_bounds,
                orientation: Some(r.crossing_sign),
                contact: Contact::Transverse,
            },
            &mut out,
        )?;
    }
    sort_contacts(&mut out);
    Ok(out)
}

fn sort_contacts(out: &mut Contacts) {
    out.components.sort_by(|a, b| {
        let key = |x: &CurveSurfaceComponent| match x {
            CurveSurfaceComponent::Point { curve, uv, .. } => [curve.parameter, uv[0], uv[1]],
            CurveSurfaceComponent::Overlap { curve_interval } => [curve_interval[0], 0., 0.],
        };
        let [t, u, v] = key(a);
        let [p, q, r] = key(b);
        t.total_cmp(&p).then(u.total_cmp(&q)).then(v.total_cmp(&r))
    });
}
