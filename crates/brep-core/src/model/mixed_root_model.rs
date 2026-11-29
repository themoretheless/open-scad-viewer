//! Exact mixed rational and implicit SS BRep payloads. This storage never
//! converts an implicit SS edge to fitted poles or grants solid authority.
use crate::{Error, Result, Surface};
use nurbs_core::curve::Curve;
use nurbs_core::ss_intersection as ss;
use std::sync::Arc;
#[derive(Clone, Debug)]
pub enum MixedVertex {
    Rational([f64; 3]),
    Root(Arc<ss::OriginalSsRootPoint>),
}
#[derive(Clone, Debug)]
pub enum MixedEdge {
    Rational(Curve),
    Root(ss::OriginalSsRootEdge),
    RestrictedRim(Arc<RestrictedRimEdge>),
}
#[derive(Clone, Debug)]
pub enum MixedPcurve {
    Rational(Curve),
    Root(crate::root_model::RootPcurve),
    RestrictedRim(RestrictedRimPcurve),
}
pub type MixedTopology = brep_topology::Model<MixedEdge, Surface, MixedPcurve, MixedVertex>;
#[derive(Clone, Debug)]
struct StorageSnapshot(Arc<()>);
impl PartialEq for StorageSnapshot {
    fn eq(&self,other:&Self)->bool { Arc::ptr_eq(&self.0,&other.0) }
}
impl Eq for StorageSnapshot {}
#[derive(Clone, Debug)]
pub struct MixedBrep {
    topology: MixedTopology,
    snapshot: StorageSnapshot,
}
fn unproved(s: &str) -> Error {
    Error::new("BREP_MIXED_ROOT_UNPROVED", s)
}
impl MixedBrep {
    pub fn topology(&self) -> &MixedTopology {
        &self.topology
    }
    pub fn from_closed_solid(solid: &crate::closed_solid::QualifiedClosedSolid) -> Result<Self> {
        Self::from_legacy(solid.model())
    }
    pub(crate) fn from_legacy(model: &crate::Model) -> Result<Self> {
        model.validate()?;
        Self::from_rational_model(model)
    }

    /// Import an interval-authored carrier into mixed topology without
    /// materializing a new spline span. This establishes storage validity only.
    pub fn from_active_edge_model(model: &crate::Model) -> Result<Self> {
        model.validate_active_edge_geometry()?;
        Self::from_rational_model(model)
    }

    fn from_rational_model(model: &crate::Model) -> Result<Self> {
        let mut loops = Vec::new();
        for wire in &model.loops {
            let mut coedges = Vec::new();
            for c in &wire.coedges {
                let mut new = brep_topology::Coedge::new(
                    c.edge,
                    c.reversed,
                    MixedPcurve::Rational(c.pcurve.clone()),
                );
                if let Some(trim) = c.trim() {
                    new = if c.edge_interval().is_some() {
                        new.with_edge_interval(trim)?
                    } else {
                        new.with_trim(trim)?
                    };
                }
                coedges.push(new);
            }
            loops.push(brep_topology::Loop { coedges });
        }
        Self::from_topology(MixedTopology {
            vertices: model
                .vertices
                .iter()
                .map(|v| brep_topology::Vertex {
                    point: MixedVertex::Rational(v.point),
                })
                .collect(),
            edges: model
                .edges
                .iter()
                .map(|e| brep_topology::Edge {
                    degenerate: e.degenerate,
                    vertices: e.vertices,
                    curve: MixedEdge::Rational(e.curve.clone()),
                })
                .collect(),
            loops,
            faces: model.faces.clone(),
            shells: model.shells.clone(),
            bodies: model.bodies.clone(),
            tolerance_mm: model.tolerance_mm,
        })
    }
    /// Export an entirely rational result without fitting any implicit edges.
    pub fn into_rational_model(self) -> Result<crate::Model> {
        let source = self.topology;
        let mut model = crate::Model::empty(source.tolerance_mm)?;
        for vertex in source.vertices {
            let MixedVertex::Rational(point) = vertex.point else { return Err(unproved("Implicit vertex requires mixed storage")); };
            model.vertices.push(brep_topology::Vertex { point });
        }
        for edge in source.edges {
            let MixedEdge::Rational(curve) = edge.curve else { return Err(unproved("Implicit edge requires mixed storage")); };
            model.edges.push(brep_topology::Edge { vertices: edge.vertices, degenerate: edge.degenerate, curve });
        }
        for wire in source.loops {
            let mut coedges = Vec::with_capacity(wire.coedges.len());
            for coedge in wire.coedges {
                let trim = coedge.trim();
                let restricted = coedge.edge_interval().is_some();
                let MixedPcurve::Rational(curve) = coedge.pcurve else { return Err(unproved("Implicit pcurve requires mixed storage")); };
                let mut use_ = brep_topology::Coedge::new(coedge.edge, coedge.reversed, curve);
                if let Some(trim) = trim {
                    use_ = if restricted { use_.with_edge_interval(trim)? } else { use_.with_trim(trim)? };
                }
                coedges.push(use_);
            }
            model.loops.push(brep_topology::Loop { coedges });
        }
        model.faces = source.faces;
        model.shells = source.shells;
        model.bodies = source.bodies;
        model.rebuild_topology_ids();
        model.validate_active_edge_geometry()?;
        Ok(model)
    }

