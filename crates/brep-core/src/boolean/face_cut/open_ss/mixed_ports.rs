//! Bind an algebraic SS station to a bounded face without rounding the root.
use super::*;
use num_rational::BigRational as Q;
use nurbs_core::surface::Axis;

#[derive(Debug)]
pub struct MixedPort<'a, Owner = ss::QualifiedSeparatedSsBranches> {
    pub owner: &'a Owner,
    pub support: usize,
    pub last: bool,
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    pub edge_parameter: [Q; 2],
}

/// Resolve the endpoint on a full, original isoparametric edge. All competing
/// coedges must be excluded, including the rims of holes.
pub fn bind_mixed_port<'a>(
    model: &Model,
    face: usize,
    owner: &'a ss::QualifiedSeparatedSsBranches,
    support: usize,
    last: bool,
    refinements: usize,
) -> Result<MixedPort<'a>> {
    model.validate()?;
    let surface = match support {
        0 => owner.source().first(),
        1 => owner.source().second(),
        _ => return Err(invalid("Invalid mixed SS support")),
    };
    let bounds = owner.open_parameter_bounds_at(if last { 1. } else { 0. }, refinements)?;
    bind_port_bounds(model, face, owner, surface, support, last, &bounds)
}

fn bind_port_bounds<'a, Owner>(
    model: &Model, face: usize, owner: &'a Owner, surface: &nurbs_core::surface::Surface,
    support: usize, last: bool, bounds: &[[Q; 2]; 4],
) -> Result<MixedPort<'a, Owner>> {
    let f = model
        .faces
        .get(face)
        .ok_or_else(|| invalid("Missing mixed SS face"))?;
    if &f.surface != surface {
        return Err(invalid("Mixed SS carrier differs from the selected face"));
    }
    let uv = &bounds[2 * support..2 * support + 2];
    let mut hit = None;
    for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
        for (coedge, c) in model.loops[wire].coedges.iter().enumerate() {
            let curve = &c.pcurve;
            if curve.weights.iter().all(|w| *w > 0.)
                && (0..2).any(|k| {
                    let points = &curve.control_points;
                    points
                        .iter()
                        .all(|p| Q::from_float(p[k]).is_some_and(|v| v < uv[k][0]))
                        || points
                            .iter()
                            .all(|p| Q::from_float(p[k]).is_some_and(|v| v > uv[k][1]))
                })
            {
                continue;
            }
            let edge = &model.edges[c.edge];
            if curve.degree != 1
                || curve.periodic
                || curve.control_points.len() != 2
                || curve.weights[0] != curve.weights[1]
                || c.trim().is_some()
                || edge.degenerate
            {
                return Err(unproven("Unresolved mixed SS boundary candidate"));
            }
            let p = &curve.control_points[0];
            let q = &curve.control_points[1];
            let fixed = (0..2)
                .find(|&k| {
                    p[k] == q[k]
                        && Q::from_float(p[k]).as_ref() == Some(&uv[k][0])
                        && uv[k][0] == uv[k][1]
                })
                .ok_or_else(|| unproven("Mixed SS endpoint lacks exact rim incidence"))?;
            let varying = 1 - fixed;
            let axis = if fixed == 0 { Axis::U } else { Axis::V };
            let domain = edge.curve.domain();
            let ends = if c.reversed {
                [q[varying], p[varying]]
            } else {
                [p[varying], q[varying]]
            };
            let iso = surface.iso(axis, p[fixed])?;
            let reverse_clock = ends == [domain[1], domain[0]];
            let native_curve = if reverse_clock { iso.reverse()? } else { iso };
            if native_curve != edge.curve
                || (!reverse_clock && ends != domain)
                || !Q::from_float(domain[0]).is_some_and(|v| v < uv[varying][0])
                || !Q::from_float(domain[1]).is_some_and(|v| v > uv[varying][1])
                || hit.is_some()
            {
                return Err(unproven(
                    "Mixed SS port needs one verified original edge interior",
                ));
            }
            hit = Some(MixedPort {
                owner,
                support,
                last,
                wire,
                coedge,
                edge: c.edge,
                edge_parameter: if reverse_clock {
                    let sum = Q::from_float(domain[0]).unwrap() + Q::from_float(domain[1]).unwrap();
                    [&sum - &uv[varying][1], &sum - &uv[varying][0]]
                } else {
                    uv[varying].clone()
                },
            });
        }
    }
    hit.ok_or_else(|| unproven("Mixed SS port outside face rims"))
}

/// End of a directed fragment, retaining either an original model vertex
/// or one of the two algebraic stations in the returned port array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedRimNode {
    Vertex(usize),
    Port(usize),
}

#[derive(Debug)]
pub struct MixedRimFragment {
    pub coedge: usize,
    pub edge: usize,
    pub reversed: bool,
    pub ends: [MixedRimNode; 2],
}

/// Walk i starts at port i and ends at the opposite port. Both walks
/// follow the original loop orientation and together consume the entire rim.
#[derive(Debug)]
pub struct MixedRimPartition<'a, Owner = ss::QualifiedSeparatedSsBranches> {
    pub model: &'a Model,
    pub ports: [MixedPort<'a, Owner>; 2],
    pub walks: [Vec<MixedRimFragment>; 2],
}

impl<Owner> MixedRimPartition<'_, Owner> {
    /// Original 3D-edge clock enclosures at the directed start and end of a
    /// retained rim fragment. A reversed use has decreasing clock values.
    pub fn fragment_edge_parameters(&self, walk: usize, fragment: usize) -> Result<[[Q; 2]; 2]> {
        let part = self.walks.get(walk).and_then(|parts| parts.get(fragment))
            .ok_or_else(|| invalid("Missing rim fragment"))?;
        let edge = &self.model.edges[part.edge];
        let bound = |node: MixedRimNode, end: usize| -> Result<[Q; 2]> {
            match node {
                MixedRimNode::Port(i) => Ok(self.ports[i].edge_parameter.clone()),
                MixedRimNode::Vertex(v) => {
                    let k = if part.reversed { 1 - end } else { end };
                    if edge.vertices[k] != v { return Err(unproven("Rim endpoint vertex changed")); }
                    let t = Q::from_float(edge.curve.domain()[k]).ok_or_else(|| invalid("Invalid edge clock"))?;
                    Ok([t.clone(), t])
                }
            }
        };
        let a = bound(part.ends[0], 0)?;
        let b = bound(part.ends[1], 1)?;
        if !(if part.reversed { b[1] < a[0] } else { a[1] < b[0] }) {
            return Err(unproven("Rim fragment edge clock order is unresolved"));
        }
        Ok([a,b])
    }
}

pub fn partition_mixed_rim<'a>(
    model: &'a Model,
    face: usize,
    owner: &'a ss::QualifiedSeparatedSsBranches,
    support: usize,
    refinements: usize,
) -> Result<MixedRimPartition<'a>> {
    let ports = [
        bind_mixed_port(model, face, owner, support, false, refinements)?,
        bind_mixed_port(model, face, owner, support, true, refinements)?,
    ];
    partition_bound_rim(model, ports)
}

/// Bind a qualified piecewise intersection to the original bounded face.
/// Both returned rim walks are directed in the original loop orientation.
pub fn partition_oriented_path_rim<'a>(
    model: &'a Model, face: usize, path: &'a ss::OrientedOpenFiberPath, support: usize,
) -> Result<MixedRimPartition<'a, ss::OrientedOpenFiberPath>> {
    model.validate()?;
    let source = path.ports()[0].source();
    let surface = match support {
        0 => source.first(),
        1 => source.second(),
        _ => return Err(invalid("Invalid SS path support")),
    };
    let bind = |last| {
        let (span, fraction) = if last { (path.spans().len() - 1, 1.) } else { (0, 0.) };
        let uv = path.parameter_station(span, fraction, Default::default())?;
        let bounds = uv.map(|r| r.map(|value| Q::from_float(value).expect("finite certified root bounds")));
        bind_port_bounds(model, face, path, surface, support, last, &bounds)
    };
    partition_bound_rim(model, [bind(false)?, bind(true)?])
}

