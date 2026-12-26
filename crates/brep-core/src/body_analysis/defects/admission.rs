//! Safety checks before following references in a damaged solid. Incidence,
//! orientation, collapsed edges and geometric agreement are *outputs* of the
//! defect scan, so ordinary solid validation would discard useful evidence.
use super::{DEFECT_CLASSIFY_INVALID, Model};
use crate::{MAX_COEDGES, MAX_MODEL_ENTITIES, MAX_MODEL_FACES};
use nurbs_core::{Error, Result};

fn require(ok: bool, reason: &'static str) -> Result<()> {
    if !ok {
        return Err(Error::new(DEFECT_CLASSIFY_INVALID, reason));
    }
    Ok(())
}

fn add_uses(total: &mut usize, n: usize) -> Result<()> {
    *total = total.saturating_add(n);
    require(
        *total <= MAX_COEDGES,
        "Too many expanded boundary uses in the defect scan",
    )
}

pub(super) fn check(model: &Model) -> Result<()> {
    let count = model.vertices.len()
        + model.edges.len()
        + model.loops.len()
        + model.faces.len()
        + model.shells.len()
        + model.bodies.len();
    require(
        count <= MAX_MODEL_ENTITIES && model.faces.len() <= MAX_MODEL_FACES,
        "Defect scan entity limit exceeded",
    )?;
    model.validate_ids_and_tolerances(count)?;
    for v in &model.vertices {
        require(
            v.point.iter().all(|x| x.is_finite() && x.abs() <= 1e6),
            "Invalid diagnostic vertex",
        )?;
    }
    for edge in &model.edges {
        require(
            edge.vertices.iter().all(|&v| v < model.vertices.len()),
            "Unknown diagnostic edge vertex",
        )?;
        edge.curve.validate()?;
        require(
            edge.curve.control_points[0].len() == 3,
            "Expected a 3D edge curve",
        )?;
    }
    let mut coedges = 0;
    for wire in &model.loops {
        add_uses(&mut coedges, wire.coedges.len())?;
        for item in &wire.coedges {
            require(item.edge < model.edges.len(), "Unknown diagnostic coedge")?;
            item.pcurve.validate()?;
            require(
                item.pcurve.control_points[0].len() == 2,
                "Expected a 2D diagnostic pcurve",
            )?;
        }
    }
    // Repeated valid references can still multiply work at both levels.
    let mut face_work = Vec::with_capacity(model.faces.len());
    let mut face_total = 0;
    for face in &model.faces {
        face.surface.validate()?;
        let mut uses = 0;
        for &w in std::iter::once(&face.outer).chain(&face.holes) {
            let wire = model
                .loops
                .get(w)
                .ok_or_else(|| Error::new(DEFECT_CLASSIFY_INVALID, "Unknown diagnostic loop"))?;
            add_uses(&mut uses, wire.coedges.len().max(1))?;
        }
        add_uses(&mut face_total, uses)?;
        face_work.push(uses);
    }
    let mut shell_total = 0;
    for item in model.shells.iter().flat_map(|s| &s.faces) {
        require(item.face < face_work.len(), "Unknown diagnostic face")?;
        add_uses(&mut shell_total, face_work[item.face])?;
    }
    let mut body_total = 0;
    for body in &model.bodies {
        add_uses(&mut body_total, body.inner_shells.len() + 1)?;
        require(
            std::iter::once(&body.outer_shell)
                .chain(&body.inner_shells)
                .all(|&s| s < model.shells.len()),
            "Unknown diagnostic shell",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defects::{DefectBudget, classify_defects};
    #[test]
    fn broken_references_and_definitions_are_errors_before_audit() {
        let corruptions: &[fn(&mut Model)] = &[
            |m| m.edges[0].vertices[0] = 999,
            |m| m.loops[0].coedges[0].edge = 999,
            |m| m.faces[0].outer = 999,
            |m| m.faces[0].holes.push(999),
            |m| m.shells[0].faces[0].face = 999,
            |m| m.bodies[0].outer_shell = 999,
            |m| m.1.vertices.clear(),
            |m| m.edges[0].curve.knots.clear(),
            |m| m.loops[0].coedges[0].pcurve.control_points.clear(),
            |m| m.faces[0].surface.weights.clear(),
            |m| m.faces[0].holes = vec![0; MAX_COEDGES / 4],
        ];
        for corrupt in corruptions {
            let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
            corrupt(&mut model);
            assert!(classify_defects(&model, DefectBudget::default()).is_err());
        }
    }
}
