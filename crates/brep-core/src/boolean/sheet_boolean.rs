//! Explicit retained sheet operations. No sheet is promoted to a solid.
//!
//! Same-carrier sheet/sheet operations reuse the certified UV arrangement.
//! Split one injective sheet with linear UV boundaries, including holes,
//! by a convex planar solid. Every active half-space needs a verified
//! affine pullback or an isolated tensor partition. The actual carrier and its orientation are retained.
mod coplanar;
mod footprint;
mod graph_trim;
mod solid_trim;
use crate::boolean::operations::{Plane, convex_planes};
use crate::retained_uv_boolean::{boolean_same_surface_uv_retained, build_uv_region_sheet};
use crate::same_surface_uv_boolean::{SameSurfaceUvLimits, UvBooleanOperation, UvRegion};
use crate::{Model, Result, TopologyLineageRecord};
use nurbs_core::{Error, curve::Curve, surface::Surface};
pub(crate) use solid_trim::trim as trim_solid_by_sheet;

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

fn finish(model: &mut Model, sheet: &Model, solid: &Model, counts: &[usize]) -> Result<()> {
    model.inherit_topology_ids(&[sheet, solid]);
    let mut first = 0;
    for (face, &n) in counts.iter().enumerate() {
        if n == 0 {
            continue;
        }
        model.1.lineage.push(TopologyLineageRecord {
            operation: if n == 1 { "persist" } else { "split" }.into(),
            entity_kind: "face".into(),
            parents: vec![sheet.1.faces[face]],
            children: model.1.faces[first..first + n].to_vec(),
        });
        first += n;
    }
    model.refresh_change_set(&[sheet, solid]);
    model.validate()?;
    model.validate_continuous(100_000)?;
    Ok(())
}

/// Both results come from the same UV arrangement. Match the actual retained
/// parameter segments, independent of edge sense. Nearby physical endpoints
/// do not establish identity of distinct edges on a curved sheet.
fn common_curves(inside: &Model, outside: &Model) -> Vec<Curve> {
    use std::collections::BTreeMap;
    let segments = |m: &Model| {
        let mut ids = BTreeMap::new();
        for c in m.loops.iter().flat_map(|l| &l.coedges) {
            let key = |p: &[f64]| [p[0], p[1]].map(|v| if v == 0. { 0 } else { v.to_bits() });
            let uv = &c.pcurve.control_points;
            let (a, b) = (key(&uv[0]), key(&uv[1]));
            ids.insert((a.min(b), a.max(b)), c.edge);
        }
        ids
    };
    let other = segments(outside);
    segments(inside)
        .into_iter()
        .filter(|(key, _)| other.contains_key(key))
        .map(|(_, id)| inside.edges[id].curve.clone())
        .collect()
}

fn sheet_regions(sheet: &Model) -> Result<Vec<UvRegion>> {
    use crate::boolean_robustness::{BooleanOperandKind, classify_boolean_operand};
    if sheet.faces.is_empty()
        || sheet.shells.iter().any(|shell| shell.faces.is_empty())
        || classify_boolean_operand(sheet)? != BooleanOperandKind::Sheet
    {
        return Err(unsupported("Expected one open sheet on a common chart"));
    }
    sheet.validate_structural()?;
    let s = &sheet.faces[0].surface;
    let uses = sheet
        .shells
        .iter()
        .flat_map(|shell| &shell.faces)
        .collect::<Vec<_>>();
    if uses.len() != sheet.faces.len()
        || sheet.faces.iter().any(|f| f.surface != *s)
        || uses.iter().any(|u| u.reversed != uses[0].reversed)
        || uses
            .iter()
            .map(|u| u.face)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != sheet.faces.len()
    {
        return Err(unsupported(
            "Every sheet face must use the same oriented carrier exactly once",
        ));
    }
    if sheet.faces.len() > 128 || sheet.edges.len() > SameSurfaceUvLimits::default().max_segments {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "The sheet exceeds the face or edge budget",
        ));
    }
    if s.periodic_u
        || s.periodic_v
        || sheet
            .loops
            .iter()
            .flat_map(|l| &l.coedges)
            .any(|c| c.trim().is_some())
    {
        return Err(unsupported(
            "Sheet splitting requires full coedge uses on one nonperiodic chart",
        ));
    }
    sheet
        .validate_continuous(100_000)
        .map_err(|error| match error.code {
            "BREP_GEOMETRY_MISMATCH" | "BREP_GEOMETRY_UNRESOLVED" => {
                unsupported("Unproved sheet boundary correspondence")
            }
            _ => error,
        })?;
    if !nurbs_core::surface_injectivity::certify_chart(s, 100_000)?.proven {
        return Err(unsupported(
            "Sheet parameterization is not proven injective",
        ));
    }
    let mut regions = Vec::with_capacity(sheet.faces.len());
    for face in &sheet.faces {
        regions.extend(crate::same_surface_uv_boolean::face_regions(sheet, face)?);
    }
    Ok(regions)
}