/// Incidence of the two child contours after cutting a complete rectangular
/// face along one boundary-to-boundary path. Other intersection components
/// and Boolean material selection are handled by the surrounding arrangement.
pub struct OrientedPathFaceContours<'a> {
    source_face: usize,
    rim: MixedRimPartition<'a, ss::OrientedOpenFiberPath>,
    path_edges: Vec<ss::OriginalSsRootEdge>,
    contours: [Vec<OrientedPathBoundaryUse>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrientedPathBoundaryUse {
    /// Follows the original coedge, including its direction on the world edge.
    Rim { walk: usize, fragment: usize },
    /// Direction relative to the stored directed intersection edge.
    Path { edge: usize, reversed: bool },
    Oval { edge: usize, reversed: bool },
}

pub fn oriented_path_face_contours<'a>(
    model: &'a Model, face: usize, path: &'a ss::OrientedOpenFiberPath, support: usize,
    limits: ss::OriginalSsCurveLimits,
) -> Result<OrientedPathFaceContours<'a>> {
    let rim = partition_oriented_path_rim(model, face, path, support)?;
    let surface = &model.faces[face].surface;
    let domain = [
        [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]],
        [surface.knots_v[surface.degree_v], surface.knots_v[surface.control_points[0].len()]],
    ];
    rectangular_rim_sides(model, face, domain)?;
    let path_edges = path.root_edges(limits)?;
    let contours = std::array::from_fn(|walk| {
        let mut uses: Vec<_> = (0..rim.walks[walk].len())
            .map(|fragment| OrientedPathBoundaryUse::Rim { walk, fragment }).collect();
        let reversed = walk == 0;
        uses.extend((0..path_edges.len()).map(|index| OrientedPathBoundaryUse::Path {
            edge: if reversed { path_edges.len() - 1 - index } else { index }, reversed,
        }));
        uses
    });
    Ok(OrientedPathFaceContours { source_face: face, rim, path_edges, contours })
}

mod oriented_regions;
mod shell_section;
mod opposite_loops;
mod opposite_layout;
pub use opposite_layout::{TargetTopology,TargetEdge,TargetProjection,TargetVertex, discover_opposite_layout,QualifiedTargetCut,OppositeLayout,PlacedSection};
pub use opposite_loops::{OppositeConicFaces,OppositeLoops,SectionCurve,SectionNode,SectionEdge,SectionUse};
mod crossing_patch;
pub use crossing_patch::{CrossingPatch,CrossingTopology,CrossingVertex,CrossingEdge,CrossingProjection};
pub use shell_section::{discover_shell_section, ShellPathGeometry, ShellSection, ShellSectionPath};
pub use oriented_regions::{subdivide_face_with_ss_material, PathRegionMaterial, OrientedPathDaughter, OrientedPathDaughters};

fn partition_bound_rim<'a, Owner>(model: &'a Model, ports: [MixedPort<'a, Owner>; 2])
    -> Result<MixedRimPartition<'a, Owner>> {
    use MixedRimNode::{Port, Vertex};
    if ports[0].wire != ports[1].wire {
        return Err(unproven("Mixed SS arc connects different boundary loops"));
    }
    let wire = &model.loops[ports[0].wire];
    let mut fragments = Vec::with_capacity(wire.coedges.len() + 2);
    for (index, c) in wire.coedges.iter().enumerate() {
        let mut cuts: Vec<_> = (0..2).filter(|&i| ports[i].coedge == index).collect();
        if cuts.len() == 2 {
            let [a, b] = &ports.each_ref().map(|p| &p.edge_parameter);
            let ascending = if a[1] < b[0] {
                true
            } else if b[1] < a[0] {
                false
            } else {
                return Err(unproven("Unresolved order of mixed SS ports on one edge"));
            };
            if ascending == c.reversed {
                cuts.reverse();
            }
        }
        let vertices = model.edges[c.edge].vertices;
        let mut start = Vertex(vertices[usize::from(c.reversed)]);
        for end in cuts
            .into_iter()
            .map(Port)
            .chain(std::iter::once(Vertex(vertices[usize::from(!c.reversed)])))
        {
            fragments.push(MixedRimFragment {
                coedge: index,
                edge: c.edge,
                reversed: c.reversed,
                ends: [start, end],
            });
            start = end;
        }
    }
    if fragments
        .iter()
        .zip(fragments.iter().cycle().skip(1))
        .any(|(a, b)| a.ends[1] != b.ends[0])
    {
        return Err(unproven("Mixed SS rim has inconsistent vertex incidence"));
    }
    let position = |frags: &[MixedRimFragment], port| {
        frags
            .iter()
            .position(|f| f.ends[0] == Port(port))
            .ok_or_else(|| unproven("Missing mixed SS rim port"))
    };
    let start = position(&fragments, 0)?;
    fragments.rotate_left(start);
    let split = position(&fragments, 1)?;
    let second = fragments.split_off(split);
    Ok(MixedRimPartition {
        model,
        ports,
        walks: [fragments, second],
    })
}

/// Two outer boundary walks each closed by the shared open branch. Walk i
/// returns along that branch from Port(1-i) to Port(i). The interior wire
/// bounds a third region and is a hole in the indicated outer region.
pub struct MixedFaceContours<'a> {
    source_face: usize,
    rim: MixedRimPartition<'a>,
    hole_in_walk: usize,
    interior: ss::OriginalSsRootWire,
    uv_ports: Vec<[f64; 2]>,
}

fn rectangular_rim_sides(
    model: &Model,
    face: usize,
    domain: [[f64; 2]; 2],
) -> Result<[[Option<usize>; 2]; 2]> {
    let f = &model.faces[face];
    let coedges = &model.loops[f.outer].coedges;
    if !f.holes.is_empty() || coedges.len() != 4 {
        return Err(unproven(
            "Expected an untrimmed rectangular face without holes",
        ));
    }
    let mut sides = [[None; 2]; 2];
    for (i, c) in coedges.iter().enumerate() {
        let curve = &c.pcurve;
        if curve.degree != 1
            || curve.periodic
            || curve.control_points.len() != 2
            || c.trim().is_some()
        {
            return Err(unproven("Mixed face boundary is not a full UV rectangle"));
        }
        let p = &curve.control_points[0];
        let q = &curve.control_points[1];
        let fixed = (0..2)
            .find(|&k| p[k] == q[k])
            .ok_or_else(|| unproven("Mixed face requires an axial UV boundary"))?;
        let end = domain[fixed]
            .iter()
            .position(|&v| v == p[fixed])
            .ok_or_else(|| unproven("Mixed face edge outside natural boundary"))?;
        let varying = 1 - fixed;
        let span = [p[varying].min(q[varying]), p[varying].max(q[varying])];
        let next = &coedges[(i + 1) % 4].pcurve.control_points[0];
        if span != domain[varying] || q != next || sides[fixed][end].replace(i).is_some() {
            return Err(unproven("Incomplete or repeated mixed face boundary"));
        }
    }
    Ok(sides)
}

