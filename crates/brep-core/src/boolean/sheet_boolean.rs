//! Explicit retained sheet operations. No sheet is promoted to a solid.
//!
//! Same-carrier sheet/sheet operations reuse the certified UV arrangement.
//! Sheet/solid clipping currently admits one convex, hole-free affine planar
//! sheet and one convex planar solid. Everything else fails with a typed error.
use crate::boolean::operations::{Plane, convex_planes};
use crate::retained_uv_boolean::{boolean_same_surface_uv_retained, build_uv_region_sheet};
use crate::same_surface_uv_boolean::{SameSurfaceUvLimits, UvBooleanOperation, UvRegion};
use crate::{Model, Result, TopologyLineageRecord};
use nurbs_core::{Error, curve::Curve, surface::Surface};

#[derive(Clone, Debug, PartialEq)]
pub struct SheetSolidSplit {
    pub inside: Model,
    pub outside: Model,
    /// Certified common retained boundary curves, once per geometric segment.
    pub curves: Vec<Curve>,
}

fn unsupported(message: impl Into<String>) -> Error {
    Error::new("BREP_SHEET_BOOLEAN_UNSUPPORTED", message)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: [f64; 3], s: f64) -> [f64; 3] {
    a.map(|v| v * s)
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn polygon(model: &Model) -> Result<Vec<[f64; 3]>> {
    if model.shells.len() != 1 || model.faces.len() != 1 || model.shells[0].faces.len() != 1 {
        return Err(unsupported(
            "Sheet/solid clipping admits one single-face open sheet",
        ));
    }
    let face = &model.faces[0];
    if !face.holes.is_empty() {
        return Err(unsupported(
            "Sheet/solid clipping with holes requires a nested-loop arrangement",
        ));
    }
    if face.surface.periodic_u || face.surface.periodic_v {
        return Err(unsupported("Periodic sheet/solid clipping is not admitted"));
    }
    let tolerance = model.tolerance_mm * 8.;
    let mut out = Vec::new();
    for coedge in &model.loops[face.outer].coedges {
        let edge = &model.edges[coedge.edge];
        let a = model.vertices[edge.vertices[0]].point;
        let b = model.vertices[edge.vertices[1]].point;
        let direction = sub(b, a);
        let length_squared = dot(direction, direction);
        let straight_hull = !edge.degenerate
            && length_squared > tolerance * tolerance
            && edge.curve.control_points.first().is_some_and(|p| {
                <[f64; 3]>::try_from(p.as_slice()).is_ok_and(|p| distance(p, a) <= tolerance)
            })
            && edge.curve.control_points.last().is_some_and(|p| {
                <[f64; 3]>::try_from(p.as_slice()).is_ok_and(|p| distance(p, b) <= tolerance)
            })
            && edge.curve.control_points.iter().all(|p| {
                <[f64; 3]>::try_from(p.as_slice()).is_ok_and(|p| {
                    let relative = sub(p, a);
                    let cross = [
                        relative[1] * direction[2] - relative[2] * direction[1],
                        relative[2] * direction[0] - relative[0] * direction[2],
                        relative[0] * direction[1] - relative[1] * direction[0],
                    ];
                    let along = dot(relative, direction) / length_squared;
                    dot(cross, cross).sqrt() <= tolerance * length_squared.sqrt()
                        && along >= -tolerance
                        && along <= 1. + tolerance
                })
            });
        // Positive-weight NURBS curves lie in their control hull. Collinear
        // poles bounded by the authored vertices therefore certify a straight
        // edge even when exact UV composition retained a higher basis degree.
        if !straight_hull {
            return Err(unsupported(
                "Sheet/solid clipping needs straight sheet boundary edges",
            ));
        }
        out.push(model.vertices[edge.vertices[usize::from(coedge.reversed)]].point);
    }
    if out.len() < 3 {
        return Err(unsupported("Sheet boundary has fewer than three vertices"));
    }
    Ok(out)
}

fn clean(mut polygon: Vec<[f64; 3]>, tolerance: f64) -> Vec<[f64; 3]> {
    polygon.dedup_by(|a, b| distance(*a, *b) <= tolerance);
    if polygon.len() > 1 && distance(polygon[0], *polygon.last().unwrap()) <= tolerance {
        polygon.pop();
    }
    if polygon.len() < 3 {
        return vec![];
    }
    let origin = polygon[0];
    let area = (1..polygon.len() - 1).fold([0.; 3], |sum, i| {
        let a = sub(polygon[i], origin);
        let b = sub(polygon[i + 1], origin);
        add(
            sum,
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ],
        )
    });
    if dot(area, area).sqrt() <= tolerance * tolerance {
        vec![]
    } else {
        polygon
    }
}

