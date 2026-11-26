//! Directed boundary walks on the opposing UV chart. Multiple walks can
//! belong to one region (e.g. its outer contour and one or more holes).
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionNode {
    Rim(usize),
    Crossing { path: usize, node: usize },
    Interior { wire: usize, vertex: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionCurve {
    Path(usize),
    CrossingEdge { path: usize, edge: usize },
    InteriorEdge { wire: usize, edge: usize },
}
pub struct SectionEdge {
    pub curve: SectionCurve,
    pub ends: [SectionNode; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionUse {
    pub edge: usize,
    pub reversed: bool,
}
pub struct OppositeLoops {
    pub edges: Vec<SectionEdge>,
    /// Each walk follows the boundary of the region on its left in opposing UV.
    pub walks: Vec<Vec<SectionUse>>,
}

pub(super) fn assemble(section: &ShellSection) -> Result<OppositeLoops> {
    let mut edges = Vec::new();
    let mut orders = BTreeMap::<SectionNode, Vec<SectionUse>>::new();
    let mut rotations = Vec::new();
    let mut append = |curve, ends: [SectionNode; 2]| {
        let id = edges.len();
        for (k, node) in ends.into_iter().enumerate() {
            orders.entry(node).or_default().push(SectionUse {
                edge: id,
                reversed: k == 1,
            });
        }
        edges.push(SectionEdge { curve, ends });
        id
    };
    for (path, p) in section.paths.iter().enumerate() {
        let rim = p.rim_edges.map(SectionNode::Rim);
        let ShellPathGeometry::CrossingEllipse(s) = &p.path else {
            append(SectionCurve::Path(path), rim);
            continue;
        };
        let nodes = [0, 1].map(|node| SectionNode::Crossing { path, node });
        let sequence = [rim[0], nodes[0], nodes[1], rim[1]];
        let axial: [usize; 3] = std::array::from_fn(|edge| {
            append(
                SectionCurve::CrossingEdge { path, edge },
                [sequence[edge], sequence[edge + 1]],
            )
        });
        let ellipse = [0, 1].map(|arc| {
            append(
                SectionCurve::CrossingEdge {
                    path,
                    edge: 3 + arc,
                },
                nodes,
            )
        });
        // A nonsingular ellipse crosses the directed line transversely twice.
        // Each open ellipse arc stays on one strict side of this line; that
        // side fixes its outgoing half-edge sector at BOTH crossings.
        let [a, b] = s.crossings();
        let side = |arc| -> Result<_> {
            let p = s.ellipse_arc_station(arc, &Q::new(1.into(), 2.into()))?;
            Ok(
                ((&b[2] - &a[2]) * (&p[3] - &a[3]) - (&b[3] - &a[3]) * (&p[2] - &a[2]))
                    .cmp(&Q::from_integer(0.into())),
            )
        };
        let (left, right) = match (side(0)?, side(1)?) {
            (std::cmp::Ordering::Greater, std::cmp::Ordering::Less) => (ellipse[0], ellipse[1]),
            (std::cmp::Ordering::Less, std::cmp::Ordering::Greater) => (ellipse[1], ellipse[0]),
            _ => return Err(unproven("Unresolved target-chart crossing orientation")),
        };
        for k in 0..2 {
            rotations.push((
                nodes[k],
                vec![
                    SectionUse {
                        edge: axial[k + 1],
                        reversed: false,
                    },
                    SectionUse {
                        edge: left,
                        reversed: k == 1,
                    },
                    SectionUse {
                        edge: axial[k],
                        reversed: true,
                    },
                    SectionUse {
                        edge: right,
                        reversed: k == 1,
                    },
                ],
            ));
        }
    }
    for (wire, (_, w)) in section.interior_wires.iter().enumerate() {
        let n = w.edges().len();
        for edge in 0..n {
            append(
                SectionCurve::InteriorEdge { wire, edge },
                [edge, (edge + 1) % n].map(|vertex| SectionNode::Interior { wire, vertex }),
            );
        }
    }
    for (node, order) in rotations {
        let incident = orders
            .get_mut(&node)
            .ok_or_else(|| unproven("Missing target crossing"))?;
        if incident.len() != 4 || !order.iter().all(|e| incident.contains(e)) {
            return Err(unproven("Invalid crossing incidence"));
        }
        *incident = order;
    }
    let mut used = vec![[false; 2]; edges.len()];
    let mut walks = vec![];
    for edge in 0..edges.len() {
        for reversed in [false, true] {
            let start = SectionUse { edge, reversed };
            if used[edge][usize::from(reversed)] {
                continue;
            }
            let mut walk = Vec::new();
            let mut at = start;
            loop {
                if std::mem::replace(&mut used[at.edge][usize::from(at.reversed)], true) {
                    if at != start {
                        return Err(unproven("Target boundary joins another directed walk"));
                    }
                    break;
                }
                walk.push(at);
                let end = edges[at.edge].ends[usize::from(!at.reversed)];
                let outgoing = &orders[&end];
                if !matches!(outgoing.len(), 2 | 4) {
                    return Err(unproven("Unresolved target boundary valence"));
                }
                let i = outgoing
                    .iter()
                    .position(|u| u.edge == at.edge && u.reversed != at.reversed)
                    .ok_or_else(|| unproven("Missing opposite directed edge"))?;
                at = outgoing[(i + outgoing.len() - 1) % outgoing.len()];
            }
            walks.push(walk);
        }
    }
    Ok(OppositeLoops { edges, walks })
}

/// Store the bounded two-edge regions of a crossing on the second support.
/// Each world edge refers to the same native arc as its source-side use.
pub struct OppositeConicFaces<'a> {
    pub source_patch: &'a CrossingPatch,
    pub topology: CrossingTopology,
    /// Target edge index to original crossing-patch edge index.
    pub source_edges: Vec<usize>,
}

impl ShellSection {
    pub fn opposite_conic_faces(&self, face: usize) -> Result<OppositeConicFaces<'_>> {
        use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
        let (path, owner) = self
            .paths
            .iter()
            .enumerate()
            .find(|(_, p)| {
                p.face == face && matches!(p.path, ShellPathGeometry::CrossingEllipse(_))
            })
            .ok_or_else(|| unproven("Missing crossing path"))?;
        let patch = &self
            .crossing_patches
            .iter()
            .find(|(f, _)| *f == face)
            .ok_or_else(|| unproven("Missing crossing geometry"))?
            .1;
        // Another disconnected component could be a hole in a candidate region.
        if self.cycles.len() != 1
            || !self.interior_wires.is_empty()
            || self.crossing_patches.len() != 1
        {
            return Err(unproven("Additional target components require containment"));
        }
        let ShellPathGeometry::CrossingEllipse(section) = &owner.path else {
            unreachable!()
        };
        let network = self.opposite_boundary_walks()?;
        let mut topology = CrossingTopology {
            vertices: section
                .crossings()
                .each_ref()
                .map(|p| Vertex {
                    point: CrossingVertex::Intersection(p.clone()),
                })
                .to_vec(),
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: patch.topology.tolerance_mm,
        };
        let mut source_edges = Vec::new();
        for walk in &network.walks {
            if walk.len() != 2 {
                continue;
            }
            let mut uses = Vec::new();
            for u in walk {
                if let SectionCurve::CrossingEdge { path: p, edge } = network.edges[u.edge].curve {
                    if p == path {
                        uses.push((edge, u.reversed));
                    }
                }
            }
            if uses.len() != 2 {
                continue;
            }
            let Some(line) = uses.iter().position(|u| u.0 == 1) else {
                continue;
            };
            let (lobe, _) = uses[1 - line];
            if !(3..5).contains(&lobe) {
                continue;
            }
            let [a, b] = section.crossings();
            let p = section.ellipse_arc_station(lobe - 3, &Q::new(1.into(), 2.into()))?;
            let det = (&b[2] - &a[2]) * (&p[3] - &a[3]) - (&b[3] - &a[3]) * (&p[2] - &a[2]);
            if det.cmp(&Q::from_integer(0.into()))
                != if uses[line].1 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            {
                continue;
            }
            let mut coedges = Vec::new();
            for (src, reversed) in uses {
                let id = source_edges
                    .iter()
                    .position(|&e| e == src)
                    .unwrap_or_else(|| {
                        let id = topology.edges.len();
                        topology.edges.push(Edge {
                            vertices: [0, 1],
                            degenerate: false,
                            curve: patch.topology.edges[src].curve.clone(),
                        });
                        source_edges.push(src);
                        id
                    });
                coedges.push(Coedge::new(
                    id,
                    reversed,
                    CrossingProjection::Section {
                        edge: id,
                        support: 1,
                    },
                ));
            }
            let id = topology.loops.len();
            topology.loops.push(Loop { coedges });
            topology.faces.push(Face {
                outer: id,
                surface: patch.opposing_surface.clone(),
                holes: vec![],
            });
        }
        if topology.faces.len() != 2 || source_edges.len() != 3 {
            return Err(unproven(
                "Incomplete pair of bounded conic regions on target",
            ));
        }
        topology.shells.push(Shell {
            closed: false,
            faces: (0..2)
                .map(|face| FaceUse {
                    face,
                    reversed: false,
                })
                .collect(),
        });
        topology.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(OppositeConicFaces {
            source_patch: patch,
            topology,
            source_edges,
        })
    }
}