pub fn mixed_face_contours<'a>(
    model: &'a Model,
    face: usize,
    owner: &'a ss::QualifiedSeparatedSsBranches,
    support: usize,
    refinements: usize,
) -> Result<MixedFaceContours<'a>> {
    let rim = partition_mixed_rim(model, face, owner, support, refinements)?;
    if owner.closed_branches().branches().len() != 1 {
        return Err(unproven("Mixed face contours require one interior cycle"));
    }
    let (axis, shore, domain) = owner.closed_shore(support)?;
    let sides = rectangular_rim_sides(model, face, domain)?;
    let transverse = sides[1 - axis];
    if rim.ports[0].coedge == rim.ports[1].coedge
        || !rim
            .ports
            .iter()
            .all(|p| transverse.contains(&Some(p.coedge)))
    {
        return Err(unproven(
            "Mixed SS arc must span opposite transverse boundaries",
        ));
    }
    let hole_in_walk = rim
        .walks
        .iter()
        .position(|walk| {
            walk.iter()
                .any(|part| Some(part.coedge) == sides[axis][shore])
        })
        .ok_or_else(|| unproven("Closed SS shore missing from boundary walks"))?;
    let cycle = ss::order_closed_fiber_cycle(owner.closed_branches(), 0, Default::default())?;
    let uv_ports = cycle
        .ports()
        .iter()
        .map(|p| {
            let uv = p.parameter_bounds();
            std::array::from_fn(|k| {
                let [a, b] = uv[2 * support + k];
                a * 0.5 + b * 0.5
            })
        })
        .collect();
    let interior = cycle.to_root_wire(Default::default())?;
    interior.reverify()?;
    Ok(MixedFaceContours {
        source_face: face,
        rim,
        hole_in_walk,
        interior,
        uv_ports,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedFaceRegion {
    OuterWalk(usize),
    InteriorCycle,
}

impl<'a> MixedFaceContours<'a> {
    pub fn rim(&self) -> &MixedRimPartition<'a> {
        &self.rim
    }
    pub fn hole_in_walk(&self) -> usize {
        self.hole_in_walk
    }
    pub fn interior(&self) -> &ss::OriginalSsRootWire {
        &self.interior
    }

    /// Classify an interior UV witness in the three regions of the arrangement.
    pub fn region_at(&self, uv: [f64; 2], refinements: usize) -> Result<MixedFaceRegion> {
        let port = &self.rim.ports[0];
        let owner = port.owner;
        let (axis, shore, domain) = owner.closed_shore(port.support)?;
        if !(0..2).all(|k| domain[k][0] < uv[k] && uv[k] < domain[k][1]) {
            return Err(unproven(
                "Mixed face witness must be inside the original rectangle",
            ));
        }
        let clock = 2 * port.support + 1 - axis;
        let a = owner.open_parameter_bounds_at(0., 0)?;
        let b = owner.open_parameter_bounds_at(1., 0)?;
        if a[clock][0] != a[clock][1] || b[clock][0] != b[clock][1] || a[clock] == b[clock] {
            return Err(unproven(
                "Mixed face witness lacks an invertible graph clock",
            ));
        }
        let value =
            Q::from_float(uv[1 - axis]).ok_or_else(|| invalid("Invalid mixed face clock"))?;
        let fraction = (value - &a[clock][0]) / (&b[clock][0] - &a[clock][0]);
        let bounds = owner.open_parameter_bounds(&fraction, refinements)?;
        let root = &bounds[2 * port.support + axis];
        let transverse =
            Q::from_float(uv[axis]).ok_or_else(|| invalid("Invalid mixed face coordinate"))?;
        let side = if transverse < root[0] {
            0
        } else if transverse > root[1] {
            1
        } else {
            return Err(unproven("Mixed face witness overlaps open branch"));
        };
        if side != shore {
            return Ok(MixedFaceRegion::OuterWalk(1 - self.hole_in_walk));
        }
        let winding =
            ss::qualify_original_ss_winding(&self.interior, port.support, uv, Default::default())?;
        Ok(if winding.winding() == 0 {
            MixedFaceRegion::OuterWalk(self.hole_in_walk)
        } else {
            MixedFaceRegion::InteriorCycle
        })
    }
}

/// Edge indices address the immutable geometry held by this arrangement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedBoundaryEdge {
    Rim { walk: usize, fragment: usize },
    OpenArc,
    Oval(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixedBoundaryUse {
    pub edge: MixedBoundaryEdge,
    pub reversed: bool,
}

pub struct MixedDaughterFace {
    pub region: MixedFaceRegion,
    pub outer: Vec<MixedBoundaryUse>,
    pub holes: Vec<Vec<MixedBoundaryUse>>,
}

pub struct MixedDaughterFaces<'a> {
    interior_witness: [f64; 2],
    pub contours: MixedFaceContours<'a>,
    pub faces: [MixedDaughterFace; 3],
}

fn root_wire_witness(wire: &ss::OriginalSsRootWire, support: usize) -> Result<(i32, [f64; 2])> {
    let ports = wire
        .edges()
        .iter()
        .map(|e| {
            let uv = e.start().point().enclose(Default::default())?.uv;
            Ok(std::array::from_fn(|k| {
                0.5 * uv[2 * support + k][0] + 0.5 * uv[2 * support + k][1]
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    interior_witness(wire, support, &ports)
}

fn interior_witness(
    wire: &ss::OriginalSsRootWire,
    support: usize,
    ports: &[[f64; 2]],
) -> Result<(i32, [f64; 2])> {
    let mut proposals = Vec::new();
    for axis in 0..2 {
        let other = 1 - axis;
        let min = ports.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
        let max = ports
            .iter()
            .map(|p| p[axis])
            .fold(f64::NEG_INFINITY, f64::max);
        for fraction in [0.5, 0.25, 0.75, 0.125, 0.375, 0.625, 0.875] {
            let level = min * (1. - fraction) + max * fraction;
            let mut hits = Vec::new();
            for (a, b) in ports.iter().zip(ports.iter().cycle().skip(1)) {
                if (a[axis] <= level) == (b[axis] <= level) {
                    continue;
                }
                let t = (level - a[axis]) / (b[axis] - a[axis]);
                hits.push(a[other] * (1. - t) + b[other] * t);
            }
            hits.sort_by(f64::total_cmp);
            for pair in hits.chunks_exact(2) {
                let mut uv = [level; 2];
                uv[other] = 0.5 * pair[0] + 0.5 * pair[1];
                if uv[other] > pair[0] && uv[other] < pair[1] {
                    let lo = ports.iter().map(|p| p[other]).fold(f64::INFINITY, f64::min);
                    let hi = ports
                        .iter()
                        .map(|p| p[other])
                        .fold(f64::NEG_INFINITY, f64::max);
                    proposals.push(((pair[1] - pair[0]) / (hi - lo), uv));
                }
            }
        }
    }
    proposals.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, uv) in proposals.into_iter().take(32) {
        let proof = ss::qualify_original_ss_winding(wire, support, uv, Default::default());
        match proof {
            Ok(p) if p.winding().abs() == 1 => {
                return Ok((p.winding(), uv));
            }
            Err(e) if e.code == "NURBS_RESOURCE_LIMIT" => return Err(e.into()),
            _ => {}
        }
    }
    Err(unproven(
        "Could not certify an interior UV witness for the closed SS branch",
    ))
}

impl<'a> MixedFaceContours<'a> {
    /// Chords through the certified port boxes only propose witnesses. The
    /// original curved wire supplies the signed winding used for admission.
    pub fn into_faces_automatic(self) -> Result<MixedDaughterFaces<'a>> {
        let (winding, uv) =
            interior_witness(&self.interior, self.rim.ports[0].support, &self.uv_ports)?;
        Ok(self.faces_with_orientation(winding, uv))
    }

    /// Materialize loops on the source surface. One verified interior witness
    /// fixes the orientation of the oval as a face boundary and as a hole.
    pub fn into_faces(self, interior_witness: [f64; 2]) -> Result<MixedDaughterFaces<'a>> {
        let support = self.rim.ports[0].support;
        let winding = ss::qualify_original_ss_winding(
            &self.interior,
            support,
            interior_witness,
            Default::default(),
        )?
        .winding();
        if winding.abs() != 1 {
            return Err(unproven(
                "Daughter face needs a witness strictly inside its oval",
            ));
        }
        Ok(self.faces_with_orientation(winding, interior_witness))
    }

    fn faces_with_orientation(
        self,
        winding: i32,
        interior_witness: [f64; 2],
    ) -> MixedDaughterFaces<'a> {
        let oval = |reverse: bool| {
            let n = self.interior.edges().len();
            (0..n)
                .map(|i| MixedBoundaryUse {
                    edge: MixedBoundaryEdge::Oval(if reverse { n - 1 - i } else { i }),
                    reversed: reverse,
                })
                .collect::<Vec<_>>()
        };
        let outer = |i: usize| {
            let mut uses: Vec<_> = self.rim.walks[i]
                .iter()
                .enumerate()
                .map(|(fragment, f)| MixedBoundaryUse {
                    edge: MixedBoundaryEdge::Rim { walk: i, fragment },
                    reversed: f.reversed,
                })
                .collect();
            uses.push(MixedBoundaryUse {
                edge: MixedBoundaryEdge::OpenArc,
                reversed: i == 0,
            });
            MixedDaughterFace {
                region: MixedFaceRegion::OuterWalk(i),
                outer: uses,
                holes: if self.hole_in_walk == i {
                    vec![oval(winding > 0)]
                } else {
                    vec![]
                },
            }
        };
        let faces = [
            outer(0),
            outer(1),
            MixedDaughterFace {
                region: MixedFaceRegion::InteriorCycle,
                outer: oval(winding < 0),
                holes: vec![],
            },
        ];
        MixedDaughterFaces {
            interior_witness,
            contours: self,
            faces,
        }
    }
}

/// Replacement chain on a neighbour of the partitioned face. Each pair
/// indexes the SAME original-edge fragment in the daughter's rim walks.
#[derive(Debug)]
pub struct MixedNeighbourUse {
    pub face: usize,
    pub wire: usize,
    pub coedge: usize,
    pub reversed: bool,
    pub fragments: Vec<(usize, usize)>,
}

mod wall_ports;
pub use wall_ports::{MixedNeighbourPort, MixedPortPlane, MixedRoofEdge, MixedTrimmedShell, MixedTrimmedShellFace, MixedShellSegment, MixedShellCurve, MixedShellVertex, ExteriorWallPatch, ExteriorWallNode, ExteriorWallEdge, MixedUncutWall, MixedRoofAnnulus, MixedRoofStrip, MixedOppositeCap, MixedWallCapAssembly, MixedWallCapJoin, MixedWallPartition, WallEdgeUse, WallNode, MixedWallIntervals, MixedWallCrossing};

impl MixedDaughterFaces<'_> {
    pub fn neighbouring_rims(&self, shell: usize) -> Result<Vec<MixedNeighbourUse>> {
        self.contours.rim().neighbouring_rims(shell)
    }
}

impl<Owner> MixedRimPartition<'_, Owner> {
    pub fn neighbouring_rims(&self, shell: usize) -> Result<Vec<MixedNeighbourUse>> {
        let rim = self;
        let m = rim.model;
        let shell = m
            .shells
            .get(shell)
            .filter(|s| s.closed)
            .ok_or_else(|| unproven("Mixed rim adjacency requires a closed shell"))?;
        let wire = rim.ports[0].wire;
        let mut parents = shell
            .faces
            .iter()
            .filter(|fu| m.faces[fu.face].outer == wire);
        let parent = parents
            .next()
            .ok_or_else(|| unproven("Mixed rim is absent from selected shell"))?;
        if parents.next().is_some() {
            return Err(unproven("Repeated mixed rim parent"));
        }
        let mut result = Vec::new();
        for (ci, c) in m.loops[wire].coedges.iter().enumerate() {
            let mut uses = Vec::new();
            for fu in &shell.faces {
                let f = &m.faces[fu.face];
                for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                    for (j, other) in m.loops[w].coedges.iter().enumerate() {
                        if other.edge == c.edge && !(w == wire && ci == j && fu.face == parent.face)
                        {
                            uses.push((fu, w, j, other));
                        }
                    }
                }
            }
            let [(fu, w, j, other)] = uses.as_slice() else {
                return Err(unproven("Mixed edge needs one shell neighbour"));
            };
            if (parent.reversed ^ c.reversed) == (fu.reversed ^ other.reversed)
                || other.trim().is_some()
            {
                return Err(unproven(
                    "Mixed edge neighbour needs an opposite full edge use",
                ));
            }
            // Follow explicit shared nodes. Walk order can wrap at either port.
            let mut pending: Vec<_> = rim
                .walks
                .iter()
                .enumerate()
                .flat_map(|(i, walk)| {
                    walk.iter()
                        .enumerate()
                        .filter(move |(_, f)| f.coedge == ci)
                        .map(move |(j, f)| ((i, j), f))
                })
                .collect();
            let vertices = m.edges[c.edge].vertices;
            let mut at = MixedRimNode::Vertex(vertices[usize::from(other.reversed)]);
            let end = MixedRimNode::Vertex(vertices[usize::from(!other.reversed)]);
            let from = usize::from(other.reversed != c.reversed);
            let mut fragments = Vec::new();
            while !pending.is_empty() {
                let k = pending
                    .iter()
                    .position(|(_, f)| f.ends[from] == at)
                    .ok_or_else(|| unproven("Mixed neighbour fragment chain is disconnected"))?;
                let (id, f) = pending.remove(k);
                at = f.ends[1 - from];
                fragments.push(id);
            }
            if at != end {
                return Err(unproven("Mixed neighbour ends at wrong vertex"));
            }
            result.push(MixedNeighbourUse {
                face: fu.face,
                wire: *w,
                coedge: *j,
                reversed: other.reversed,
                fragments,
            });
        }
        Ok(result)
    }
}

