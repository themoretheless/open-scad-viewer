//! Storage for exact restrictions of rational rims at algebraic SS points.
use super::*;
use num_rational::BigRational as Q;

#[derive(Clone, Debug)]
pub struct RestrictedRimEdge {
    carrier: Curve,
    source_edge: usize,
    clocks: [[Q; 2]; 2],
    ends: [MixedVertex; 2],
    // Second chart selector for the same certified, unique root of the original rim.

}

impl RestrictedRimEdge {
    pub fn carrier(&self) -> &Curve { &self.carrier }
    pub fn source_edge(&self) -> usize { self.source_edge }
    pub fn clocks(&self) -> &[[Q; 2]; 2] { &self.clocks }

    pub(super) fn owns_vertex(&self, side: usize, vertex: &MixedVertex) -> bool {
        match (&self.ends[side], vertex) {
            (MixedVertex::Rational(a), MixedVertex::Rational(b)) => a == b,
            (MixedVertex::Root(a), MixedVertex::Root(b)) => a.same_selector(b),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RestrictedRimPcurve {
    edge: Arc<RestrictedRimEdge>,
    carrier: Curve,
    clocks: [[Q; 2]; 2],
    surface: Surface,
    source_trim: Option<brep_topology::CoedgeTrim>,
    reversed: bool,
}

impl RestrictedRimPcurve {
    pub fn carrier(&self) -> &Curve { &self.carrier }
    /// Parameter bounds at the two ends, in increasing world-clock order.
    pub fn clocks(&self) -> &[[Q; 2]; 2] { &self.clocks }

    /// Original trim metadata, including native period lifts at the authored
    /// ends. Fragment ends retain their own exact parameter enclosures.
    pub fn source_trim(&self) -> Option<brep_topology::CoedgeTrim> {
        self.source_trim
    }

    pub(super) fn owns_use(&self, edge: &Arc<RestrictedRimEdge>, surface: &Surface, reversed: bool) -> bool {
        Arc::ptr_eq(&self.edge, edge) && &self.surface == surface && self.reversed == reversed
    }
}

pub struct InsertedIsoRimSplit {
    pub model: MixedBrep,
    pub split: IsoRimSplit,
    /// The vertex owned by each contour event, in contour event order.
    pub event_vertices: Vec<usize>,
}

/// Insert both uses of each restricted rim into the closed source shell.
/// Algebraic cut vertices share the original SS selectors.
pub fn insert_iso_rim_fragments(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<InsertedIsoRimSplit> {
    let split = split_iso_rims_and_ss_wire(solid, face, wire, support, limits)?;
    let topology = MixedBrep::from_closed_solid(solid)?.topology;
    insert_rim_split(solid.model(), topology, split)
}

fn insert_rim_split(
    source: &crate::Model,
    mut topology: MixedTopology,
    split: IsoRimSplit,
) -> Result<InsertedIsoRimSplit> {
    let mut replacements = std::collections::BTreeMap::new();
    let mut event_vertices = vec![None; split.contour_events.len()];
    for rim in &split.rims {
        let original = &source.edges[rim.edge];
        let mut vertices = vec![original.vertices[0]];
        for event in &rim.events {
            let index = split.contour_events.iter().position(|(_, candidate)|
                Arc::ptr_eq(&candidate.witness, &event.witness)
            ).ok_or_else(|| unproved("Rim cut lost its paired SS event"))?;
            let vertex = topology.vertices.len();
            topology.vertices.push(brep_topology::Vertex {
                point: MixedVertex::Root(event.witness.point().clone()),
            });
            if event_vertices[index].replace(vertex).is_some() {
                return Err(unproved("SS event is owned by more than one rim cut"));
            }
            vertices.push(vertex);
        }
        vertices.push(original.vertices[1]);
        for (index, fragment) in rim.fragments.iter().enumerate() {
            let vertices = [vertices[index], vertices[index + 1]];
            let edge = Arc::new(RestrictedRimEdge {

                carrier: original.curve.clone(),
                source_edge: rim.edge,
                clocks: fragment.world_clocks.clone(),
                ends: vertices.map(|id| topology.vertices[id].point.clone()),
            });
            let new = brep_topology::Edge { curve: MixedEdge::RestrictedRim(edge.clone()), vertices, degenerate: false };
            let id = if index == 0 {
                topology.edges[rim.edge] = new;
                rim.edge
            } else {
                let id = topology.edges.len();
                topology.edges.push(new);
                id
            };
            for use_ in &fragment.uses {
                let coedge = &source.loops[use_.wire].coedges[use_.coedge];
                let surface = &source.faces.iter().find(|face|
                    face.outer == use_.wire || face.holes.contains(&use_.wire)
                ).ok_or_else(|| unproved("Restricted rim use has no source face"))?.surface;
                let pcurve = MixedPcurve::RestrictedRim(RestrictedRimPcurve {
                    edge: edge.clone(),
                    carrier: coedge.pcurve.clone(),
                    clocks: use_.pcurve_clocks.clone(),
                    surface: surface.clone(),
                    source_trim: coedge.trim(),
                    reversed: coedge.reversed,
                });
                replacements.entry((use_.wire, use_.coedge)).or_insert_with(Vec::new)
                    .push(brep_topology::Coedge::new(id, coedge.reversed, pcurve));
            }
        }
    }
    for (id, loop_) in topology.loops.iter_mut().enumerate() {
        let original = std::mem::take(&mut loop_.coedges);
        for (index, coedge) in original.into_iter().enumerate() {
            if let Some(mut fragments) = replacements.remove(&(id, index)) {
                if coedge.reversed {
                    fragments.reverse();
                }
                loop_.coedges.extend(fragments);
            } else {
                loop_.coedges.push(coedge);
            }
        }
    }
    let event_vertices = event_vertices.into_iter().collect::<Option<Vec<_>>>()
        .ok_or_else(|| unproved("A contour event lacks its rim vertex"))?;
    Ok(InsertedIsoRimSplit { model: MixedBrep::from_topology(topology)?, split, event_vertices })
}

