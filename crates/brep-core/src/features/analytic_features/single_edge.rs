//! Select an exact constructor by the source edge and its actual supports.
//! The legacy single-corner operations have a deliberately smaller contract.
//! Their successful results must stay byte-stable for existing journals.
use super::*;
use crate::feature_ops::edge_transition as local;

#[derive(Debug, Clone, Copy)]
pub enum EdgeFinish {
    Round { radius_mm: f64 },
    Chamfer { distance_mm: f64 },
}

impl EdgeFinish {
    fn size(self) -> f64 {
        match self {
            Self::Round { radius_mm } => radius_mm,
            Self::Chamfer { distance_mm } => distance_mm,
        }
    }

    fn legacy(self, m: &Model, i: usize) -> Result<(Model, FeatureCertificate)> {
        match self {
            Self::Round { radius_mm } => analytic_fillet(m, i, radius_mm),
            Self::Chamfer { distance_mm } => analytic_chamfer(m, i, distance_mm),
        }
    }

    fn planar(self, m: &Model, i: usize) -> Result<AuditedFeatureResult> {
        match self {
            Self::Round { radius_mm } => match exact_simple_prism_fillet(m, &[i], radius_mm) {
                Ok(out) => Ok(out),
                Err(primary) => exact_layered_prism_fillet(m, &[i], radius_mm).map_err(|_| primary),
            },
            Self::Chamfer { distance_mm } => exact_convex_chamfer(m, &[i], distance_mm),
        }
    }

    fn retained(self, m: &Model, i: usize, circular: bool) -> Result<(Model, FeatureCertificate)> {
        let limits = local::Limits::default();
        let (next, capability) = match (self, circular) {
            (Self::Round { radius_mm: r }, false) => (
                local::round_straight_edge(m, i, r, limits)?.into_model(),
                "retained-straight-edge-round/1",
            ),
            (Self::Round { radius_mm: r }, true) => (
                local::round_circular_edge(m, i, r, limits)?.into_model(),
                "retained-circular-edge-round/1",
            ),
            (Self::Chamfer { distance_mm: d }, false) => (
                local::chamfer_straight_edge(m, i, [d; 2], limits)?.into_model(),
                "retained-straight-edge-chamfer/1",
            ),
            (Self::Chamfer { distance_mm: d }, true) => (
                local::chamfer_circular_edge(m, i, [d; 2], limits)?.into_model(),
                "retained-circular-edge-chamfer/1",
            ),
        };
        Ok((
            next,
            FeatureCertificate {
                capability,
                complete: true,
                notes: vec![
                    "original_supports_and_end_faces",
                    "bounded_contact_and_size_laws",
                    "audited_closed_shell",
                ],
            },
        ))
    }
}

/// Finish one selected edge. Where no constructor for a single edge fits, the edge is
/// finished together with all that go on smoothly from it.
pub fn finish_edge(m: &Model, i: usize, finish: EdgeFinish) -> Result<(Model, FeatureCertificate)> {
    let refusal = match finish {
        EdgeFinish::Round { .. } => "BREP_ANALYTIC_FILLET_REFUSED",
        EdgeFinish::Chamfer { .. } => "BREP_ANALYTIC_CHAMFER_REFUSED",
    };
    m.validate()?;
    let edge = m
        .edges
        .get(i)
        .ok_or_else(|| refuse(refusal, "Unknown selected edge"))?;
    if !finish.size().is_finite() || finish.size() <= m.tolerance_mm {
        return Err(refuse(
            refusal,
            "The edge finish must exceed model tolerance",
        ));
    }
    if matches!(finish, EdgeFinish::Round { .. }) {
        crate::admit_operation_input(cad_predicates::OperationBoundary::Fillet, m.tolerance_mm)?;
    }
    if audit_solid(m).is_err() {
        return general(m, i, finish);
    }
    if edge.curve.degree == 1
        && m.edges.iter().all(|e| e.curve.degree == 1)
        && m.faces
            .iter()
            .all(|f| f.surface.degree_u == 1 && f.surface.degree_v == 1)
    {
        if vertical_edge_xy(m, i).is_some()
            && is_axis_aligned_cuboid(m)
            && let Ok(result) = finish.legacy(m, i)
        {
            audit_solid(&result.0)?;
            return Ok(result);
        }
        return match finish.planar(m, i) {
            Ok(out) => Ok((out.model, out.feature)),
            Err(_) => finish
                .retained(m, i, false)
                .or_else(|_| general(m, i, finish)),
        };
    }
    // Higher-degree representations may still be straight lines. Each
    // constructor checks the source, not just the knot degree.
    if edge.curve.degree > 1
        && let Ok(result) = finish.retained(m, i, true)
    {
        return Ok(result);
    }
    finish
        .retained(m, i, false)
        .or_else(|_| general(m, i, finish))
}

fn general(m: &Model, i: usize, finish: EdgeFinish) -> Result<(Model, FeatureCertificate)> {
    let out = general_edge_finish(m, &[i], finish)?;
    Ok((out.model, out.feature))
}
