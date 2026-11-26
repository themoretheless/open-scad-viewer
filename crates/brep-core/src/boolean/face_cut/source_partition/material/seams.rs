//! Resolve frontiers on both operands to the same directed physical arcs.
use super::*;
use crate::face_cut::TargetEdge;

impl PartitionMaterial<'_> {
    /// Source edges in the native direction of one opposing section edge.
    pub fn source_chain(&self, target_edge: usize) -> Result<Option<&[usize]>> {
        let edge = self
            .target()
            .edges
            .get(target_edge)
            .ok_or_else(|| unresolved("Missing target edge"))?;
        let TargetEdge::Section { shell, curve } = &edge.curve else {
            return Ok(None);
        };
        self.chains
            .get(&(*shell, *curve))
            .map(|ids| Some(ids.as_slice()))
            .ok_or_else(|| unresolved("Missing physical arc chain for target section"))
    }

    /// Source vertex corresponding to each target section endpoint. All
    /// incident chains must agree, including the four uses at a crossing.
    pub fn shared_vertices(&self) -> Result<BTreeMap<usize, usize>> {
        let mut vertices = BTreeMap::new();
        let mut used = std::collections::BTreeSet::new();
        for (i, e) in self.target().edges.iter().enumerate() {
            let Some(ids) = self.source_chain(i)? else {
                continue;
            };
            if ids.is_empty()
                || ids.iter().any(|&id| !used.insert(id))
                || ids.windows(2).any(|p| {
                    self.source.edges[p[0]].vertices[1] != self.source.edges[p[1]].vertices[0]
                })
            {
                return Err(unresolved("Broken or repeated physical arc chain"));
            }
            for (target, source) in e.vertices.into_iter().zip([
                self.source.edges[ids[0]].vertices[0],
                self.source.edges[*ids.last().unwrap()].vertices[1],
            ]) {
                if vertices
                    .insert(target, source)
                    .is_some_and(|old| old != source)
                {
                    return Err(unresolved(
                        "Target section endpoints disagree on source vertex",
                    ));
                }
            }
        }
        if vertices
            .values()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != vertices.len()
            || self.source.edges.iter().enumerate().any(|(i, e)| {
                used.contains(&i) != matches!(e.curve, Conic { .. } | Regular(MixedEdge::Root(_)))
            })
        {
            return Err(unresolved("Incomplete physical section correspondence"));
        }
        Ok(vertices)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OperandIndex {
    Source(usize),
    Target(usize),
}

/// Indices of the original coedge on an operand or the second UV projection
/// of a shared source arc after expanding a composite target edge.
#[derive(Clone, Copy, Debug)]
pub enum SewnProjection {
    Original { wire: OperandIndex, coedge: usize },
    OpposingArc { source_edge: usize },
}

pub type SewnTopology =
    brep_topology::Model<OperandIndex, crate::Surface, SewnProjection, OperandIndex>;

impl PartitionMaterial<'_> {
    /// Assemble compact edge-connected shells. XOR uses the two ordered
    /// differences so that their touching boundaries retain separate owners.
    /// Body nesting and volume qualification follow shell construction.
    pub fn sew_shells(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
    ) -> Result<Vec<SewnTopology>> {
        let vertices = self.shared_vertices()?;
        if matches!(op, BooleanMaterialOp::Xor) {
            return [BooleanSourceSide::First, BooleanSourceSide::Second]
                .map(|order| {
                    self.sew_selection(
                        self.selected(BooleanMaterialOp::Difference, order),
                        &vertices,
                    )
                })
                .into_iter()
                .collect();
        }
        Ok(vec![
            self.sew_selection(self.selected(op, side), &vertices)?,
        ])
    }

    fn sew_selection(
        &self,
        selection: [Vec<FaceUse>; 2],
        shared: &BTreeMap<usize, usize>,
    ) -> Result<SewnTopology> {
        use OperandIndex::{Source, Target};
        let mut t = SewnTopology {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: self.source.tolerance_mm.max(self.target().tolerance_mm),
        };
        let mut edges = BTreeMap::new();
        let mut vertices = BTreeMap::new();
        let mut faces = Vec::new();
        for (operand, uses) in selection.into_iter().enumerate() {
            for u in uses {
                let f = if operand == 0 {
                    &self.source.faces[u.face]
                } else {
                    &self.target().faces[u.face]
                };
                let mut wires = Vec::new();
                for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                    let mut pieces = Vec::new();
                    if operand == 0 {
                        for (i, c) in self.source.loops[w].coedges.iter().enumerate() {
                            pieces.push((
                                Source(c.edge),
                                c.reversed,
                                SewnProjection::Original {
                                    wire: Source(w),
                                    coedge: i,
                                },
                                c.trim(),
                                c.edge_interval().is_some(),
                            ));
                        }
                    } else {
                        for (i, c) in self.target().loops[w].coedges.iter().enumerate() {
                            if let Some(chain) = self.source_chain(c.edge)? {
                                if c.trim().is_some() {
                                    return Err(unresolved(
                                        "Unexpected trim of compound target arc",
                                    ));
                                }
                                for j in 0..chain.len() {
                                    let id =
                                        chain[if c.reversed { chain.len() - 1 - j } else { j }];
                                    pieces.push((
                                        Source(id),
                                        c.reversed,
                                        SewnProjection::OpposingArc { source_edge: id },
                                        None,
                                        false,
                                    ));
                                }
                            } else {
                                pieces.push((
                                    Target(c.edge),
                                    c.reversed,
                                    SewnProjection::Original {
                                        wire: Target(w),
                                        coedge: i,
                                    },
                                    c.trim(),
                                    c.edge_interval().is_some(),
                                ));
                            }
                        }
                    }
                    let mut coedges = Vec::new();
                    for (key, rev, p, trim, restricted) in pieces {
                        let id = *edges.entry(key).or_insert_with(|| {
                            let (ends, degenerate) = match key {
                                Source(i) => {
                                    let e = &self.source.edges[i];
                                    (e.vertices.map(Source), e.degenerate)
                                }
                                Target(i) => {
                                    let e = &self.target().edges[i];
                                    (
                                        e.vertices.map(|v| {
                                            shared.get(&v).map_or(Target(v), |&s| Source(s))
                                        }),
                                        e.degenerate,
                                    )
                                }
                            };
                            let ends = ends.map(|v| {
                                *vertices.entry(v).or_insert_with(|| {
                                    let id = t.vertices.len();
                                    t.vertices.push(Vertex { point: v });
                                    id
                                })
                            });
                            let id = t.edges.len();
                            t.edges.push(Edge {
                                vertices: ends,
                                degenerate,
                                curve: key,
                            });
                            id
                        });
                        let mut c = Coedge::new(id, rev, p);
                        if let Some(trim) = trim {
                            c = if restricted {
                                c.with_edge_interval(trim)?
                            } else {
                                c.with_trim(trim)?
                            };
                        }
                        coedges.push(c);
                    }
                    wires.push(t.loops.len());
                    t.loops.push(Loop { coedges });
                }
                faces.push(FaceUse {
                    face: t.faces.len(),
                    reversed: u.reversed,
                });
                t.faces.push(Face {
                    surface: f.surface.clone(),
                    outer: wires[0],
                    holes: wires[1..].to_vec(),
                });
            }
        }
        let mut incidence = vec![[None; 2]; t.edges.len()];
        for u in &faces {
            let f = &t.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &t.loops[w].coedges {
                    if incidence[c.edge][usize::from(c.reversed ^ u.reversed)]
                        .replace(u.face)
                        .is_some()
                    {
                        return Err(unresolved("Sewn shell repeats a directed physical edge"));
                    }
                }
            }
        }
        let mut neighbours = vec![Vec::new(); faces.len()];
        for pair in incidence {
            let [Some(a), Some(b)] = pair else {
                return Err(unresolved("Sewn shell has an unmatched physical edge"));
            };
            neighbours[a].push(b);
            neighbours[b].push(a);
        }
        let mut seen = vec![false; faces.len()];
        for start in 0..faces.len() {
            if seen[start] {
                continue;
            }
            let mut queue = vec![start];
            seen[start] = true;
            let mut component = Vec::new();
            while let Some(i) = queue.pop() {
                component.push(faces[i].clone());
                for &j in &neighbours[i] {
                    if !std::mem::replace(&mut seen[j], true) {
                        queue.push(j);
                    }
                }
            }
            t.shells.push(brep_topology::Shell {
                closed: true,
                faces: component,
            });
        }
        t.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(t)
    }
}