fn clip(input: &[[f64; 3]], plane: Plane, tolerance: f64) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    for i in 0..input.len() {
        let a = input[i];
        let b = input[(i + 1) % input.len()];
        let snap = |d: f64| if d.abs() <= tolerance { 0. } else { d };
        let da = snap(dot(plane.normal, a) - plane.offset);
        let db = snap(dot(plane.normal, b) - plane.offset);
        (if da <= 0. { &mut inside } else { &mut outside }).push(a);
        if (da < 0.) != (db < 0.) {
            let p = add(a, mul(sub(b, a), da / (da - db)));
            inside.push(p);
            outside.push(p);
        }
    }
    (clean(inside, tolerance), clean(outside, tolerance))
}

fn world_to_uv(surface: &Surface, polygon: &[[f64; 3]], tolerance: f64) -> Result<Vec<[f64; 2]>> {
    if surface.degree_u != 1
        || surface.degree_v != 1
        || surface.control_points.len() != 2
        || surface.control_points.iter().any(|row| row.len() != 2)
        || surface
            .weights
            .iter()
            .flatten()
            .any(|w| *w != surface.weights[0][0])
    {
        return Err(unsupported(
            "Sheet/solid clipping needs an affine non-rational bilinear carrier",
        ));
    }
    let p00 = <[f64; 3]>::try_from(surface.control_points[0][0].as_slice()).unwrap();
    let p10 = <[f64; 3]>::try_from(surface.control_points[1][0].as_slice()).unwrap();
    let p01 = <[f64; 3]>::try_from(surface.control_points[0][1].as_slice()).unwrap();
    let p11 = <[f64; 3]>::try_from(surface.control_points[1][1].as_slice()).unwrap();
    let u = sub(p10, p00);
    let v = sub(p01, p00);
    if distance(add(p00, add(u, v)), p11) > tolerance * 8. {
        return Err(unsupported(
            "Non-affine bilinear sheet/solid clipping is not admitted",
        ));
    }
    let domains = crate::boolean_robustness::surface_uv_domains(surface);
    let matrix = [[dot(u, u), dot(u, v)], [dot(u, v), dot(v, v)]];
    let determinant = matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0];
    if !determinant.is_finite() || determinant <= tolerance * tolerance {
        return Err(unsupported("Sheet carrier has a singular affine metric"));
    }
    let mut out = Vec::new();
    for &point in polygon {
        let d = sub(point, p00);
        let rhs = [dot(d, u), dot(d, v)];
        let a = (rhs[0] * matrix[1][1] - rhs[1] * matrix[0][1]) / determinant;
        let b = (rhs[1] * matrix[0][0] - rhs[0] * matrix[0][1]) / determinant;
        let reconstructed = add(p00, add(mul(u, a), mul(v, b)));
        if distance(point, reconstructed) > tolerance * 8. {
            return Err(unsupported("Clipped point left the certified affine sheet"));
        }
        out.push([
            domains[0][0] + a * (domains[0][1] - domains[0][0]),
            domains[1][0] + b * (domains[1][1] - domains[1][0]),
        ]);
    }
    let area = out
        .iter()
        .zip(out.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>();
    if area < 0. {
        out.reverse();
    }
    Ok(out)
}

