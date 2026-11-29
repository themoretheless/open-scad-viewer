//! Shared original rims and both regular and singular daughter networks.
use super::{
    CrossingEdge, CrossingPatch, CrossingProjection, CrossingVertex, QualifiedTargetCut,
    ShellPathGeometry,
};
use crate::mixed_root_model::{MixedEdge, MixedPcurve, MixedTopology, MixedVertex};
use crate::{Error, Result};
use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Vertex};
use nurbs_core::ss_intersection::AxialConicSection;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum PartitionGeometry<R, C> {
    Regular(R),
    Conic {
        section: Arc<AxialConicSection>,
        geometry: C,
    },
}
use PartitionGeometry::{Conic, Regular};
pub(crate) type SectionChains = BTreeMap<(usize, super::SectionCurve), Vec<usize>>;
pub type SourcePartition = brep_topology::Model<
    PartitionGeometry<MixedEdge, CrossingEdge>,
    crate::Surface,
    PartitionGeometry<MixedPcurve, CrossingProjection>,
    PartitionGeometry<MixedVertex, CrossingVertex>,
>;

struct ConicRegion {
    section: Arc<AxialConicSection>,
    parent: usize,
    signs: (std::cmp::Ordering, std::cmp::Ordering),
}

fn unresolved(message: &str) -> Error {
    Error::new("BREP_SOURCE_PARTITION_UNPROVED", message)
}

fn from_regular(t: &MixedTopology) -> Result<SourcePartition> {
    let mut loops = Vec::with_capacity(t.loops.len());
    for wire in &t.loops {
        let mut coedges = Vec::with_capacity(wire.coedges.len());
        for c in &wire.coedges {
            let mut mapped = Coedge::new(c.edge, c.reversed, Regular(c.pcurve.clone()));
            if let Some(trim) = c.trim() {
                mapped = if c.edge_interval().is_some() {
                    mapped.with_edge_interval(trim)?
                } else {
                    mapped.with_trim(trim)?
                };
            }
            coedges.push(mapped);
        }
        loops.push(Loop { coedges });
    }
    Ok(SourcePartition {
        vertices: t
            .vertices
            .iter()
            .map(|v| Vertex {
                point: Regular(v.point.clone()),
            })
            .collect(),
        edges: t
            .edges
            .iter()
            .map(|e| Edge {
                vertices: e.vertices,
                degenerate: e.degenerate,
                curve: Regular(e.curve.clone()),
            })
            .collect(),
        loops,
        faces: t.faces.clone(),
        shells: t.shells.clone(),
        bodies: t.bodies.clone(),
        tolerance_mm: t.tolerance_mm,
    })
}

impl QualifiedTargetCut {
    pub fn subdivide_source_faces(&self) -> Result<SourcePartition> {
        Ok(self.partition_with_chains()?.0)
    }
    fn partition_with_chains(&self) -> Result<(SourcePartition, SectionChains, BTreeMap<usize, ConicRegion>)> {
        let (regular,mut chains) = crate::mixed_root_model::store_section_rims(
            self.operands()[0], &self.layout().sections, true, true)?;
        let mut regions = BTreeMap::new();
        let mut t = from_regular(regular.topology())?;
        for placed in &self.layout().sections {
            let s = &placed.section;
            if s.paths
                .iter()
                .any(|p| matches!(p.path, ShellPathGeometry::Strip(_)))
                || s.interior_wires.iter().any(|(face, _)| {
                    !s.paths
                        .iter()
                        .any(|p| p.face == *face && matches!(p.path, ShellPathGeometry::Charts(_)))
                })
            {
                return Err(unresolved("Source has an unpartitioned component"));
            }
            for (face, patch) in &s.crossing_patches {
                let (path_id,path) = s
                    .paths
                    .iter()
                    .enumerate().find(|(_,p)| {
                        p.face == *face && matches!(p.path, ShellPathGeometry::CrossingEllipse(_))
                    })
                    .ok_or_else(|| unresolved("Missing source ports of conic arrangement"))?;
                let appended = t.faces.len();
                let ids = install(&mut t, placed.source_shell, *face, path.rim_edges, patch)?;
                let section = Arc::new(patch.section.clone());
                for (daughter, signs) in std::iter::once(*face).chain(appended..t.faces.len()).zip(patch.regions) {
                    regions.insert(daughter, ConicRegion { section: section.clone(), parent: *face, signs });
                }
                for (local, e) in patch.topology.edges.iter().enumerate() {
                    if !matches!(e.curve,CrossingEdge::Rim {..}) {
                        chains.insert((placed.source_shell,super::SectionCurve::CrossingEdge {path:path_id,edge:local}),vec![ids[local]]);
                    }
                }
            }
        }
        t.validate_topology_with_vertices(|_| Ok(()))?;
        Ok((t,chains,regions))
    }
}