    pub fn from_topology(topology: MixedTopology) -> Result<Self> {
        topology.validate_topology_with_vertices(|v| match v {
            MixedVertex::Rational(p) if !p.iter().all(|x| x.is_finite()) => {
                Err(unproved("Nonfinite original vertex"))
            }
            MixedVertex::Root(p) if p.validate_selector().is_err() => {
                Err(unproved("Nonfinite root selector"))
            }
            _ => Ok(()),
        })?;
        topology.edge_intervals()?;
        let mut incident_selectors = std::collections::BTreeMap::new();
        for edge in &topology.edges {
            if let MixedEdge::RestrictedRim(rim) = &edge.curve {
                for (i, selector) in rim.incident_selectors.iter().enumerate() {
                    if let Some(selector) = selector {
                        incident_selectors.entry(edge.vertices[i]).or_insert_with(Vec::new).push(selector);
                    }
                }
            }
        }
        for e in &topology.edges {
            match &e.curve {
                MixedEdge::Rational(c) => {
                    c.validate()?;
                    if c.control_points.iter().any(|p| p.len() != 3) {
                        return Err(unproved("Rational world edge must be spatial"));
                    }
                }
                MixedEdge::RestrictedRim(rim) => {
                    if e.degenerate || e.vertices.iter().enumerate().any(|(side, &id)| {
                        !rim.owns_vertex(side, &topology.vertices[id].point)
                    }) {
                        return Err(unproved("Restricted rim lost its exact endpoints"));
                    }
                }
                MixedEdge::Root(root) => {
                    if e.degenerate {
                        return Err(unproved("Root edge has no collapsed-bridge authority"));
                    }
                    for (i, port) in [root.start(), root.end()].into_iter().enumerate() {
                        match &topology.vertices[e.vertices[i]].point {
                            MixedVertex::Root(p) if port.point().same_selector(p)
                                || incident_selectors.get(&e.vertices[i]).is_some_and(|aliases|
                                    aliases.iter().any(|alias| port.point().same_selector(alias))) => (),
                            _ => {
                                return Err(unproved(
                                    "Root edge is not bound to its exact shared vertex",
                                ));
                            }
                        }
                    }
                }
            }
        }
        for face in &topology.faces {
            face.surface.validate()?;
            if face
                .surface
                .control_points
                .iter()
                .flatten()
                .any(|p| p.len() != 3)
            {
                return Err(unproved("Mixed BRep face must be spatial"));
            }
            for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for c in &topology.loops[l].coedges {
                    match (&topology.edges[c.edge].curve, &c.pcurve) {
                        (MixedEdge::Rational(_), MixedPcurve::Rational(p)) => {
                            p.validate()?;
                            if p.control_points.iter().any(|p| p.len() != 2) {
                                return Err(unproved(
                                    "Rational pcurve must have two UV coordinates",
                                ));
                            }
                        }
                        (MixedEdge::RestrictedRim(edge), MixedPcurve::RestrictedRim(p)) => {
                            if c.trim().is_some() || !p.owns_use(edge, &face.surface, c.reversed) {
                                return Err(unproved("Restricted rim pcurve lost its exact source use"));
                            }
                        }
                        (MixedEdge::Root(e), MixedPcurve::Root(p)) => {
                            if c.trim().is_some()
                                || p.world_edge != c.edge
                                || p.reversed != c.reversed
                                || p.support >= 2
                            {
                                return Err(unproved(
                                    "Implicit pcurve has foreign edge/range/direction",
                                ));
                            }
                            let source = e.curve().source();
                            let surface = if p.support == 0 {
                                source.first()
                            } else {
                                source.second()
                            };
                            if surface != &face.surface {
                                return Err(unproved(
                                    "Implicit pcurve belongs to another original surface",
                                ));
                            }
                        }
                        _ => {
                            return Err(unproved(
                                "Rational and root-valued edge projections cannot be interchanged",
                            ));
                        }
                    }
                }
            }
        }
        Ok(Self { topology, snapshot:StorageSnapshot(Arc::new(())) })
    }
}
mod closed_cut;
pub use closed_cut::{
    QualifiedMixedContourRectangle, qualify_mixed_contour_boolean_rectangle,
    PairedRootSolidAdmission, QualifiedPairedRootSolid, QualifiedRootBoolean, SeparatedRootBoolean, QualifiedRootShellForest, RootRelationKind, RootRelationLimits, RootRelationWork, QualifiedRootRelation, RootDisjointBodyAssembly, RootShellSubtraction, RootCavityLimits, RootCavityCoverageWork, QualifiedRootCavitySolid, RootSurfaceMaterialLimits, QualifiedRootSurfaceMaterialBox, RootMaterialBoxLimits, RootMaterialBoxWork, QualifiedRootMaterialBox, RootSolidPointLimits, RootSolidPointReport, RootSolidRayReport, RootBoundaryVolumeLimits, RootBoundaryVolumeReport, PairedBooleanPatches, RetainedFaceMap, QualifiedPairedRootBoundary, QualifiedArrangementMaterialRectangle, CensusArrangementLimits, CensusFaceArrangement, CensusRectangleReport, QualifiedCensusMaterialRectangle, SingularFacePair, InteriorCensusAnchor, InteriorCensusLimits, QualifiedInteriorSsCensus, qualify_interior_ss_census, InteriorLoopLimits, QualifiedInteriorSsLoop, qualify_paired_interior_loop, qualify_loop_neighborhoods, ClosedSsBooleanLimits, ClosedSsCensusLimits,
    CrossedHoleCut, split_contour_crossing_iso_hole, RefinedCutShell, ClosedCutCandidate, ClosedCutLimits, CutMaterialLimits, CutRectangleLimits, CutRectangleReport,
    QualifiedCutMaterialRectangle, split_closed_contour_candidate, RimEvent, RimEventLimits, RimEdgePartition, RimEdgeFragment, RimUseFragment, IsoRimSplit, discover_iso_rim_events, discover_open_ss_rim_events, split_ss_wire_at_open_ss_rims, split_ss_wire_at_iso_rims, partition_iso_rim_edges, split_iso_rims_and_ss_wire,
};