fn normalize_fragment_edges(
    polygons: Vec<Vec<[f64; 3]>>,
    split_points: &[[f64; 3]],
    tolerance: f64,
) -> Vec<Vec<[f64; 3]>> {
    polygons
        .into_iter()
        .map(|polygon| {
            let mut normalized = Vec::new();
            for i in 0..polygon.len() {
                let a = polygon[i];
                let b = polygon[(i + 1) % polygon.len()];
                normalized.push(a);
                let direction = sub(b, a);
                let length_squared = dot(direction, direction);
                if length_squared <= tolerance * tolerance {
                    continue;
                }
                let mut splits = split_points
                    .iter()
                    .copied()
                    .filter_map(|point| {
                        let t = dot(sub(point, a), direction) / length_squared;
                        let projected = add(a, mul(direction, t));
                        (t > 0.
                            && t < 1.
                            && distance(point, a) > tolerance
                            && distance(point, b) > tolerance
                            && distance(point, projected) <= tolerance)
                            .then_some((t, point))
                    })
                    .collect::<Vec<_>>();
                splits.sort_by(|left, right| left.0.total_cmp(&right.0));
                for (_, point) in splits {
                    if normalized
                        .last()
                        .is_none_or(|&last| distance(last, point) > tolerance)
                    {
                        normalized.push(point);
                    }
                }
            }
            normalized
        })
        .collect()
}

fn finish(model: &mut Model, sheet: &Model, solid: &Model) -> Result<()> {
    model.inherit_topology_ids(&[sheet, solid]);
    if !model.faces.is_empty() {
        model.1.lineage.push(TopologyLineageRecord {
            operation: if model.faces.len() == 1 {
                "persist"
            } else {
                "split"
            }
            .into(),
            entity_kind: "face".into(),
            parents: vec![sheet.1.faces[0]],
            children: model.1.faces.clone(),
        });
        model.refresh_change_set(&[sheet, solid]);
    }
    model.validate()?;
    model.validate_continuous(100_000)?;
    Ok(())
}

/// Intersection curves are actual shared boundary edges of the two retained
/// sheet parts, not an approximate surface/surface intersection polyline.
fn common_curves(inside: &Model, outside: &Model, tolerance: f64) -> Vec<Curve> {
    let mut curves = Vec::<Curve>::new();
    for edge in &inside.edges {
        let a = inside.vertices[edge.vertices[0]].point;
        let b = inside.vertices[edge.vertices[1]].point;
        let shared = outside.edges.iter().any(|other| {
            let c = outside.vertices[other.vertices[0]].point;
            let d = outside.vertices[other.vertices[1]].point;
            (distance(a, c) <= tolerance && distance(b, d) <= tolerance)
                || (distance(a, d) <= tolerance && distance(b, c) <= tolerance)
        });
        if shared && !curves.iter().any(|old| *old == edge.curve) {
            curves.push(edge.curve.clone());
        }
    }
    curves.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    curves
}

fn preflight_affine_carrier(sheet: &Model) -> Result<()> {
    let face = sheet
        .faces
        .first()
        .filter(|_| sheet.faces.len() == 1)
        .ok_or_else(|| unsupported("Sheet/solid clipping admits one single-face open sheet"))?;
    let surface = &face.surface;
    if surface.degree_u != 1 || surface.degree_v != 1 {
        return Err(unsupported(
            "Sheet/solid clipping needs an affine non-rational bilinear carrier",
        ));
    }
    let pole = |i: usize, j: usize| -> Result<[f64; 3]> {
        surface
            .control_points
            .get(i)
            .and_then(|row| row.get(j))
            .and_then(|p| <[f64; 3]>::try_from(p.as_slice()).ok())
            .ok_or_else(|| {
                unsupported("Affine sheet carrier needs a complete 2-by-2 3D control net")
            })
    };
    let p00 = pole(0, 0)?;
    let p10 = pole(1, 0)?;
    let p01 = pole(0, 1)?;
    let p11 = pole(1, 1)?;
    if surface.control_points.len() != 2
        || surface.control_points.iter().any(|row| row.len() != 2)
        || surface
            .weights
            .first()
            .and_then(|row| row.first())
            .is_none_or(|first| {
                surface
                    .weights
                    .iter()
                    .flatten()
                    .any(|weight| weight != first)
            })
    {
        return Err(unsupported(
            "Sheet/solid clipping needs an affine non-rational bilinear carrier",
        ));
    }
    if distance(add(p00, add(sub(p10, p00), sub(p01, p00))), p11) > sheet.tolerance_mm.max(0.) * 64.
    {
        return Err(unsupported(
            "Non-affine bilinear sheet/solid clipping is not admitted",
        ));
    }
    Ok(())
}

