//! One simultaneous edge edit, with a separate Bernstein size law per
//! longitudinal edge. A convex prism admits a stronger proof than a set of
//! pairwise section samples. Every control section leaves a positive length
//! on every side, so the same holds between sections. The removed corner
//! triangles then have disjoint interiors (all their bases lie on successive
//! non-overlapping boundary intervals of a convex polygon).
use super::*;
use crate::{TopoId, TopologyLineageRecord};
use nurbs_core::curve::Curve;
use std::collections::BTreeSet;
mod law;
mod stock;

const CODE: &str = "BREP_PRISM_FINISH_REFUSED";
const CAPABILITY: &str = "exact-prism-bernstein-finishes/1";
fn denied(message: &str) -> Error {
    refuse(CODE, message)
}

/// Coefficients run from the stored edge's first vertex to its second.
/// They describe polynomial laws in axial distance, not interpolated
/// stations. Each law has 1..8 coefficients; different degrees are allowed.
#[derive(Clone, Debug)]
pub enum PrismFinish {
    /// Exact circular cross-sections normal to the original spine.
    Round { edge: usize, radii_mm: Vec<f64> },
    /// Setbacks are measured on the named incident face and on the
    /// opposite support. Orders 0, 2, 3 select a straight chamfer, a cubic
    /// G2 blend, or a quartic G3 blend, respectively.
    Setbacks {
        edge: usize,
        face: usize,
        first_mm: Vec<f64>,
        other_mm: Vec<f64>,
        order: usize,
    },
}

impl PrismFinish {
    fn edge(&self) -> usize {
        match self {
            Self::Round { edge, .. } | Self::Setbacks { edge, .. } => *edge,
        }
    }
    fn count(&self) -> usize {
        match self {
            Self::Round { radii_mm, .. } => radii_mm.len(),
            Self::Setbacks {
                first_mm, other_mm, ..
            } => first_mm.len().max(other_mm.len()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrismRail {
    pub source: TopoId,
    pub contacts: [TopoId; 2],
    pub transition: TopoId,
    pub continuity: usize,
    pub removed_mm3: f64,
}

#[derive(Clone, Debug)]
pub struct PrismFinishResult {
    pub result: AuditedFeatureResult,
    pub rails: Vec<PrismRail>,
    pub degree: usize,
    pub min_remaining_mm: f64,
    pub removed_mm3: f64,
}

type Point = [f64; 2];
fn length(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn unit(a: Point, b: Point) -> Point {
    let d = length(a, b);
    [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
}

fn section(profile: &[Point], laws: &[Option<law::Corner>], z: f64, row: usize) -> Vec<Curve> {
    let contacts: Vec<_> = profile
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let vertex = vec![p[0], p[1], z];
            match &laws[i] {
                None => ([vertex.clone(), vertex], None),
                Some(law) => law.section(vertex, row),
            }
        })
        .collect();
    let mut result = Vec::with_capacity(profile.len() * 2);
    for (i, (ends, arc)) in contacts.iter().enumerate() {
        if let Some(c) = arc {
            result.push(c.clone());
        }
        result.push(crate::line(
            ends[1].clone(),
            contacts[(i + 1) % contacts.len()].0[0].clone(),
        ));
    }
    result
}

fn name_transitions(
    source: &Model,
    model: &mut Model,
    laws: &[Option<law::Corner>],
    height: f64,
) -> Vec<PrismRail> {
    model.inherit_topology_ids(&[source]);
    let mut rails = vec![];
    // The row loft authors the two cap loops first, then one longitudinal
    // rail per segment, and side faces in the same order as the section.
    let sides = model.faces.len() - 2;
    for (i, item) in laws.iter().enumerate() {
        let Some(c) = item else { continue };
        let span = i + rails.len();
        let id = source.1.edges[c.edge];
        let contacts = [span, span + 1].map(|j| model.1.edges[2 * sides + j]);
        model.1.lineage.push(TopologyLineageRecord {
            operation: "split".into(),
            entity_kind: "edge".into(),
            parents: vec![id],
            children: contacts.to_vec(),
        });
        rails.push(PrismRail {
            source: id,
            contacts,
            transition: model.1.faces[span],
            continuity: c.order,
            removed_mm3: height * c.mean_area,
        });
    }
    model.refresh_change_set(&[source]);
    rails
}

/// Simultaneous variable rounds, bevels and high-order contacts on an
/// arbitrarily placed straight convex prism. No mesh participates in edits.
pub fn finish_prism_edges(model: &Model, edits: &[PrismFinish]) -> Result<PrismFinishResult> {
    let ids: BTreeSet<_> = edits.iter().map(PrismFinish::edge).collect();
    if edits.is_empty()
        || edits.len() > 128
        || ids.len() != edits.len()
        || ids.iter().any(|&i| i >= model.edges.len())
    {
        return Err(denied("Select 1..128 distinct original longitudinal edges"));
    }
    let count = edits
        .iter()
        .map(PrismFinish::count)
        .max()
        .unwrap_or(0)
        .max(2);
    if count > 8 {
        return Err(denied(
            "Size laws are Bernstein polynomials of degree at most seven",
        ));
    }
    crate::admit_operation_input(
        cad_predicates::OperationBoundary::Fillet,
        model.tolerance_mm,
    )?;
    let stock::Stock {
        frame,
        profile,
        laws,
    } = stock::prepare(model, edits, &ids, count)?;
    let guard = model.tolerance_mm * 16.;
    let mut min = f64::INFINITY;
    for (i, p) in profile.iter().enumerate() {
        let j = (i + 1) % profile.len();
        for k in 0..count {
            let available = length(*p, profile[j])
                - laws[i].as_ref().map_or(0., |c| c.leaving[k])
                - laws[j].as_ref().map_or(0., |c| c.entering[k]);
            if !available.is_finite() || available <= guard {
                return Err(denied(
                    "Neighboring finishes may intersect or consume a support",
                ));
            }
            min = min.min(available);
        }
    }
    let h = frame.z1 - frame.z0;
    let rows: Vec<_> = (0..count)
        .map(|r| {
            let z = if r + 1 == count {
                frame.z1
            } else {
                frame.z0 + h * (r as f64 / (count - 1) as f64)
            };
            section(&profile, &laws, z, r)
        })
        .collect();
    let refs: Vec<_> = rows.iter().map(Vec::as_slice).collect();
    let local = crate::imprint_pipeline::loft_bernstein_rows(
        &refs,
        frame.z0,
        frame.z1,
        model.tolerance_mm,
        &[],
    )?;
    let mut next = crate::transform::affine(&local, frame.to_world())?;
    let rails = name_transitions(model, &mut next, &laws, h);
    let removed_mm3: f64 = rails.iter().map(|r| r.removed_mm3).sum();
    if !removed_mm3.is_finite() || removed_mm3 <= 0. {
        return Err(denied("Unresolved removed volume in variable edge finish"));
    }
    let result = certify_blend_result(
        next,
        CAPABILITY,
        vec![
            "oriented_endpoint_laws",
            "positive_contact_rails",
            "disjoint_corner_triangles_all_sections",
            "exact_section_integral",
            "no_mesh_fallback",
        ],
        h,
        CODE,
    )?;
    Ok(PrismFinishResult {
        result,
        rails,
        degree: count - 1,
        min_remaining_mm: min,
        removed_mm3,
    })
}