/// Geometry references in a shell after replacement of a single face by
/// its three mixed SS regions. Original edges reference the source model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MixedShellEdge {
    Original(usize),
    Fragment(usize, usize),
    OpenArc,
    ClosedArc(usize),
}

pub struct MixedShellFace {
    pub source_face: usize,
    pub daughter: Option<usize>,
    /// Outer loop followed by holes; uses follow the shell face orientation.
    pub loops: Vec<Vec<(MixedShellEdge, bool)>>,
}

pub struct MixedSplitShell<'a> {
    pub geometry: MixedDaughterFaces<'a>,
    pub faces: Vec<MixedShellFace>,
}

impl<'a> MixedDaughterFaces<'a> {
    /// Replace the parent face and splice the same fragments into the adjacent
    /// loops. Every regular edge must occur twice with opposed orientation.
    pub fn into_shell(self, shell: usize) -> Result<MixedSplitShell<'a>> {
        let neighbours = self.neighbouring_rims(shell)?;
        let rim = self.contours.rim();
        let model = rim.model;
        let mut faces = Vec::new();
        let mut incidence = std::collections::BTreeMap::<MixedShellEdge, [usize; 2]>::new();
        for fu in &model.shells[shell].faces {
            let f = &model.faces[fu.face];
            let mut append = |daughter, mut loops: Vec<Vec<(MixedShellEdge, bool)>>| {
                for w in &mut loops {
                    if fu.reversed {
                        w.reverse();
                    }
                    for (edge, reverse) in w {
                        *reverse ^= fu.reversed;
                        incidence.entry(*edge).or_default()[usize::from(*reverse)] += 1;
                    }
                }
                faces.push(MixedShellFace {
                    source_face: fu.face,
                    daughter,
                    loops,
                });
            };
            if f.outer == rim.ports[0].wire {
                for (index, d) in self.faces.iter().enumerate() {
                    let loops = std::iter::once(&d.outer)
                        .chain(&d.holes)
                        .map(|w| {
                            w.iter()
                                .map(|u| {
                                    let e = match u.edge {
                                        MixedBoundaryEdge::Rim { walk, fragment } => {
                                            MixedShellEdge::Fragment(walk, fragment)
                                        }
                                        MixedBoundaryEdge::OpenArc => MixedShellEdge::OpenArc,
                                        MixedBoundaryEdge::Oval(i) => MixedShellEdge::ClosedArc(i),
                                    };
                                    (e, u.reversed)
                                })
                                .collect()
                        })
                        .collect();
                    append(Some(index), loops);
                }
            } else {
                let mut loops = Vec::new();
                for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                    let mut out = Vec::new();
                    for (j, c) in model.loops[wire].coedges.iter().enumerate() {
                        if let Some(n) = neighbours
                            .iter()
                            .find(|n| n.face == fu.face && n.wire == wire && n.coedge == j)
                        {
                            out.extend(
                                n.fragments
                                    .iter()
                                    .map(|&(i, k)| (MixedShellEdge::Fragment(i, k), n.reversed)),
                            );
                        } else {
                            if model.edges[c.edge].degenerate {
                                return Err(unproven(
                                    "Mixed split shell needs regular source edges",
                                ));
                            }
                            out.push((MixedShellEdge::Original(c.edge), c.reversed));
                        }
                    }
                    loops.push(out);
                }
                append(None, loops);
            }
        }
        if incidence.values().any(|n| *n != [1, 1]) {
            return Err(unproven(
                "Mixed split shell has an open or nonmanifold edge",
            ));
        }
        Ok(MixedSplitShell {
            geometry: self,
            faces,
        })
    }
}