pub fn split_sheet_by_solid(sheet: &Model, solid: &Model) -> Result<SheetSolidSplit> {
    // Diagnose an explicitly unsupported carrier before generic model
    // validation can mask that distinction with a pole/incidence complaint.
    preflight_affine_carrier(sheet)?;
    sheet.validate()?;
    solid.validate()?;
    let input = polygon(sheet)?;
    let planes = convex_planes(solid)?;
    let tolerance = sheet.tolerance_mm.max(solid.tolerance_mm) * 8.;
    let mut remaining = input;
    let mut outside = Vec::new();
    for &plane in &planes {
        let (inside, exterior) = clip(&remaining, plane, tolerance);
        if !exterior.is_empty() {
            outside.push(exterior);
        }
        remaining = inside;
        if remaining.is_empty() {
            break;
        }
        if outside.len() > SameSurfaceUvLimits::default().max_segments {
            return Err(Error::new(
                "BREP_RESOURCE_LIMIT",
                "Sheet/solid fragment budget exhausted",
            ));
        }
    }
    let inside_polygons = if remaining.is_empty() {
        vec![]
    } else {
        vec![remaining]
    };
    // Sequential half-space clipping otherwise leaves T-junctions between
    // fragments. Split every edge at every retained fragment vertex so all
    // shared boundary segments have identical endpoint evidence.
    let split_points = inside_polygons
        .iter()
        .chain(&outside)
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    let inside_polygons = normalize_fragment_edges(inside_polygons, &split_points, tolerance);
    let outside = normalize_fragment_edges(outside, &split_points, tolerance);
    let to_regions = |polygons: Vec<Vec<[f64; 3]>>| -> Result<Vec<UvRegion>> {
        polygons
            .into_iter()
            .map(|polygon| {
                Ok(UvRegion {
                    outer: world_to_uv(&sheet.faces[0].surface, &polygon, tolerance)?,
                    holes: vec![],
                })
            })
            .collect()
    };
    let reversed = sheet.shells[0].faces[0].reversed;
    let mut inside = build_uv_region_sheet(
        &sheet.faces[0].surface,
        &to_regions(inside_polygons)?,
        reversed,
        tolerance,
        SameSurfaceUvLimits::default(),
    )?;
    let mut outside = build_uv_region_sheet(
        &sheet.faces[0].surface,
        &to_regions(outside)?,
        reversed,
        tolerance,
        SameSurfaceUvLimits::default(),
    )?;
    finish(&mut inside, sheet, solid)?;
    finish(&mut outside, sheet, solid)?;
    let curves = common_curves(&inside, &outside, tolerance);
    Ok(SheetSolidSplit {
        inside,
        outside,
        curves,
    })
}

pub(crate) fn same_carrier_sheets(
    a: &Model,
    b: &Model,
    operation: UvBooleanOperation,
) -> Result<Model> {
    if a.faces.len() != 1 || b.faces.len() != 1 {
        return Err(unsupported(
            "Same-carrier sheet Boolean currently admits one face per operand",
        ));
    }
    let equivalence = if a.faces[0].surface == b.faces[0].surface {
        None
    } else {
        Some(crate::boolean_robustness::certify_nurbs_uv_equivalence(&a.faces[0].surface, &b.faces[0].surface)
            .ok_or_else(|| unsupported("Transverse sheet/sheet regions and curves need a separate certified SSI arrangement"))?)
    };
    Ok(boolean_same_surface_uv_retained(a, 0, b, 0, equivalence, operation)?.into_model())
}
