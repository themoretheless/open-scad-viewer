//! Adapt complete contact censuses to the existing numerical trace contract.
use super::*;

fn trace(s: &Surface, plane: Option<Plane>, uv_curve: Curve, m: u32) -> SurfaceTrace {
    SurfaceTrace::Pcurve {
        surface: s.clone(),
        plane,
        uv_curve,
        multiplicity: Some(m),
    }
}

fn point(s: &Surface, uv: [f64; 2]) -> Result<SurfacePoint> {
    Ok(SurfacePoint {
        uv,
        point: s.evaluate_validated(uv[0], uv[1])?.point,
        plane_residual: 0.,
    })
}

pub(in crate::queries) fn plane_section(
    s: &Surface,
    p: Plane,
    o: Options,
) -> Result<Option<Report<SurfacePlaneComponent>>> {
    let Some(result) = solve_plane(s, p, o, true)? else {
        return Ok(None);
    };
    let plane = p.normalized()?;
    let mut report = Report {
        boxes_visited: result.boxes_visited,
        ..Default::default()
    };
    for event in result.points {
        let mut hit = point(s, event.first)?;
        hit.plane_residual = plane.distance(hit.point).abs();
        if !hit.plane_residual.is_finite() || hit.plane_residual > o.distance_tolerance {
            report.unresolved(surface_domain(s), UnresolvedReason::NearCoincidence);
        } else {
            report.components.push(SurfacePlaneComponent::Point(hit));
        }
    }
    for arc in result.branches {
        let path = trace(s, Some(plane), arc.first, arc.multiplicity);
        super::super::surface_plane::add_trace(
            &mut report,
            surface_domain(s),
            path,
            o.distance_tolerance,
        )?;
    }
    Ok(Some(report))
}

pub(in crate::queries) fn paired_section(
    a: &Surface,
    b: &Surface,
    o: Options,
) -> Result<Option<Report<SurfaceSurfaceComponent>>> {
    let Some(result) = quadratic_sheet_contacts(a, b, o)? else {
        return Ok(None);
    };
    let mut report = Report {
        boxes_visited: result.boxes_visited,
        ..Default::default()
    };
    let domain = || [surface_domain(a), surface_domain(b)].concat();
    for event in result.points {
        let first = point(a, event.first)?;
        let Some(uv) = event.second else {
            return Ok(None);
        };
        let second = point(b, uv)?;
        let residual = distance(first.point, second.point);
        if !residual.is_finite() || residual > o.distance_tolerance {
            report.unresolved(domain(), UnresolvedReason::NearCoincidence);
        } else {
            report.components.push(SurfaceSurfaceComponent::Point {
                first,
                second,
                residual,
            });
        }
    }
    for arc in result.branches {
        let first = Box::new(trace(a, None, arc.first, arc.multiplicity));
        let Some(curve) = arc.second else {
            return Ok(None);
        };
        let second = Box::new(trace(b, None, curve, arc.multiplicity));
        let mut maximum = 0_f64;
        for k in 0..=8 {
            let t = f64::from(k) / 8.;
            let e = distance(first.evaluate(t)?.point, second.evaluate(t)?.point);
            if !e.is_finite() {
                return Ok(None);
            }
            maximum = maximum.max(e);
        }
        if maximum > o.distance_tolerance {
            report.unresolved(domain(), UnresolvedReason::NearCoincidence);
        } else {
            report.components.push(SurfaceSurfaceComponent::Curve {
                first,
                second,
                max_sample_residual: maximum,
            });
        }
    }
    Ok(Some(report))
}
