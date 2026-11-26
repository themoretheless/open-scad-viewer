//! Restrict an original planar wall rim to an exterior cap halfspace.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExteriorWallNode {
    Vertex(usize),
    Crossing { edge: usize, parameter: [f64; 2] },
}
#[derive(Debug)]
pub struct ExteriorWallEdge {
    /// None denotes the straight intersection of the two supporting planes.
    pub original_edge: Option<usize>,
    pub ends: [ExteriorWallNode; 2],
}
#[derive(Debug)]
pub struct ExteriorWallPatch {
    pub source_face: usize,
    pub cap_face: usize,
    pub boundary: Vec<ExteriorWallEdge>,
}

impl MixedWallCapAssembly<'_> {
    pub fn exterior_planar_walls(
        &self,
        tolerance: f64,
        cells: usize,
    ) -> Result<Vec<ExteriorWallPatch>> {
        let cap_ids = [self.primary_face, self.opposite_ports[0].face];
        let caps = cap_ids.map(|f| &self.target_model.faces[f].surface);
        let (axis, levels) = (0..3)
            .find_map(|axis| {
                let levels = caps.map(|s| s.control_points[0][0][axis]);
                (levels[0] != levels[1]
                    && caps
                        .iter()
                        .zip(levels)
                        .all(|(s, z)| s.control_points.iter().flatten().all(|p| p[axis] == z)))
                .then_some((axis, levels))
            })
            .ok_or_else(|| unproven("Exterior wall cut requires separated coordinate caps"))?;
        let mut patches = Vec::new();
        for (id, face) in self
            .source_model
            .faces
            .iter()
            .enumerate()
            .filter(|(id, _)| *id != self.source_face)
        {
            if !face.holes.is_empty()
                || !(0..3).any(|k| {
                    face.surface
                        .control_points
                        .iter()
                        .flatten()
                        .all(|p| p[k] == face.surface.control_points[0][0][k])
                })
            {
                return Err(unproven("Exterior wall needs a simple planar rim"));
            }
            let wire = &self.source_model.loops[face.outer];
            for i in 0..2 {
                let z = levels[i];
                let keep = |h: f64| {
                    if levels[i] < levels[1 - i] {
                        h < z
                    } else {
                        h > z
                    }
                };
                let hits = crate::face_domain::face_rim_plane_crossings(
                    self.source_model,
                    id,
                    caps[i],
                    tolerance,
                    cells,
                )?;
                let mut boundary = Vec::new();
                let mut cuts = 0;
                for (j, coedge) in wire.coedges.iter().enumerate() {
                    let edge = &self.source_model.edges[coedge.edge];
                    let mut ends = edge.vertices;
                    if coedge.reversed {
                        ends.reverse();
                    }
                    let h = ends.map(|v| self.source_model.vertices[v].point[axis]);
                    let [a, b] = ends.map(ExteriorWallNode::Vertex);
                    if h.contains(&z) {
                        return Err(unproven("Exterior cut passes through an original vertex"));
                    }
                    let events: Vec<_> = hits.iter().filter(|x| x.coedge == j).collect();
                    // The rim query exhausts the original parameter spans and
                    // rejects unresolved or overlapping events.
                    if coedge.trim().is_some() || events.len() != usize::from(keep(h[0]) != keep(h[1])) {
                        return Err(unproven("Exterior cut needs additional wall events"));
                    }
                    let ends = if let [event] = events.as_slice() {
                        cuts += 1;
                        let cross = ExteriorWallNode::Crossing {
                            edge: coedge.edge,
                            parameter: event.crossing.curve_parameter,
                        };
                        if keep(h[0]) { [a, cross] } else { [cross, b] }
                    } else if keep(h[0]) {
                        [a, b]
                    } else {
                        continue;
                    };
                    boundary.push(ExteriorWallEdge {
                        original_edge: Some(coedge.edge),
                        ends,
                    });
                }
                if boundary.is_empty() {
                    continue;
                }
                if cuts == 2 {
                    let gaps: Vec<_> = (0..boundary.len())
                        .filter(|&j| {
                            boundary[j].ends[1] != boundary[(j + 1) % boundary.len()].ends[0]
                        })
                        .collect();
                    let [j] = gaps.as_slice() else {
                        return Err(unproven("Exterior wall fragments do not form one path"));
                    };
                    let ends = [
                        boundary[*j].ends[1],
                        boundary[(*j + 1) % boundary.len()].ends[0],
                    ];
                    if !ends
                        .iter()
                        .all(|p| matches!(p, ExteriorWallNode::Crossing { .. }))
                    {
                        return Err(unproven("Exterior section misses a wall crossing"));
                    }
                    boundary.insert(
                        *j + 1,
                        ExteriorWallEdge {
                            original_edge: None,
                            ends,
                        },
                    );
                } else if cuts != 0 {
                    return Err(unproven("Exterior wall needs multiple section intervals"));
                }
                patches.push(ExteriorWallPatch {
                    source_face: id,
                    cap_face: cap_ids[i],
                    boundary,
                });
            }
        }
        Ok(patches)
    }
}
