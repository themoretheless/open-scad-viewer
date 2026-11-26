//! Nest original intersection wires on a common bounded source carrier.
use super::*;

/// The region of wire i uses that wire as its outer boundary and the
/// immediate children as holes. Root wires border the exterior region.
pub struct MixedCycleRegions {
    wires: Vec<ss::OriginalSsRootWire>,
    parents: Vec<Option<usize>>,
    target_faces: Vec<usize>,
}

impl MixedCycleRegions {
    pub fn assemble(
        cycles: &[MixedSectionCycle],
        limits: ss::OriginalSsCurveLimits,
    ) -> Result<Self> {
        if cycles.is_empty() || cycles.len() > 64 {
            return Err(invalid("Expected 1..64 mixed intersection cycles"));
        }
        let wires = cycles
            .iter()
            .map(|c| c.to_root_wire(limits))
            .collect::<Result<Vec<_>>>()?;
        Self::from_wires(wires, cycles.iter().map(|c|c.sides()[0][0].target_face).collect(), limits)
    }

    pub(super) fn from_wires(wires:Vec<ss::OriginalSsRootWire>, target_faces:Vec<usize>,
        limits:ss::OriginalSsCurveLimits) -> Result<Self> {
        if wires.is_empty() || wires.len()>64 || wires.len()!=target_faces.len() {
            return Err(invalid("Cycle regions require one target per wire"));
        }
        let source = wires[0].edges()[0].curve().source().first();
        let mut bounds = Vec::new();
        let mut witnesses = Vec::new();
        for wire in &wires {
            let mut world = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
            for edge in wire.edges() {
                if edge.curve().source().first() != source {
                    return Err(invalid("Cycle regions need the same source chart"));
                }
                let enclosure = edge.enclose(limits)?;
                for (out, range) in world.iter_mut().zip(enclosure.world) {
                    out[0] = out[0].min(range[0]);
                    out[1] = out[1].max(range[1]);
                }
            }
            bounds.push(world);
            let uv = wire.edges()[0].start().point().enclose(limits)?.uv;
            witnesses.push([uv[0], uv[1]]);
        }
        let n = wires.len();
        let mut contains = vec![vec![false; n]; n];
        for i in 0..n {
            for j in 0..i {
                // If the two cutter carriers are separated, their root sets
                // cannot share a source UV. Edge enclosures cover tighter cases.
                let a = wires[i].edges()[0].curve().source().second();
                let b = wires[j].edges()[0].curve().source().second();
                let separated = (0..3).any(|k| {
                    let range = |s: &nurbs_core::surface::Surface| {
                        s.control_points
                            .iter()
                            .flatten()
                            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                                [lo.min(p[k]), hi.max(p[k])]
                            })
                    };
                    let [al, ah] = range(a);
                    let [bl, bh] = range(b);
                    ah < bl
                        || bh < al
                        || bounds[i][k][1] < bounds[j][k][0]
                        || bounds[j][k][1] < bounds[i][k][0]
                });
                if !separated {
                    return Err(unproven(
                        "Separation of mixed cycle boundaries is unresolved",
                    ));
                }
                for (outer, inner) in [(i, j), (j, i)] {
                    let w = wires[outer]
                        .winding_box(0, witnesses[inner], Default::default())?
                        .winding();
                    if w.abs() > 1 {
                        return Err(unproven("Non-simple mixed cycle winding"));
                    }
                    contains[outer][inner] = w != 0;
                }
                if contains[i][j] && contains[j][i] {
                    return Err(unproven("Inconsistent mutual cycle containment"));
                }
            }
        }
        let mut parents = Vec::new();
        for child in 0..n {
            let ancestors: Vec<_> = (0..n).filter(|&k| contains[k][child]).collect();
            let parent = ancestors
                .iter()
                .copied()
                .find(|&p| ancestors.iter().all(|&k| k == p || contains[k][p]));
            if !ancestors.is_empty() && parent.is_none() {
                return Err(unproven("Mixed cycle ancestors are not nested"));
            }
            parents.push(parent);
        }
        Ok(Self {
            wires,
            parents,
            target_faces,
        })
    }

    pub fn parents(&self) -> &[Option<usize>] {
        &self.parents
    }
    pub fn wires(&self) -> &[ss::OriginalSsRootWire] {
        &self.wires
    }

    /// Return the innermost region or None for the exterior of all wires.
    pub fn region_at(&self, uv: [f64; 2]) -> Result<Option<usize>> {
        let mut inside = Vec::new();
        for wire in &self.wires {
            let w = ss::qualify_original_ss_winding(wire, 0, uv, Default::default())?.winding();
            if w.abs() > 1 {
                return Err(unproven("Unresolved mixed cycle region winding"));
            }
            inside.push(w != 0);
        }
        let mut result = None;
        for (i, &hit) in inside.iter().enumerate() {
            if hit {
                if self.parents[i].is_some_and(|p| !inside[p]) {
                    return Err(unproven("Mixed witness violates cycle nesting"));
                }
                if !self
                    .parents
                    .iter()
                    .enumerate()
                    .any(|(j, p)| *p == Some(i) && inside[j])
                {
                    if result.replace(i).is_some() {
                        return Err(unproven("Ambiguous mixed cycle region"));
                    }
                }
            }
        }
        Ok(result)
    }
}

