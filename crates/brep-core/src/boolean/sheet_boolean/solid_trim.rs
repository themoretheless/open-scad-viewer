//! An oriented finite planar sheet may cut a closed convex body only when
//! all of the cap is material. Checking the cap's corners alone misses both
//! interior holes and concave notches. Use exact predicates on the original
//! binary64 vertices and pcurves before building the two closed half-bodies.
use super::footprint::exact;
use super::*;
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use nurbs_core::surface_injectivity::ExactAffineChart;
use std::collections::BTreeSet;

type Point = [Q; 2];
type Vector = [Q; 3];

fn vector(p: &[f64]) -> Result<Vector> {
    Ok([exact(p[0])?, exact(p[1])?, exact(p[2])?])
}

fn orient(a: &Point, b: &Point, p: &Point) -> Q {
    (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0])
}

fn chain<'a>(points: impl Iterator<Item = &'a Point>) -> Vec<Point> {
    let mut out = Vec::new();
    for p in points {
        while out.len() >= 2 && !orient(&out[out.len() - 2], &out[out.len() - 1], p).is_positive() {
            out.pop();
        }
        out.push(p.clone());
    }
    out.pop();
    out
}

fn sides(points: &[Point]) -> impl Iterator<Item = (&Point, &Point)> {
    points.iter().zip(points.iter().cycle().skip(1))
}

/// Clip against the *open* hull. A shared boundary or an isolated touch is
/// permissible, whereas an arbitrarily narrow incursion removes material.
fn enters_cap(a: &Point, b: &Point, cap: &[Point]) -> bool {
    let mut lo = Q::zero();
    let mut hi = Q::from_integer(1.into());
    for (p, q) in sides(cap) {
        let x = orient(p, q, a);
        let y = orient(p, q, b);
        if !x.is_positive() && !y.is_positive() {
            return false;
        }
        if !x.is_positive() {
            lo = lo.max(&x / (&x - &y));
        } else if !y.is_positive() {
            hi = hi.min(&x / (&x - &y));
        }
        if lo >= hi {
            return false;
        }
    }
    true
}

/// Without an interior boundary the connected cap has a single membership.
/// The centroid of its vertices is strictly interior for a convex polygon.
fn covered(cap: &[Point], region: &UvRegion) -> Result<bool> {
    let count = region.outer.len() + region.holes.iter().map(Vec::len).sum::<usize>();
    if cap.len().saturating_mul(count) > 131_072 {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Finite sheet coverage budget exhausted",
        ));
    }
    let sample = std::array::from_fn(|i| {
        cap.iter().map(|p| &p[i]).sum::<Q>() / Q::from_integer(cap.len().into())
    });
    for (index, ring) in std::iter::once(&region.outer)
        .chain(&region.holes)
        .enumerate()
    {
        let points = ring
            .iter()
            .map(|p| Ok([exact(p[0])?, exact(p[1])?]))
            .collect::<Result<Vec<_>>>()?;
        let mut inside = false;
        for (a, b) in sides(&points) {
            if enters_cap(a, b, cap) {
                return Ok(false);
            }
            if (a[1] > sample[1]) != (b[1] > sample[1])
                && orient(a, b, &sample).is_positive() == (b[1] > a[1])
            {
                inside = !inside;
            }
        }
        if inside != (index == 0) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn covered_by_sheet(cap: &[Point], regions: &[UvRegion]) -> Result<bool> {
    use crate::same_surface_uv_boolean::{exact_rings, select_regions};
    if let [single] = regions {
        return covered(cap, single);
    }
    let (missing, _) = select_regions(
        [vec![cap.to_vec()], exact_rings(regions)?],
        UvBooleanOperation::Difference,
        SameSurfaceUvLimits::default(),
    )?;
    Ok(missing.is_empty())
}

fn section(chart: &ExactAffineChart, solid: &Model) -> Result<Vec<Point>> {
    let vertices = solid
        .vertices
        .iter()
        .map(|v| vector(&v.point))
        .collect::<Result<Vec<_>>>()?;
    let distances = vertices.iter().map(|p| chart.height(p)).collect::<Vec<_>>();
    if !distances.iter().any(Signed::is_negative) || !distances.iter().any(Signed::is_positive) {
        return Err(unsupported("Finite cutter must cross the solid interior"));
    }
    let mut points = BTreeSet::new();
    for edge in &solid.edges {
        let [i, j] = edge.vertices;
        let (a, b) = (&distances[i], &distances[j]);
        if a.is_zero() {
            points.insert(chart.project(&vertices[i]));
        }
        if b.is_zero() {
            points.insert(chart.project(&vertices[j]));
        }
        if (a.is_negative() && b.is_positive()) || (b.is_negative() && a.is_positive()) {
            let t = a / (a - b);
            let p =
                std::array::from_fn(|k| &vertices[i][k] + (&vertices[j][k] - &vertices[i][k]) * &t);
            points.insert(chart.project(&p));
        }
    }
    let mut hull = chain(points.iter());
    hull.extend(chain(points.iter().rev()));
    if hull.len() < 3 {
        return Err(unsupported("Cutter has no two-dimensional section"));
    }
    Ok(hull)
}

pub(crate) fn trim(solid: &Model, sheet: &Model) -> Result<Model> {
    let regions = sheet_regions(sheet)?;
    if let Some(slice) = ruled_slice(sheet, solid, &regions, true)? {
        let mut result = if sheet.shells[0].faces[0].reversed {
            slice.above
        } else {
            slice.below
        };
        if !result.is_empty() {
            result.inherit_topology_ids(&[solid, sheet]);
            result.validate()?;
            result.validate_continuous(200000)?;
        }
        return Ok(result);
    }
    if solid.edges.len() > 2048 || solid.faces.len() > 64 {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Finite cutter exceeds the planar split budget",
        ));
    }
    if solid
        .edges
        .iter()
        .any(|e| e.curve.degree != 1 || e.curve.control_points.len() != 2)
        || solid
            .loops
            .iter()
            .flat_map(|l| &l.coedges)
            .any(|c| c.trim().is_some())
    {
        return Err(unsupported(
            "Finite cutting needs full straight solid edges",
        ));
    }
    convex_planes(solid)?;
    solid.validate_continuous(100_000)?;
    let Some(chart) = ExactAffineChart::new(&sheet.faces[0].surface) else {
        return super::graph_trim::trim(solid, sheet, &regions);
    };
    let cap = section(&chart, solid)?;
    if !covered_by_sheet(&cap, &regions)? {
        return Err(unsupported(
            "The finite sheet does not cover the entire solid section",
        ));
    }
    let (normal, offset) = chart
        .scaled_equation()
        .ok_or_else(|| unsupported("Unrepresentable cutter equation"))?;
    let sense = if sheet.shells[0].faces[0].reversed {
        -1.
    } else {
        1.
    };
    let [mut retained, _] =
        crate::operations::split_planar(solid, normal.map(|x| x * sense), offset * sense)?;
    retained.inherit_topology_ids(&[solid, sheet]);
    retained.validate()?;
    retained.validate_continuous(100_000)?;
    Ok(retained)
}
