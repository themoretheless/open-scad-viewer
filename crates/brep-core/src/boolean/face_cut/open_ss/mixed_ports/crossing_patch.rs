//! Shared-edge topology of a bounded face split by an axial branch and an ellipse.
use super::*;
mod shell;
use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
use std::cmp::Ordering;

#[derive(Clone, Debug)]
pub enum CrossingVertex {
    Source { id: usize, point: [f64; 3] },
    Intersection([Q; 4]),
}
#[derive(Clone, Debug)]
pub enum CrossingEdge {
    Line(usize),
    Ellipse(usize),
    Rim {
        edge: usize,
        curve: nurbs_core::curve::Curve,
        clocks: [[Q; 2]; 2],
    },
}
#[derive(Clone, Debug)]
pub enum CrossingProjection {
    Section {
        edge: usize,
        support: usize,
    },
    Source {
        pcurve: nurbs_core::curve::Curve,
        clocks: [[Q; 2]; 2],
    },
}
pub type CrossingTopology =
    brep_topology::Model<CrossingEdge, crate::Surface, CrossingProjection, CrossingVertex>;
pub struct CrossingPatch {
    source_face: usize,
    pub topology: CrossingTopology,
    subdivided_source: CrossingTopology,
    /// Comparisons against the axial line and ellipse in face order.
    pub regions: [(Ordering, Ordering); 4],
    pub section: ss::AxialConicSection,
    pub opposing_surface: crate::Surface,
}

pub(super) fn crossing_patch(
    rim: &MixedRimPartition<'_, ss::AxialConicSection>,
    face: usize,
    other: &crate::Surface,
    shell_index: usize,
) -> Result<CrossingPatch> {
    let model = rim.model;
    let section = rim.ports[0].owner;
    let ends = section.ends();
    let nodes = section.crossings();
    let mut t = CrossingTopology {
        vertices: [&ends[0], &nodes[0], &nodes[1], &ends[1]]
            .map(|p| Vertex {
                point: CrossingVertex::Intersection(p.clone()),
            })
            .to_vec(),
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: model.tolerance_mm,
    };
    for i in 0..3 {
        t.edges.push(Edge {
            vertices: [i, i + 1],
            curve: CrossingEdge::Line(i),
            degenerate: false,
        });
    }
    for i in 0..2 {
        t.edges.push(Edge {
            vertices: [1, 2],
            curve: CrossingEdge::Ellipse(i),
            degenerate: false,
        });
    }
    let shared = |edge, reversed| {
        Coedge::new(
            edge,
            reversed,
            CrossingProjection::Section { edge, support: 0 },
        )
    };
    let mut originals = std::collections::BTreeMap::new();
    let mut regions = [(Ordering::Equal, Ordering::Equal); 4];
    let mut assigned = [false; 2];
    for (walk, parts) in rim.walks.iter().enumerate() {
        let mut outer = vec![];
        let mut side = None;
        for (i, part) in parts.iter().enumerate() {
            let mut vertices = part.ends.map(|n| match n {
                MixedRimNode::Port(k) => [0, 3][k],
                MixedRimNode::Vertex(id) => *originals.entry(id).or_insert_with(|| {
                    let v = t.vertices.len();
                    t.vertices.push(Vertex {
                        point: CrossingVertex::Source {
                            id,
                            point: model.vertices[id].point,
                        },
                    });
                    v
                }),
            });
            let curve = &model.edges[part.edge].curve;
            let pcurve = &model.loops[rim.ports[0].wire].coedges[part.coedge].pcurve;
            let mut clocks = rim.fragment_edge_parameters(walk, i)?;
            if part.reversed {
                vertices.reverse();
                clocks.reverse();
            }
            let uv = pcurve.domain().map(|x| Q::from_float(x).unwrap());
            let mut world = curve.domain().map(|x| Q::from_float(x).unwrap());
            if part.reversed {
                world.reverse();
            }
            let uv_clocks = clocks.each_ref().map(|range| {
                let mut out = range.each_ref().map(|x| {
                    &uv[0] + (x - &world[0]) * (&uv[1] - &uv[0]) / (&world[1] - &world[0])
                });
                out.sort();
                out
            });
            let id = t.edges.len();
            t.edges.push(Edge {
                vertices,
                degenerate: false,
                curve: CrossingEdge::Rim {
                    edge: part.edge,
                    curve: curve.clone(),
                    clocks,
                },
            });
            outer.push(Coedge::new(
                id,
                part.reversed,
                CrossingProjection::Source {
                    pcurve: pcurve.clone(),
                    clocks: uv_clocks,
                },
            ));
            if matches!(part.ends[1], MixedRimNode::Vertex(_)) {
                let p = pcurve.control_points.last().unwrap();
                let (s, c) = section
                    .region_at([Q::from_float(p[0]).unwrap(), Q::from_float(p[1]).unwrap()])?;
                if s == Ordering::Equal || c != Ordering::Greater || side.is_some_and(|v| v != s) {
                    return Err(unproven(
                        "Rim walk does not bound one exterior conic region",
                    ));
                }
                side = Some(s);
            }
        }
        let side = side.ok_or_else(|| unproven("Missing exterior rim witness"))?;
        let mut lobe = None;
        for i in 0..2 {
            let p = section.ellipse_arc_station(i, &Q::new(1.into(), 2.into()))?;
            if section.region_at([p[0].clone(), p[1].clone()])?.0 == side {
                lobe = Some(i);
            }
        }
        let lobe = lobe.ok_or_else(|| unproven("Missing ellipse arc on rim side"))?;
        if std::mem::replace(&mut assigned[lobe], true) {
            return Err(unproven("Repeated ellipse side"));
        }
        let reverse = walk == 0;
        outer.extend([
            shared(if reverse { 2 } else { 0 }, reverse),
            shared(3 + lobe, reverse),
            shared(if reverse { 0 } else { 2 }, reverse),
        ]);
        let inner = vec![shared(3 + lobe, !reverse), shared(1, reverse)];
        for (uses, oval_side) in [(outer, Ordering::Greater), (inner, Ordering::Less)] {
            let id = t.loops.len();
            regions[id] = (side, oval_side);
            t.loops.push(Loop { coedges: uses });
            t.faces.push(Face {
                surface: model.faces[face].surface.clone(),
                outer: id,
                holes: vec![],
            });
        }
    }
    t.shells.push(Shell {
        closed: false,
        faces: (0..4)
            .map(|face| FaceUse {
                face,
                reversed: false,
            })
            .collect(),
    });
    t.validate_topology_with_vertices(|_| Ok(()))?;
    let subdivided_source = shell::install(rim, &t, face, shell_index)?;
    Ok(CrossingPatch {
        subdivided_source,
        source_face: face,
        topology: t,
        regions,
        section: section.clone(),
        opposing_surface: other.clone(),
    })
}