impl MixedCycleRegions {
    /// Sew one annular source patch and its two exact cap disks. Witnesses
    /// specify interior UV on the common chart and on each cap respectively.
    /// Shell orientation is relative to the common carrier's native normal.
    pub fn capped_annulus(
        &self,
        outer: usize,
        hole: usize,
        uv: [[f64; 2]; 3],
        reverse_common: bool,
        tolerance_mm: f64,
    ) -> Result<crate::root_model::RootBrep> {
        use crate::root_model::{RootBrep, RootPcurve, RootTopology, RootVertex};
        if self.parents.get(hole) != Some(&Some(outer))
            || self.parents.iter().filter(|p| **p == Some(outer)).count() != 1
            || self.parents.contains(&Some(hole))
        {
            return Err(unproven(
                "Expected an annular region with one innermost hole",
            ));
        }
        let mut topology = RootTopology {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm,
        };
        let mut rims = Vec::new();
        let mut uses = Vec::new();
        for (slot, id) in [outer, hole].into_iter().enumerate() {
            let wire = &self.wires[id];
            let orientation = |support, point| -> Result<bool> {
                let w = ss::qualify_original_ss_winding(wire, support, point, Default::default())?
                    .winding();
                if w.abs() != 1 {
                    return Err(unproven(
                        "Annulus orientation witness must lie inside the cycle",
                    ));
                }
                Ok(w < 0)
            };
            let common_rev = orientation(0, uv[0])? ^ (slot == 1);
            let cap_rev = orientation(1, uv[slot + 1])?;
            let base = topology.vertices.len();
            let start = topology.edges.len();
            let n = wire.edges().len();
            for (i, edge) in wire.edges().iter().enumerate() {
                topology.vertices.push(brep_topology::Vertex {
                    point: RootVertex {
                        selector: edge.start().point().clone(),
                    },
                });
                topology.edges.push(brep_topology::Edge {
                    curve: edge.clone(),
                    vertices: [base + i, base + (i + 1) % n],
                    degenerate: false,
                });
            }
            let mut append_loop = |support, reversed| {
                let coedges = (0..n)
                    .map(|i| {
                        let edge = start + if reversed { n - 1 - i } else { i };
                        brep_topology::Coedge::new(
                            edge,
                            reversed,
                            RootPcurve {
                                world_edge: edge,
                                support,
                                reversed,
                            },
                        )
                    })
                    .collect();
                let id = topology.loops.len();
                topology.loops.push(brep_topology::Loop { coedges });
                id
            };
            rims.push(append_loop(0, common_rev));
            let cap = append_loop(1, cap_rev);
            let face = topology.faces.len();
            topology.faces.push(brep_topology::Face {
                surface: wire.edges()[0].curve().source().second().clone(),
                outer: cap,
                holes: vec![],
            });
            uses.push(brep_topology::FaceUse {
                face,
                reversed: !(common_rev ^ reverse_common ^ cap_rev),
            });
        }
        topology.faces.push(brep_topology::Face {
            surface: self.wires[outer].edges()[0]
                .curve()
                .source()
                .first()
                .clone(),
            outer: rims[0],
            holes: vec![rims[1]],
        });
        uses.push(brep_topology::FaceUse {
            face: 2,
            reversed: reverse_common,
        });
        topology.shells.push(brep_topology::Shell {
            closed: true,
            faces: uses,
        });
        topology.bodies.push(brep_topology::Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        RootBrep::from_topology(topology)
    }
}

impl MixedCycleRegions {
    /// Orient the annular patch so both cap uses follow their material-outward
    /// directions on the qualified target body. All three native UV witnesses
    /// are proposed from wire ports and independently certified by winding.
    pub fn capped_annulus_from_target(
        &self,
        outer: usize,
        hole: usize,
        target: &crate::closed_solid::QualifiedClosedSolid,
    ) -> Result<crate::root_model::RootBrep> {
        if self.parents.get(hole) != Some(&Some(outer)) {
            return Err(invalid("Expected nested section cycles"));
        }
        let model = target.model();
        let [body] = model.bodies.as_slice() else {
            return Err(unproven("Expected one cap target body"));
        };
        let witness = |i: usize, support: usize| -> Result<(i32, [f64; 2])> {
            root_wire_witness(&self.wires[i],support)
        };
        let (inner_w, common) = witness(hole, 0)?;
        let mut uv = [common; 3];
        let mut direction = None;
        for (slot, id) in [outer, hole].into_iter().enumerate() {
            let fid = self.target_faces[id];
            let uses = std::iter::once(&body.outer_shell)
                .chain(&body.inner_shells)
                .flat_map(|s| &model.shells[*s].faces)
                .filter(|u| u.face == fid)
                .collect::<Vec<_>>();
            let [face] = uses.as_slice() else {
                return Err(unproven("Cap requires one original target face use"));
            };
            let wire = &self.wires[id];
            if &model.faces[fid].surface != wire.edges()[0].curve().source().second() {
                return Err(unproven("Cap carrier differs from target"));
            }
            rectangular_rim_sides(
                model,
                fid,
                crate::boolean_robustness::surface_uv_domains(&model.faces[fid].surface),
            )?;
            let (w, p) = witness(id, 1)?;
            uv[slot + 1] = p;
            let common_w = if slot == 1 {
                inner_w
            } else {
                ss::qualify_original_ss_winding(wire, 0, common, Default::default())?.winding()
            };
            if common_w.abs() != 1 {
                return Err(unproven("Cap witness outside nested region"));
            }
            let reversed = !face.reversed ^ (common_w < 0) ^ (slot == 1) ^ (w < 0);
            if direction.replace(reversed).is_some_and(|d| d != reversed) {
                return Err(unproven("Cap material orientations disagree"));
            }
        }
        self.capped_annulus(outer, hole, uv, direction.unwrap(), model.tolerance_mm)
    }
}