mod transfer;
pub use transfer::{MixedTopologyMap,MixedTopologyTransfer};

mod root_transfer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_storage_retains_the_original_carrier_and_both_use_intervals() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let edge = &mut model.edges[0].curve;
        let [a, b] = [edge.control_points[0].clone(), edge.control_points[1].clone()];
        for axis in 0..3 {
            let half_span = (b[axis] - a[axis]) / 2.;
            edge.control_points[0][axis] = a[axis] - half_span;
            edge.control_points[1][axis] = b[axis] + half_span;
        }
        let trim = brep_topology::CoedgeTrim {
            curve_parameter: [0.25, 0.75],
            pcurve_parameter: [0., 1.],
            periodic_lift: [[0; 2]; 2],
        };
        for coedge in model.loops.iter_mut().flat_map(|wire| &mut wire.coedges).filter(|c| c.edge == 0) {
            *coedge = coedge.clone().with_edge_interval(trim).unwrap();
        }
        assert!(MixedBrep::from_legacy(&model).is_err());
        let mixed = MixedBrep::from_active_edge_model(&model).unwrap();
        let topology = mixed.topology();
        let MixedEdge::Rational(carrier) = &topology.edges[0].curve else {
            panic!("Expected the original rational carrier");
        };
        assert_eq!(carrier, &model.edges[0].curve);
        assert_eq!(topology.edge_intervals().unwrap()[0], Some(trim.curve_parameter));
        let uses: Vec<_> = topology.loops.iter().flat_map(|wire| &wire.coedges).filter(|c| c.edge == 0).collect();
        assert_eq!(uses.len(), 2);
        assert!(uses.iter().all(|c| c.trim() == Some(trim)));

        let mut inconsistent = topology.clone();
        let coedge = inconsistent.loops.iter_mut().flat_map(|wire| &mut wire.coedges).find(|c| c.edge == 0).unwrap();
        *coedge = coedge.clone().with_trim(trim).unwrap();
        assert!(MixedBrep::from_topology(inconsistent).is_err());
    }
}

mod rim_topology;
pub use rim_topology::{
    InsertedIsoRimSplit, OpenSsChildMaterial, RestrictedRimEdge, RestrictedRimPcurve,
    insert_iso_rim_fragments, insert_open_ss_rim_fragments, qualify_open_ss_child_faces,
    qualify_open_ss_child_material, qualify_paired_open_ss_child_faces, split_open_ss_descendant,
    split_paired_open_ss_descendants,
};

pub(crate) use rim_topology::{store_section_rims,store_path_patch,restricted_uv_clocks};