fn install(
    t: &mut SourcePartition,
    shell: usize,
    face: usize,
    rims: [usize; 2],
    patch: &CrossingPatch,
) -> Result<Vec<usize>> {
    let carrier = Arc::new(patch.section.clone());
    let parent_wire = t.faces[face].outer;
    let parent_reversed = t.shells[shell]
        .faces
        .iter()
        .find(|u| u.face == face)
        .ok_or_else(|| unresolved("Missing conic parent"))?
        .reversed;
    let mut rim = BTreeMap::new();
    for c in &t.loops[parent_wire].coedges {
        let e = &t.edges[c.edge];
        let source = match &e.curve {
            Regular(MixedEdge::RestrictedRim(r)) => r.source_edge(),
            Regular(MixedEdge::Rational(_)) => c.edge,
            _ => return Err(unresolved("Unexpected conic parent boundary")),
        };
        if rim.insert((source, e.vertices), c.clone()).is_some() {
            return Err(unresolved("Repeated conic rim fragment"));
        }
    }
    let ends = patch.section.ends();
    let nodes = patch.section.crossings();
    let mut vertices = Vec::new();
    for v in &patch.topology.vertices {
        let id = match &v.point {
            CrossingVertex::Source { id, .. } => *id,
            CrossingVertex::Intersection(p) => {
                if let Some(i) = ends.iter().position(|end| end == p) {
                    t.edges[rims[i]].vertices[1]
                } else if nodes.contains(p) {
                    let id = t.vertices.len();
                    t.vertices.push(Vertex {
                        point: Conic {
                            section: carrier.clone(),
                            geometry: v.point.clone(),
                        },
                    });
                    id
                } else {
                    return Err(unresolved("Unexpected conic vertex"));
                }
            }
        };
        vertices.push(id);
    }
    let mut edges = Vec::new();
    for e in &patch.topology.edges {
        let ends = e.vertices.map(|v| vertices[v]);
        let id = match &e.curve {
            CrossingEdge::Rim { edge, .. } => {
                rim.get(&(*edge, ends))
                    .ok_or_else(|| unresolved("Missing shared conic rim"))?
                    .edge
            }
            _ => {
                let id = t.edges.len();
                t.edges.push(Edge {
                    vertices: ends,
                    degenerate: false,
                    curve: Conic {
                        section: carrier.clone(),
                        geometry: e.curve.clone(),
                    },
                });
                id
            }
        };
        edges.push(id);
    }
    for (i, daughter) in patch.topology.faces.iter().enumerate() {
        let mut uses = Vec::new();
        for c in &patch.topology.loops[daughter.outer].coedges {
            let edge = edges[c.edge];
            if let CrossingEdge::Rim { edge: source, .. } = patch.topology.edges[c.edge].curve {
                let original = rim
                    .remove(&(source, t.edges[edge].vertices))
                    .ok_or_else(|| unresolved("Repeated shared conic rim"))?;
                if original.reversed != c.reversed {
                    return Err(unresolved("Conic rim orientation changed"));
                }
                uses.push(original);
            } else {
                uses.push(Coedge::new(
                    edge,
                    c.reversed,
                    Conic {
                        section: carrier.clone(),
                        geometry: CrossingProjection::Section { edge, support: 0 },
                    },
                ));
            }
        }
        if i == 0 {
            t.loops[parent_wire] = Loop { coedges: uses };
        } else {
            let outer = t.loops.len();
            t.loops.push(Loop { coedges: uses });
            t.shells[shell].faces.push(FaceUse {
                face: t.faces.len(),
                reversed: parent_reversed,
            });
            t.faces.push(Face {
                outer,
                holes: vec![],
                surface: daughter.surface.clone(),
            });
        }
    }
    if !rim.is_empty() {
        return Err(unresolved("Conic daughters omit part of original rim"));
    }
    Ok(edges)
}

#[path = "source_partition/material.rs"]
mod material;
pub(crate) use material::ArcCover;
pub use material::{BoundaryFlux, BoundaryFluxRefinement, OrientedShells, PartitionVolume, PartitionMaterial, OperandIndex, SewnProjection, SewnTopology};

pub(crate) fn control_bounds(surface: &crate::Surface) -> Result<[[f64; 2]; 3]> {
    surface.validate()?;
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for (p, &weight) in surface
        .control_points
        .iter()
        .flatten()
        .zip(surface.weights.iter().flatten())
    {
        if weight <= 0. || p.len() != 3 {
            return Err(unresolved("Expected a positive-weight spatial carrier"));
        }
        for k in 0..3 {
            bounds[k][0] = bounds[k][0].min(p[k]);
            bounds[k][1] = bounds[k][1].max(p[k]);
        }
    }
    Ok(bounds)
}

