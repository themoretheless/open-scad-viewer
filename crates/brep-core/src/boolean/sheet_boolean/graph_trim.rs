//! A complete height graph inside a qualified stock box bounds one solid
//! on each side. Crop in the native chart and retain four rational walls.
//! Reject a partial cut, an internal hole, a folded projection or contact
//! with either of the two remaining stock faces.
use super::{footprint::exact, solid_trim::covered_by_sheet, *};
use crate::{graph_body, source_box};
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::{editing::surface_restriction::restrict, surface_injectivity::ExactAffineChart};
use std::collections::BTreeSet;

type Bounds = [[f64; 2]; 3];
type Point = [Q; 2];

struct Cap {
    axis: usize,
    range: [f64; 4],
    normal_positive: bool,
    corners: [Point; 4],
}

fn projection(s: &Surface, axis: usize) -> Option<ExactAffineChart> {
    let mut base = s.clone();
    for p in base.control_points.iter_mut().flatten() {
        p[axis] = 0.;
    }
    ExactAffineChart::new(&base)
}

fn representable(q: &Q) -> Option<f64> {
    let f = q.to_f64()?;
    (Q::from_float(f)? == *q).then_some(f)
}

fn coverage(s: &Surface, bounds: Bounds, axis: usize) -> Option<Cap> {
    let chart = projection(s, axis)?;
    let (normal, _) = chart.scaled_equation()?;
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut uv = BTreeSet::new();
    for x in bounds[i] {
        for y in bounds[j] {
            let mut p = std::array::from_fn(|_| Q::zero());
            p[i] = Q::from_float(x)?;
            p[j] = Q::from_float(y)?;
            let q = chart.project(&p);
            for (t, [a, b]) in q.iter().zip(chart.domain()) {
                if t < a || t > b {
                    return None;
                }
            }
            uv.insert(q);
        }
    }
    // All four corners must be a rectangle in UV, in either axis order.
    let [a, b] = uv.first()?;
    let [c, d] = uv.last()?;
    if uv.len() != 4 || a >= c || b >= d {
        return None;
    }
    let corners = [
        [a.clone(), b.clone()],
        [c.clone(), b.clone()],
        [c.clone(), d.clone()],
        [a.clone(), d.clone()],
    ];
    if !corners.iter().all(|p| uv.contains(p)) {
        return None;
    }
    Some(Cap {
        axis,
        normal_positive: normal[axis] > 0.,
        range: [
            representable(a)?,
            representable(c)?,
            representable(b)?,
            representable(d)?,
        ],
        corners,
    })
}

fn crop(s: &Surface, bounds: Bounds, cap: &Cap, tolerance: f64) -> Result<Surface> {
    let report = restrict(s, cap.range, tolerance * 0.25, 1_000_000)?;
    let result = report.surface;
    let c = coverage(&result, bounds, cap.axis)
        .ok_or_else(|| unsupported("Cropped cap lost exact stock projection"))?;
    if c.range != cap.range || c.normal_positive != cap.normal_positive {
        return Err(unsupported(
            "Cropped cap does not retain its original projection",
        ));
    }
    let [lo, hi] = bounds[cap.axis];
    let gap = exact(tolerance)? + exact(report.deviation_upper)?;
    let lo = exact(lo)? + &gap;
    let hi = exact(hi)? - gap;
    for pole in result.control_points.iter().flatten() {
        let h = exact(pole[cap.axis])?;
        if h <= lo || h >= hi {
            return Err(unsupported(
                "Graph cap lacks strict clearance from the two stock faces",
            ));
        }
    }
    Ok(result)
}

pub(super) fn trim(stock: &Model, sheet: &Model, regions: &[UvRegion]) -> Result<Model> {
    let limits = source_box::Limits {
        operations: 1_000_000,
        body: graph_body::Limits::default().body,
    };
    let bounds = source_box::qualify(stock, &limits)
        .map_err(|_| unsupported("Curved solid trimming needs a qualified stock box"))?
        .bounds();
    let s = &sheet.faces[0].surface;
    let cap = (0..3)
        .find_map(|axis| coverage(s, bounds, axis))
        .ok_or_else(|| unsupported("No complete affine graph projection over the stock box"))?;
    if !covered_by_sheet(&cap.corners, regions)? {
        return Err(unsupported(
            "The finite graph sheet leaves an uncovered part of the cap",
        ));
    }
    let tolerance = stock.tolerance_mm.max(sheet.tolerance_mm);
    let roof = crop(s, bounds, &cap, tolerance)?;
    let reversed = sheet.shells[0].faces[0].reversed;
    let base = bounds[cap.axis][usize::from(reversed == cap.normal_positive)];
    let mut result = graph_body::column_at_coordinate(roof, cap.axis, base, reversed, tolerance)?;
    result.inherit_topology_ids(&[stock, sheet]);
    result.validate()?;
    result.validate_continuous(100_000)?;
    Ok(result)
}