impl MixedDaughterFaces<'_> {
    /// Front side of the other oriented carrier for both walks and the oval.
    /// The regular closed cycle separates its inside from the surrounding
    /// walk. Crossing the simple open arc flips the sign once more.
    pub fn positive_sides(&self, other_face_reversed: bool) -> Result<[bool; 3]> {
        let port = &self.contours.rim.ports[0];
        let inside = port
            .owner
            .on_positive_side_of_other(port.support, self.interior_witness)?
            ^ other_face_reversed;
        let mut sides = [inside; 3];
        sides[self.contours.hole_in_walk] = !inside;
        Ok(sides)
    }
}

/// Every Bernstein basis function is positive in the interior of a single
/// clamped span. A touching control hull is therefore separable if at least
/// one control lies strictly on the source side of the separating plane.
fn interior_hull_misses(
    source: &nurbs_core::surface::Surface,
    other: &nurbs_core::surface::Surface,
) -> bool {
    let bezier = !source.periodic_u
        && !source.periodic_v
        && [
            (source.degree_u, &source.knots_u),
            (source.degree_v, &source.knots_v),
        ]
        .iter()
        .all(|(d, k)| {
            k.len() == 2 * (d + 1)
                && k[..=*d].iter().all(|x| *x == k[*d])
                && k[d + 1..].iter().all(|x| *x == k[d + 1])
        });
    (0..3).any(|k| {
        let range = |s: &nurbs_core::surface::Surface| {
            s.control_points
                .iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| {
                    [a.min(p[k]), b.max(p[k])]
                })
        };
        let [lo, hi] = range(source);
        let [a, b] = range(other);
        hi < a || lo > b || (bezier && lo < hi && (hi == a || lo == b))
    })
}

fn additional_solid_faces(
    source: &nurbs_core::surface::Surface,
    target: &crate::closed_solid::QualifiedClosedSolid,
    target_face: usize,
    distance_cells: usize,
) -> Result<Vec<usize>> {
    let mut additional = Vec::new();
    let m = target.model();
    let [body] = m.bodies.as_slice() else {
        return Err(unproven("Need one qualified target body"));
    };
    let mut uses = 0;
    for shell in std::iter::once(&body.outer_shell).chain(&body.inner_shells) {
        for f in &m.shells[*shell].faces {
            if f.face == target_face {
                uses += 1;
            } else if !interior_hull_misses(source, &m.faces[f.face].surface) {
                let other = &m.faces[f.face].surface;
                let world = std::array::from_fn(|axis| {
                    other
                        .control_points
                        .iter()
                        .flatten()
                        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                            [lo.min(p[axis]), hi.max(p[axis])]
                        })
                });
                let proof = crate::closed_solid::exclude_surface_box(
                    [(
                        source,
                        crate::boolean_robustness::surface_uv_domains(source),
                    )],
                    world,
                    distance_cells,
                    || unproven("Additional face separation budget exhausted"),
                    || unproven("Additional target face needs intersection coverage"),
                );
                match proof {
                    Ok(()) => (),
                    Err(e) if e.code == "BREP_FACE_CUT_UNPROVEN" => additional.push(f.face),
                    Err(e) => return Err(e),
                }
            }
        }
    }
    if uses != 1 {
        return Err(unproven("Mixed target face needs one body use"));
    }
    Ok(additional)
}

impl MixedDaughterFaces<'_> {
    /// Other boundary faces whose contact with the source interior has not
    /// been excluded. A candidate still needs an original intersection proof.
    pub fn additional_target_faces(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        target_face: usize,
        distance_cells: usize,
    ) -> Result<Vec<usize>> {
        let rim = self.contours.rim();
        let m=target.model();
        let port = &rim.ports[0];
        let other = if port.support == 0 {
            port.owner.source().second()
        } else {
            port.owner.source().first()
        };
        if m.faces.get(target_face).map(|f| &f.surface) != Some(other) {
            return Err(unproven("Target face differs from mixed support"));
        }
        additional_solid_faces(&rim.model.faces[self.contours.source_face].surface, target, target_face, distance_cells)
    }

    /// Section along the selected varying UV axis; the fixed coordinate is
    /// a fraction of its original domain. Keep the original tensor-product
    /// equations for certification and check roots against each bounded face.
    pub fn section_crossings(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        target_face: usize,
        varying_axis: usize,
        fixed_fraction: f64,
        distance_cells: usize,
        cells_per_face: usize,
    ) -> Result<
        Vec<(
            usize,
            nurbs_core::intersection::certified_curve_surface::WindowReport,
        )>,
    > {
        use nurbs_core::intersection::certified_curve_surface::all_surface_iso_in_window;
        use nurbs_core::trim_domain::Location;
        if varying_axis >= 2 || !(0. < fixed_fraction && fixed_fraction < 1.) {
            return Err(invalid("Invalid additional section coordinates"));
        }
        let rim = self.contours.rim();
        let source = &rim.model.faces[self.contours.source_face].surface;
        let clock = crate::boolean_robustness::surface_uv_domains(source)[varying_axis];
        let m = target.model();
        self.additional_target_faces(target, target_face, distance_cells)?
            .into_iter()
            .chain(std::iter::once(target_face))
            .map(|face| {
                let s = &m.faces[face].surface;
                let [u, v] = crate::boolean_robustness::surface_uv_domains(s);
                let mut report = all_surface_iso_in_window(
                    source,
                    varying_axis,
                    fixed_fraction,
                    s,
                    [clock, u, v],
                    cells_per_face,
                )?;
                let domain = crate::face_domain::FaceDomain::new(
                    m,
                    face,
                    target.admission_policy().tolerance_uv,
                )?;
                for root in std::mem::take(&mut report.roots) {
                    let [_, u, v] = root.parameter_box;
                    match domain.classify([u, v], cells_per_face)?.location {
                        Location::Inside => report.roots.push(root),
                        Location::Outside => (),
                        _ => {
                            report.unresolved.push(root.parameter_box);
                            report.complete = false;
                        }
                    }
                }
                Ok((face, report))
            })
            .collect()
    }

    /// Whole-solid membership on the relative interiors of the three regions.
    /// A further potentially intersecting face (including a cavity) prevents
    /// propagation from the seed and requires a larger trim arrangement.
    pub fn material_in_solid(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        target_face: usize,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<[bool; 3]> {
        let rim = self.contours.rim();
        let port = &rim.ports[0];
        let m = target.model();
        if !self
            .additional_target_faces(target, target_face, limits.material.distance_cells)?
            .is_empty()
        {
            return Err(unproven(
                "Additional target face needs intersection coverage",
            ));
        }
        // Verify that both branch interiors are present on the bounded target.
        mixed_face_contours(m, target_face, port.owner, 1 - port.support, 64)?;
        let uv = self.interior_witness.map(|t| Q::from_float(t).unwrap());
        let seed = target
            .classify_face_witness(
                rim.model,
                self.contours.source_face,
                &uv,
                directions,
                limits,
                target.admission_policy().tolerance_uv,
            )?
            .ok_or_else(|| unproven("Mixed face witness outside bounded source"))?;
        let sides = self.positive_sides(false)?;
        Ok(sides.map(|side| if side == sides[2] { seed } else { !seed }))
    }
}