// sheet_regions established a one-to-one chart and linear two-pole UV
// trims. Require the stored ends to agree exactly before using each
// traversal start as a polygon vertex. Preserve every hole in the cut.
fn ruled_slice(
    sheet: &Model,
    solid: &Model,
    regions: &[UvRegion],
    trim_solid: bool,
) -> Result<Option<crate::ruled::Slice>> {
    if sheet.faces.len() != 1
        || regions.len() != 1
        || solid.faces.len() % 6 != 0
        || solid.bodies.is_empty()
        || sheet.tolerance_mm > solid.tolerance_mm
        || !sheet.1.local_tolerances_mm.is_empty()
    {
        return Ok(None);
    }
    let face = &sheet.faces[0];
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let edges = &sheet.loops[wire].coedges;
        for (a, b) in edges.iter().zip(edges.iter().cycle().skip(1)) {
            if a.pcurve.control_points[1] != b.pcurve.control_points[0] {
                return Ok(None);
            }
        }
    }
    let s = &face.surface;
    let (a, b) = (s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]);
    let (c, d) = (s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]);
    let corners = [[a, c], [b, c], [b, d], [a, d]];
    let r = &regions[0];
    let whole = r.holes.is_empty()
        && r.outer.len() == 4
        && (0..4).any(|offset| {
            r.outer
                .iter()
                .enumerate()
                .all(|(i, p)| *p == corners[(offset + i) % 4])
        });
    match crate::ruled::slice_retained(solid, s, (!whole).then_some((r, trim_solid)), 250000) {
        Ok(slice) => Ok(Some(slice)),
        Err(e) if e.code == "BREP_SHEET_BOOLEAN_UNSUPPORTED" => Err(e),
        Err(_) => Ok(None),
    }
}

pub fn split_sheet_by_solid(sheet: &Model, solid: &Model) -> Result<SheetSolidSplit> {
    use crate::same_surface_uv_boolean::boolean_uv_regions;
    let regions = sheet_regions(sheet)?;
    if let Some(mut slice) = ruled_slice(sheet, solid, &regions, false)? {
        let reversed = sheet.shells[0].faces[0].reversed;
        for m in [&mut slice.inside, &mut slice.outside] {
            if m.is_empty() {
                continue;
            }
            for f in m.shells.iter_mut().flat_map(|s| &mut s.faces) {
                f.reversed = reversed;
            }
            let count = m.faces.len();
            finish(m, sheet, solid, &[count])?;
        }
        return Ok(SheetSolidSplit {
            inside: slice.inside,
            outside: slice.outside,
            curves: slice.curves,
        });
    }
    let planes = convex_planes(solid)?;
    let tolerance = sheet.tolerance_mm.max(solid.tolerance_mm);
    let surface = &sheet.faces[0].surface;
    let mask = footprint::footprint(surface, &planes, tolerance)?;
    let limits = SameSurfaceUvLimits::default();
    let reversed = sheet.shells[0].faces[0].reversed;
    let build = |operation| -> Result<Model> {
        let mut selected = Vec::new();
        let mut counts = Vec::with_capacity(regions.len());
        let mut remaining = limits.max_segments;
        for region in &regions {
            let part = boolean_uv_regions(
                std::slice::from_ref(region),
                &mask,
                operation,
                SameSurfaceUvLimits {
                    max_work: limits.max_work / regions.len() as u64,
                    ..limits
                },
            )?;
            for face in &part {
                for wire in std::iter::once(&face.outer).chain(&face.holes) {
                    remaining = remaining.checked_sub(wire.len()).ok_or_else(|| {
                        Error::new(
                            "BREP_RESOURCE_LIMIT",
                            "Sheet split exceeds the segment budget",
                        )
                    })?;
                }
            }
            counts.push(part.len());
            selected.extend(part);
        }
        let mut model = build_uv_region_sheet(surface, &selected, reversed, tolerance, limits)?;
        finish(&mut model, sheet, solid, &counts)?;
        Ok(model)
    };
    let inside = build(UvBooleanOperation::Intersection)?;
    let outside = build(UvBooleanOperation::Difference)?;
    let curves = common_curves(&inside, &outside);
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
    let (Some(first), Some(second)) = (a.faces.first(), b.faces.first()) else {
        return Err(unsupported("Expected nonempty sheet operands"));
    };
    let identical = first.surface == second.surface;
    let equivalence = if identical {
        None
    } else {
        crate::boolean_robustness::certify_nurbs_uv_equivalence(&first.surface, &second.surface)
    };
    if a.faces.len() == 1 && b.faces.len() == 1 && (identical || equivalence.is_some()) {
        return Ok(
            boolean_same_surface_uv_retained(a, 0, b, 0, equivalence, operation)?.into_model(),
        );
    }
    coplanar::combine(a, b, operation, equivalence)
}