impl CrossingPatch {
    pub fn subdivided_source(&self) -> &CrossingTopology {
        &self.subdivided_source
    }

    /// Classify all four connected children on the original bounded carrier.
    pub fn material_regions(
        &self,
        source: &Model,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
        tolerance_uv: f64,
        max_proposals: usize,
    ) -> Result<[([Q; 2], bool); 4]> {
        if !(1..=4096).contains(&max_proposals) {
            return Err(invalid("Invalid crossing-face witness budget"));
        }
        let face = source
            .faces
            .get(self.source_face)
            .ok_or_else(|| invalid("Missing original crossing face"))?;
        if face.surface != self.topology.faces[0].surface {
            return Err(unproven("Crossing patch has a different source carrier"));
        }
        let domain = |s: &crate::Surface| {
            [
                [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
                [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
            ]
        };
        rectangular_rim_sides(source, self.source_face, domain(&face.surface))?;
        let bounds = super::shell_section::control_bounds(&face.surface)?;
        let mut matched = 0;
        for (i, f) in target.model().faces.iter().enumerate() {
            if f.surface == self.opposing_surface {
                rectangular_rim_sides(target.model(), i, domain(&f.surface))?;
                matched += 1;
            } else {
                let b = super::shell_section::control_bounds(&f.surface)?;
                if !(0..3).any(|k| b[k][1] < bounds[k][0] || bounds[k][1] < b[k][0]) {
                    return Err(unproven("Another opposing face may cut a crossing region"));
                }
            }
        }
        if matched != 1 {
            return Err(unproven("Expected one bounded opposing carrier"));
        }
        let bounds = domain(&face.surface).map(|d| d.map(|v| Q::from_float(v).unwrap()));
        let mut labels = [const { None }; 4];
        let mut work = 0;
        for level in 1..=12 {
            let n = 1usize << level;
            for i in 1..n {
                for j in 1..n {
                    if i % 2 == 0 && j % 2 == 0 {
                        continue;
                    }
                    if work == max_proposals {
                        return Err(unproven("Crossing material witness budget exhausted"));
                    }
                    work += 1;
                    let uv = std::array::from_fn(|k| {
                        &bounds[k][0]
                            + (&bounds[k][1] - &bounds[k][0]) * Q::new([i, j][k].into(), n.into())
                    });
                    let region = self.section.region_at(uv.clone())?;
                    let Some(id) = self.regions.iter().position(|r| *r == region) else {
                        continue;
                    };
                    if labels[id].is_some() {
                        continue;
                    }
                    if let Some(inside) = target.classify_face_witness(
                        source,
                        self.source_face,
                        &uv,
                        directions,
                        limits,
                        tolerance_uv,
                    )? {
                        labels[id] = Some((uv, inside));
                        if labels.iter().all(Option::is_some) {
                            return Ok(labels.map(Option::unwrap));
                        }
                    }
                }
            }
        }
        Err(unproven(
            "Incomplete crossing region material classification",
        ))
    }
}