/// Every cut belongs to an original bounded face. Interval i lies between
/// cuts i-1 and i, with the natural endpoints used at the two extremes.
pub struct MixedMaterialSection {
    pub cuts: Vec<(
        usize,
        nurbs_core::intersection::certified_curve_surface::WindowRoot,
    )>,
    pub interval_inside: Vec<bool>,
}

impl MixedDaughterFaces<'_> {
    pub fn material_section(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        target_face: usize,
        varying_axis: usize,
        fixed_fraction: f64,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedMaterialSection> {
        let reports = self.section_crossings(
            target,
            target_face,
            varying_axis,
            fixed_fraction,
            limits.material.distance_cells,
            limits.domain_cells,
        )?;
        let mut cuts = Vec::new();
        for (face, report) in reports {
            if !report.complete {
                return Err(unproven(
                    "Additional section needs complete bounded crossings",
                ));
            }
            cuts.extend(report.roots.into_iter().map(|r| (face, r)));
        }
        cuts.sort_by(|a, b| a.1.parameter_box[0][0].total_cmp(&b.1.parameter_box[0][0]));
        let rim = self.contours.rim();
        let face = self.contours.source_face;
        let domain = crate::boolean_robustness::surface_uv_domains(&rim.model.faces[face].surface);
        let q = |x| Q::from_float(x).unwrap();
        let [a, b] = domain[1 - varying_axis].map(q);
        let fixed = &a + (b - &a) * q(fixed_fraction);
        let mut interval_inside = Vec::new();
        let mut from = domain[varying_axis][0];
        for i in 0..=cuts.len() {
            let to = cuts
                .get(i)
                .map_or(domain[varying_axis][1], |r| r.1.parameter_box[0][0]);
            if from >= to {
                return Err(unproven(
                    "Section crossing order or boundary endpoint unresolved",
                ));
            }
            let mut uv = [fixed.clone(), fixed.clone()];
            uv[varying_axis] = (q(from) + q(to)) / Q::from_integer(2.into());
            let inside = target
                .classify_face_witness(
                    rim.model,
                    face,
                    &uv,
                    directions,
                    limits,
                    target.admission_policy().tolerance_uv,
                )?
                .ok_or_else(|| unproven("Section witness outside mixed face"))?;
            interval_inside.push(inside);
            if let Some(r) = cuts.get(i) {
                from = r.1.parameter_box[0][1];
            }
        }
        Ok(MixedMaterialSection {
            cuts,
            interval_inside,
        })
    }
}

/// Indices address cuts in the two ordered material sections. Each link owns
/// a unique original SS graph over the entire interval between stations.
pub struct MixedSectionLink {
    pub cuts: [usize; 2],
    pub target_face: usize,
    pub fiber: ss::QualifiedFiber,
}

pub struct MixedLinkedSections {
    pub sections: [MixedMaterialSection; 2],
    pub links: Vec<MixedSectionLink>,
}

impl MixedDaughterFaces<'_> {
    pub fn link_material_sections(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        target_face: usize,
        varying: usize,
        stations: [f64; 2],
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedLinkedSections> {
        use num_traits::ToPrimitive;
        if varying >= 2 || !(0. < stations[0] && stations[0] < stations[1] && stations[1] < 1.) {
            return Err(invalid("Expected two ordered interior material stations"));
        }
        let sections = [
            self.material_section(
                target,
                target_face,
                varying,
                stations[0],
                directions,
                limits,
            )?,
            self.material_section(
                target,
                target_face,
                varying,
                stations[1],
                directions,
                limits,
            )?,
        ];
        let source = &self.contours.rim.model.faces[self.contours.source_face].surface;
        let domain = crate::boolean_robustness::surface_uv_domains(source);
        let fixed = 1 - varying;
        let [lo, hi] = domain[fixed].map(|x| Q::from_float(x).unwrap());
        let clocks = stations.map(|x| &lo + (&hi - &lo) * Q::from_float(x).unwrap());
        let clock = std::array::from_fn(|i| {
            let x = clocks[i].to_f64().unwrap();
            let exact = Q::from_float(x).unwrap();
            if i == 0 && exact > clocks[i] {
                x.next_down()
            } else if i == 1 && exact < clocks[i] {
                x.next_up()
            } else {
                x
            }
        });
        let axis = [ss::FiberAxis::FirstU, ss::FiberAxis::FirstV][fixed];
        let m = target.model();
        let mut links = Vec::<MixedSectionLink>::new();
        let mut remaining = limits.material.distance_cells;
        for (i, (face, a)) in sections[0].cuts.iter().enumerate() {
            let carrier = &m.faces[*face].surface;
            let natural = crate::boolean_robustness::surface_uv_domains(carrier);
            let pair = ss::FiberSources::new(source, carrier)?;
            let trim = crate::face_domain::FaceDomain::new(
                m,
                *face,
                target.admission_policy().tolerance_uv,
            )?;
            for (j, (other, b)) in sections[1].cuts.iter().enumerate() {
                if face != other || a.crossing_sign != b.crossing_sign {
                    continue;
                }
                for fraction in [0.00025, 0.001, 0.005, 0.02, 0.08, 0.2] {
                    let mut proposal = [domain[0], domain[1], natural[0], natural[1]];
                    for (k, index) in [varying, 2, 3].into_iter().enumerate() {
                        let [left, right] = proposal[index];
                        let pad = (right - left) * fraction;
                        proposal[index] = [
                            (a.parameter_box[k][0].min(b.parameter_box[k][0]) - pad).max(left),
                            (a.parameter_box[k][1].max(b.parameter_box[k][1]) + pad).min(right),
                        ];
                    }
                    proposal[fixed] = clock;
                    if remaining == 0 {
                        return Err(unproven("Mixed section link work exhausted"));
                    }
                    let proof = pair.certify_contracted(proposal, axis, remaining.min(100000))?;
                    remaining -= proof.rectangles();
                    let Some(fiber) = proof.into_fiber() else {
                        continue;
                    };
                    let d = fiber.domain();
                    if trim.classify([d[2], d[3]], limits.domain_cells)?.location
                        != nurbs_core::trim_domain::Location::Inside
                    {
                        continue;
                    }
                    if links.iter().any(|l| l.cuts[0] == i || l.cuts[1] == j) {
                        return Err(unproven("Ambiguous section branch ownership"));
                    }
                    links.push(MixedSectionLink {
                        cuts: [i, j],
                        target_face: *face,
                        fiber,
                    });
                    break;
                }
            }
        }
        Ok(MixedLinkedSections { sections, links })
    }
}

