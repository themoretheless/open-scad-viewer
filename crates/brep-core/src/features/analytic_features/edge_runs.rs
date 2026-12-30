//! Finish edges of a body of any shape with the general Boolean.
use super::*;
use crate::edge_finish::{Finish, finish_edges};
use crate::solid_audit::audit_measured_solid;
use nurbs_core::numerics::progress::is_cancelled;

/// The chosen edges together with all that go on smoothly from them.
///
/// A refusal keeps the code of the requested feature and names the edges it is about.
pub fn general_edge_finish(
    model: &Model,
    edges: &[usize],
    finish: EdgeFinish,
) -> Result<AuditedFeatureResult> {
    let (code, size, wanted) = match finish {
        EdgeFinish::Round { radius_mm } => (
            "BREP_ANALYTIC_FILLET_REFUSED",
            radius_mm,
            Finish::Round { radius_mm },
        ),
        EdgeFinish::Chamfer { distance_mm } => (
            "BREP_ANALYTIC_CHAMFER_REFUSED",
            distance_mm,
            Finish::Bevel { distance_mm },
        ),
    };
    finished(model, edges, wanted, (code, size))
}

/// A round of one straight edge or arc whose radius changes from its first vertex to its
/// second, on a body of any shape.
pub fn tapered_edge_round(
    model: &Model,
    edge: usize,
    [from_mm, to_mm]: [f64; 2],
) -> Result<AuditedFeatureResult> {
    finished(
        model,
        &[edge],
        Finish::Taper { from_mm, to_mm },
        ("BREP_VARIABLE_RADIUS_FILLET_REFUSED", from_mm.max(to_mm)),
    )
}

/// Faces that come to both neighbours with their curvature, for edges with all that go on
/// smoothly from them. Two different sizes take one edge, from its first vertex to its
/// second.
pub fn smooth_edge_finish(
    model: &Model,
    edges: &[usize],
    [from_mm, to_mm]: [f64; 2],
) -> Result<AuditedFeatureResult> {
    finished(
        model,
        edges,
        Finish::Smooth { from_mm, to_mm },
        ("BREP_ANALYTIC_FILLET_REFUSED", from_mm.max(to_mm)),
    )
}

fn finished(
    model: &Model,
    edges: &[usize],
    wanted: Finish,
    (code, size): (&'static str, f64),
) -> Result<AuditedFeatureResult> {
    // The Boolean limits the pairs of faces it compares itself.
    audit_measured_solid(model)?;
    let done = finish_edges(model, edges, wanted).map_err(|error| {
        // A stop or a limit says nothing about the edges.
        if is_cancelled(&error) || error.code.ends_with("RESOURCE_LIMIT") {
            return error;
        }
        let refused = refuse(code, &error.message);
        crate::refusal::restate_edges(&error, refused, Some)
    })?;
    let audit = audit_measured_solid(&done.model)?;
    certify_audited_blend(
        done.model,
        audit,
        GENERAL_EDGE_FINISH_CAPABILITY,
        vec![
            "smooth_chains_are_finished_whole",
            "exact_tool_and_general_boolean",
            "contact_lines_stay_on_their_faces",
            "audited_closed_shell",
        ],
        size,
        code,
    )
}
