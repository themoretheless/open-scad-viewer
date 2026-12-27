//! A diagnostic window covers just the stated correspondence. For a material
//! boundary we must also check the complete use, without dropping independent
//! UV clocks carried by other edges of the same face.
use super::{Report, Status, check_use, periodic_lifts};
use crate::{Model, Result};
use brep_topology::CoedgeTrim;
use nurbs_core::numerics::progress::Stage;

pub(crate) fn has_windows(model: &Model) -> bool {
    model.loops.iter().flat_map(|wire| &wire.coedges).any(|c| {
        c.trim()
            .is_some_and(|trim| trim.curve_parameter != model.edges[c.edge].curve.domain())
    })
}

/// The caller admitted the topology and inspected the declared clocks first.
/// Inspect only missing whole-edge relations, sharing the caller's budget.
pub(crate) fn cover_windows(model: &Model, mut report: Report, max_cells: usize) -> Result<Report> {
    let mut stage = Stage::new("boundary check", report.uses.len());
    for entry in &mut report.uses {
        stage.step()?;
        let c = &model.loops[entry.wire].coedges[entry.coedge];
        if entry.status != Status::WithinTolerance
            || !c
                .trim()
                .is_some_and(|t| t.curve_parameter != model.edges[c.edge].curve.domain())
        {
            continue;
        }
        if report.cells == max_cells {
            entry.status = Status::Unresolved;
            entry.witness = None;
            entry.witness_distance = None;
        } else {
            let (status, cells, t, error) = check_use(
                model,
                &model.faces[entry.face],
                c,
                None,
                (max_cells - report.cells).min(100_000),
            )?;
            report.cells += cells;
            entry.status = status;
            entry.witness = t;
            entry.witness_distance = error;
        }
        report.complete &= entry.status == Status::WithinTolerance;
    }
    Ok(report)
}

/// For an isolated copy of a dirty region only. Preserve the caller's exact
/// topology and both directions of its original diagnostic clocks. Compute
/// lifts afresh at the material endpoints, which can be on different sheets.
pub(crate) fn use_material_contours(region: &mut Model, max_cells: usize) -> Result<()> {
    if !has_windows(region) {
        return Ok(());
    }
    region.validate_continuous(max_cells)?;
    let data = &mut region.0;
    for face in &data.faces {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for c in &mut data.loops[wire].coedges {
                let curve_parameter = data.edges[c.edge].curve.domain();
                if c.trim()
                    .is_some_and(|t| t.curve_parameter != curve_parameter)
                {
                    let pcurve_parameter = c.pcurve.domain();
                    *c = c.clone().with_trim(CoedgeTrim {
                        curve_parameter,
                        pcurve_parameter,
                        periodic_lift: periodic_lifts(&face.surface, &c.pcurve, pcurve_parameter)?,
                    })?;
                }
            }
        }
    }
    Ok(())
}