impl MixedLinkedSections {
    /// Independently cover the entire parameter product for this face pair
    /// between the stations, including boxes outside all matched branches.
    pub fn face_band_coverage(
        &self,
        target_face: usize,
        limits: ss::CoverageLimits,
    ) -> Result<ss::FiberAtlasCoverageResult> {
        let charts: Vec<_> = self
            .links
            .iter()
            .filter(|link| link.target_face == target_face)
            .map(|link| link.fiber.clone())
            .collect();
        let chart = charts
            .first()
            .ok_or_else(|| unproven("Need an original branch chart to audit its section band"))?;
        let a = crate::boolean_robustness::surface_uv_domains(chart.source().first());
        let b = crate::boolean_robustness::surface_uv_domains(chart.source().second());
        let mut domain = [a[0], a[1], b[0], b[1]];
        let axis = chart.free_axis().index();
        domain[axis] = chart.domain()[axis];
        Ok(ss::cover_fiber_atlas_box(&charts, domain, limits)?)
    }
}

/// Two distinct branches in a station band are portions of the same regular
/// curve in a transverse band. Both overlaps carry original SS proofs.
pub struct MixedSectionTurn {
    pub branches: [usize; 2],
    pub transverse: usize,
    pub joins: [ss::QualifiedFiberTransition; 2],
}

impl MixedLinkedSections {
    pub fn turns_through(
        &self,
        cross: &MixedLinkedSections,
        target_face: usize,
        max_rectangles: usize,
    ) -> Result<Vec<MixedSectionTurn>> {
        if !(1..=100000).contains(&max_rectangles) {
            return Err(invalid("Invalid section turn work limit"));
        }
        let mut remaining = max_rectangles;
        let mut turns = Vec::new();
        for (k, b) in cross
            .links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.target_face == target_face)
        {
            let mut joins = Vec::new();
            for (i, a) in self
                .links
                .iter()
                .enumerate()
                .filter(|(_, l)| l.target_face == target_face)
            {
                if a.fiber.free_axis() == b.fiber.free_axis() {
                    return Err(invalid("Section turn requires transverse clocks"));
                }
                let ad = a.fiber.domain();
                let bd = b.fiber.domain();
                if (0..4).any(|axis| ad[axis][1] <= bd[axis][0] || bd[axis][1] <= ad[axis][0]) {
                    continue;
                }
                if remaining == 0 {
                    return Err(unproven("Section turn work exhausted"));
                }
                let report = ss::discover_fiber_transition(
                    &a.fiber,
                    &b.fiber,
                    ss::FiberTransitionDiscoveryLimits {
                        max_rectangles: remaining,
                        ..Default::default()
                    },
                )?;
                remaining -= report.rectangles();
                if let Some(transition) = report.into_transition() {
                    joins.push((i, transition.proof().clone()));
                } else if remaining > 0 {
                    // The transition bridge uses its first chart's clock.
                    // A narrow turning flank may only contract in the other clock.
                    let alt = ss::discover_fiber_transition(
                        &b.fiber,
                        &a.fiber,
                        ss::FiberTransitionDiscoveryLimits {
                            max_rectangles: remaining,
                            ..Default::default()
                        },
                    )?;
                    remaining -= alt.rectangles();
                    if let Some(t) = alt.into_transition() {
                        joins.push((i, t.proof().clone()));
                    }
                }
            }
            // A turning pair has opposite monotonicities relative to the
            // transverse clock. Extra overlaps require further subdivision.
            if joins.len() == 2 {
                let (j, q) = joins.pop().unwrap();
                let (i, p) = joins.pop().unwrap();
                if p.orientation() != q.orientation() {
                    turns.push(MixedSectionTurn {
                        branches: [i, j],
                        transverse: k,
                        joins: [p, q],
                    });
                }
            }
        }
        Ok(turns)
    }
}

pub struct MixedDiscoveredTurn {
    pub stations: [f64; 2],
    pub flanks: MixedLinkedSections,
    pub transverse: MixedLinkedSections,
    pub turn: MixedSectionTurn,
}

impl MixedDaughterFaces<'_> {
    /// Locate a simple turn between two complete station censuses whose
    /// counts on one face differ by two. Bisection and spacing only propose
    /// charts; acceptance requires both original transition certificates.
    pub fn discover_section_turn(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        primary: usize,
        face: usize,
        varying: usize,
        stations: [f64; 2],
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedDiscoveredTurn> {
        let count = |t| -> Result<usize> {
            let sections = self.section_crossings(
                target,
                primary,
                varying,
                t,
                limits.material.distance_cells,
                limits.domain_cells,
            )?;
            let (_, r) = sections
                .into_iter()
                .find(|(f, _)| *f == face)
                .ok_or_else(|| unproven("Turn face absent from source section"))?;
            if !r.complete {
                return Err(unproven("Turn proposal needs complete section counts"));
            }
            Ok(r.roots.len())
        };
        let [a, b] = stations;
        if !(a < b) {
            return Err(invalid("Turn stations must be ordered"));
        }
        let [na, nb] = [count(a)?, count(b)?];
        if na.abs_diff(nb) != 2 {
            return Err(unproven("Need a change of two roots on the selected face"));
        }
        let (mut sparse, mut dense) = if na < nb { (a, b) } else { (b, a) };
        let dense_limit = dense;
        let source = &self.contours.rim.model.faces[self.contours.source_face].surface;
        let [lo, hi] = crate::boolean_robustness::surface_uv_domains(source)[varying];
        for depth in 0..13 {
            let mid = 0.5 * (sparse + dense);
            match count(mid)? {
                n if n == na.min(nb) => sparse = mid,
                n if n == na.max(nb) => dense = mid,
                _ => return Err(unproven("Multiple section events need separate brackets")),
            }
            if depth < 7 || depth % 2 != 1 {
                continue;
            }
            let step = dense - sparse;
            let mut y = [dense + 0.25 * step, dense + 0.75 * step];
            if y.iter().any(|v| (*v - dense_limit) * step > 0.) {
                continue;
            }
            y.sort_by(f64::total_cmp);
            let flanks =
                self.link_material_sections(target, primary, varying, y, directions, limits)?;
            let mut roots: Vec<_> = flanks
                .links
                .iter()
                .filter(|l| l.target_face == face)
                .collect();
            roots.sort_by_key(|l| l.cuts[0]);
            let mut pairs = Vec::new();
            for pair in roots.windows(2) {
                let first = &flanks.sections[0].cuts[pair[0].cuts[0]].1;
                let second = &flanks.sections[0].cuts[pair[1].cuts[0]].1;
                if first.crossing_sign == second.crossing_sign {
                    continue;
                }
                let left = pair[0]
                    .cuts
                    .iter()
                    .enumerate()
                    .map(|(j, &i)| flanks.sections[j].cuts[i].1.parameter_box[0][0])
                    .fold(f64::INFINITY, f64::min);
                let right = pair[1]
                    .cuts
                    .iter()
                    .enumerate()
                    .map(|(j, &i)| flanks.sections[j].cuts[i].1.parameter_box[0][1])
                    .fold(f64::NEG_INFINITY, f64::max);
                pairs.push((right - left, left, right));
            }
            pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (width, left, right) in pairs {
                let x = [
                    (left - lo - 0.12 * width) / (hi - lo),
                    (right - lo + 0.12 * width) / (hi - lo),
                ];
                if !(0. < x[0] && x[1] < 1.) {
                    continue;
                }
                let transverse = self.link_material_sections(
                    target,
                    primary,
                    1 - varying,
                    x,
                    directions,
                    limits,
                )?;
                let mut turns = flanks.turns_through(
                    &transverse,
                    face,
                    limits.material.distance_cells.min(100000),
                )?;
                if turns.len() == 1 {
                    return Ok(MixedDiscoveredTurn {
                        stations: y,
                        flanks,
                        transverse,
                        turn: turns.pop().unwrap(),
                    });
                }
            }
        }
        Err(unproven(
            "Could not prove a transverse connection between turn flanks",
        ))
    }
}

