//! A product of two nonconstant homogeneous factors can have crossing
//! isocurves even when neither coordinate is independent of the other.
use super::*;
use nurbs_core::curve_plane::tensor::{self, TensorPartition};

pub(super) fn partition(
    s: &Surface,
    p: Plane,
    options: Options,
) -> Result<Option<TensorPartition>> {
    if s.control_points
        .len()
        .saturating_mul(s.control_points[0].len())
        > options.max_boxes
    {
        return Ok(None);
    }
    let limits = tensor::Limits {
        max_cells: options.max_boxes,
        max_exact_work: cad_predicates::MAX_WORK.min(options.max_boxes as u64 * 128),
        parameter_tolerance: options.parameter_tolerance.min(1e-12),
        distance_tolerance: options.distance_tolerance,
    };
    match tensor::partition(s, p.normal, p.offset, limits) {
        Err(e)
            if e.code == nurbs_numerics::RESOURCE_LIMIT
                || e.code == nurbs_numerics::NUMERIC_ERROR =>
        {
            Ok(None)
        }
        other => other,
    }
}

pub(super) fn multiplicity(r: &tensor::Root) -> Option<u32> {
    let first = r.orders.first().copied().flatten()?;
    r.orders
        .iter()
        .all(|x| *x == Some(first))
        .then_some(first as u32)
}

pub(super) fn line(
    s: &Surface,
    p: Plane,
    start: [f64; 2],
    end: [f64; 2],
    order: Option<u32>,
) -> Result<SurfaceTrace> {
    Ok(if order.is_some_and(|m| m > 1) {
        SurfaceTrace::Pcurve {
            surface: s.clone(),
            plane: Some(p),
            uv_curve: Curve::from_polyline(vec![start.to_vec(), end.to_vec()])?,
            multiplicity: order,
        }
    } else {
        SurfaceTrace::Line {
            surface: s.clone(),
            plane: p,
            start,
            end,
        }
    })
}

pub(super) fn section(
    s: &Surface,
    p: Plane,
    options: Options,
) -> Result<Option<Report<SurfacePlaneComponent>>> {
    let Some(r) = partition(s, p, options)? else {
        return Ok(None);
    };
    // Keep established procedural ruled clocks for a simple transverse
    // section across all rulings. They carry independent conversion rules.
    if s.degree_v == 1 && r.axes[0].roots.is_empty() {
        return Ok(None);
    }
    let domain = surface_domain(s);
    let mut report = Report {
        boxes_visited: r.cells,
        ..Report::default()
    };
    if r.pivot_sign == 0 {
        report.components.push(SurfacePlaneComponent::Overlap {
            parameter_box: domain,
            control_residual: 0.,
        });
        return Ok(Some(report));
    }
    let plane = p.normalized()?;
    for (k, axis) in r.axes.iter().enumerate() {
        for band in &axis.bands {
            if band.sign == 0 {
                let mut region = domain;
                region[k * 2..k * 2 + 2].copy_from_slice(&band.range);
                report.components.push(SurfacePlaneComponent::Overlap {
                    parameter_box: region,
                    control_residual: 0.,
                });
            }
        }
        for root in &axis.roots {
            if axis
                .bands
                .iter()
                .any(|b| b.sign == 0 && b.range.contains(&root.parameter))
            {
                continue;
            }
            let mut start = [domain[0], domain[2]];
            let mut end = [domain[1], domain[3]];
            start[k] = root.parameter;
            end[k] = root.parameter;
            let mut region = domain;
            region[k * 2..k * 2 + 2].copy_from_slice(&root.bounds);
            let trace = line(s, plane, start, end, multiplicity(root))?;
            super::surface_plane::add_trace(
                &mut report,
                region,
                trace,
                options.distance_tolerance,
            )?;
        }
    }
    Ok(Some(report))
}