/// Connected SS chart cycle. Each side crosses the same increasing station
/// sequence; the two transverse charts close the paths at opposite ends.
pub struct MixedSectionCycle {
    turns: [MixedDiscoveredTurn; 2],
    sides: [Vec<MixedSectionLink>; 2],
}

impl MixedDaughterFaces<'_> {
    pub fn discover_section_cycle(
        &self,
        target: &crate::closed_solid::QualifiedClosedSolid,
        primary: usize,
        face: usize,
        varying: usize,
        stations: [f64; 3],
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedSectionCycle> {
        let lower = self.discover_section_turn(
            target,
            primary,
            face,
            varying,
            [stations[0], stations[1]],
            directions,
            limits,
        )?;
        let upper = self.discover_section_turn(
            target,
            primary,
            face,
            varying,
            [stations[1], stations[2]],
            directions,
            limits,
        )?;
        let mut current = lower.turn.branches.map(|i| lower.flanks.links[i].cuts[1]);
        let expected = upper.turn.branches.map(|i| upper.flanks.links[i].cuts[0]);
        let mut pending = vec![(lower.stations[1], upper.stations[0], 0)];
        let mut sides = [Vec::new(), Vec::new()];
        let mut attempts = 0;
        while let Some((a, b, depth)) = pending.pop() {
            if attempts == 127 || a >= b {
                return Err(unproven("Turn bands need separate ordered intervals"));
            }
            attempts += 1;
            let mut strip =
                self.link_material_sections(target, primary, varying, [a, b], directions, limits)?;
            let indices = current.map(|i| {
                strip
                    .links
                    .iter()
                    .position(|l| l.target_face == face && l.cuts[0] == i)
            });
            if let [Some(x), Some(y)] = indices {
                if x == y {
                    return Err(unproven("Cycle sides share a regular section root"));
                }
                // Remove in descending index order to preserve the other index.
                let mut transfer = |side: usize, index: usize| {
                    let l = strip.links.remove(index);
                    current[side] = l.cuts[1];
                    sides[side].push(l);
                };
                if x > y {
                    transfer(0, x);
                    transfer(1, y);
                } else {
                    transfer(1, y);
                    transfer(0, x);
                }
            } else {
                let mid = 0.5 * a + 0.5 * b;
                if depth == 12 || !(a < mid && mid < b) {
                    return Err(unproven("Cycle side continuation unresolved"));
                }
                pending.push((mid, b, depth + 1));
                pending.push((a, mid, depth + 1));
            }
        }
        if !(current == expected || current == [expected[1], expected[0]]) {
            return Err(unproven("Upper turn belongs to different section branches"));
        }
        Ok(MixedSectionCycle {
            turns: [lower, upper],
            sides,
        })
    }
}

impl MixedSectionCycle {
    pub fn turns(&self) -> &[MixedDiscoveredTurn; 2] {
        &self.turns
    }
    pub fn sides(&self) -> &[Vec<MixedSectionLink>; 2] {
        &self.sides
    }
    pub fn to_root_wire(
        &self,
        limits: ss::OriginalSsCurveLimits,
    ) -> Result<ss::OriginalSsRootWire> {
        use std::sync::Arc;
        let point = |f: &ss::QualifiedFiber, t: f64| -> Result<_> {
            let mut d = f.domain();
            d[f.free_axis().index()] = [t, t];
            let selector = f
                .source()
                .certify_contracted(d, f.free_axis(), 100000)?
                .into_fiber()
                .ok_or_else(|| unproven("Section cycle point lacks original root selector"))?;
            Ok(Arc::new(ss::OriginalSsRootPoint::new(
                Arc::new(ss::OriginalSsRootCurve::from_native(selector)),
                t,
            )?))
        };
        let mut edges = Vec::new();
        let mut add = |f: &ss::QualifiedFiber,
                       a: Arc<ss::OriginalSsRootPoint>,
                       b: Arc<ss::OriginalSsRootPoint>|
         -> Result<()> {
            let c = Arc::new(ss::OriginalSsRootCurve::from_native(f.clone()));
            let left = ss::bind_original_ss_port(a, c.clone(), [0; 4], limits)?;
            let right = ss::bind_original_ss_port(b, c, [0; 4], limits)?;
            edges.push(ss::OriginalSsRootEdge::new(left, right)?);
            Ok(())
        };
        let mut ends = Vec::new();
        for t in &self.turns {
            let mut ports = Vec::new();
            for join in &t.turn.joins {
                let f = join.bridge();
                let [a, b] = f.domain()[f.free_axis().index()];
                ports.push(point(f, 0.5 * a + 0.5 * b)?);
            }
            add(
                &t.transverse.links[t.turn.transverse].fiber,
                ports[0].clone(),
                ports[1].clone(),
            )?;
            ends.push(ports);
        }
        for (i, path) in self.sides.iter().enumerate() {
            let lower = &self.turns[0];
            let upper = &self.turns[1];
            let first = &lower.flanks.links[lower.turn.branches[i]].fiber;
            let last_cut = path
                .last()
                .ok_or_else(|| unproven("Empty section cycle side"))?
                .cuts[1];
            let j = upper
                .turn
                .branches
                .iter()
                .position(|&k| upper.flanks.links[k].cuts[0] == last_cut)
                .ok_or_else(|| unproven("Section cycle lacks upper port"))?;
            let mut from = ends[0][i].clone();
            for f in std::iter::once(first).chain(path.iter().map(|l| &l.fiber)) {
                let stop = f.domain()[f.free_axis().index()][1];
                let to = point(f, stop)?;
                add(f, from, to.clone())?;
                from = to;
            }
            add(
                &upper.flanks.links[upper.turn.branches[j]].fiber,
                from,
                ends[1][j].clone(),
            )?;
        }
        let mut wires = ss::OriginalSsRootWire::assemble_unoriented_cycles(edges)?;
        if wires.len() != 1 {
            return Err(unproven("Section turns did not assemble one cycle"));
        }
        Ok(wires.pop().unwrap())
    }
}

mod cycle_regions;
pub use cycle_regions::MixedCycleRegions;

#[cfg(test)]
mod cap_domain_tests {
    use super::*;

    #[test]
    fn cap_domain_requires_all_four_natural_sides_and_no_holes() {
        let mut model = crate::cuboid([0.; 3], [2., 3., 4.]).unwrap();
        let domain = crate::boolean_robustness::surface_uv_domains(&model.faces[0].surface);
        assert!(rectangular_rim_sides(&model, 0, domain).is_ok());
        let rim = model.faces[0].outer;
        model.faces[0].holes.push(rim);
        assert!(rectangular_rim_sides(&model, 0, domain).is_err());
        model.faces[0].holes.clear();
        model.loops[rim].coedges.pop();
        assert!(rectangular_rim_sides(&model, 0, domain).is_err());
    }
}
