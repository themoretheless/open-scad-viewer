//! Trim and sew a circular G2 transition on qualified cylindrical charts.
use std::collections::{BTreeMap, BTreeSet};

use super::{prepare_circular_rim_g2, rim_contact_on_affine_plane};
use super::nurbs_edge_transition::{RimLineContact, rim_line_contact};
use crate::{Coedge, Edge, Face, FaceUse, Loop, Model, Vertex, face_domain::FaceDomain};
mod circular_rim_planar_merge;
mod planar_support_gap;

use nurbs_core::{Error, Result, curve::Curve, surface::Axis, trim_domain::Location};

fn refused(message: &str) -> Error {
    Error::new("BREP_CIRCULAR_RIM_G2_REFUSED", message)
}
fn point3(point: Vec<f64>) -> Result<[f64; 3]> {
    point
        .try_into()
        .map_err(|_| refused("Expected a three-dimensional contact point"))
}
macro_rules! ensure {
    ($condition:expr $(,)?) => {
        if !$condition {
            return Err(refused(concat!(
                "Circular rim checks failed: ",
                stringify!($condition)
            )));
        }
    };
}
macro_rules! ensure_equal {
    ($a:expr,$b:expr $(,)?) => {
        ensure!($a == $b);
    };
}

/// Build a closed G2 transition on a supported circular rim in the z=0 plane.
/// Setback is measured on both source supports.
pub fn sew_circular_rim_g2(model: &Model, selected: &[usize], setback: f64) -> Result<Model> {
    sew_rim(model, selected, setback, None)
}

/// A split where the two arc segments and the retained line share one
/// vertex. The equation is retained with its source geometry for replay.
pub struct CircularRimRoot {
    pub vertex: usize,
    pub line: usize,
    pub arcs: [usize; 2],
    pub transition_face: usize,
    source: RimLineContact,
}

impl CircularRimRoot {
    pub fn parameter_interval(&self) -> [f64; 2] {
        self.source.point.parameter_interval
    }

    pub fn reverify(&self, model: &Model) -> Result<bool> {
        let Some(face) = model.faces.get(self.transition_face) else { return Ok(false) };
        let Some(wire) = model.loops.get(face.outer) else { return Ok(false) };
        let boundary = face.surface.iso(Axis::V, 0.)?;
        if !self.source.matches_carrier(&boundary) {
            return Ok(false);
        }
        let common_endpoint = [self.source.point.parameter, 0.];
        let patch_uses_root = self.arcs.iter().enumerate().all(|(i, &arc)| {
            wire.coedges.iter().any(|c| {
                if c.edge != arc || c.reversed {
                    return false;
                }
                let end = usize::from(i == 0);
                if let Some(trim) = c.trim() {
                    return c.pcurve.evaluate(trim.pcurve_parameter[end])
                        .is_ok_and(|value| value.point == common_endpoint);
                }
                let poles = &c.pcurve.control_points;
                (if end == 1 { poles.last() } else { poles.first() })
                    .is_some_and(|point| point.as_slice() == common_endpoint)
            })
        });
        let mut adjacent_faces = [None; 2];
        for (index, face) in model.faces.iter().enumerate() {
            if index == self.transition_face { continue; }
            for loop_index in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let Some(wire) = model.loops.get(loop_index) else { return Ok(false) };
                if !wire.coedges.iter().any(|c| c.edge == self.line) { continue; }
                for (slot, arc) in adjacent_faces.iter_mut().zip(self.arcs) {
                    if wire.coedges.iter().any(|c| c.edge == arc) && slot.replace(index).is_some() {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(patch_uses_root
            && adjacent_faces.iter().all(Option::is_some) && adjacent_faces[0] != adjacent_faces[1]
            && model.vertices.get(self.vertex).is_some_and(|v| v.point == self.source.point.point)
            && model.edges.get(self.line).is_some_and(|e| e.vertices.contains(&self.vertex))
            && self.arcs[0] != self.arcs[1]
            && self.arcs.iter().enumerate().all(|(i, &arc)|
                model.edges.get(arc).is_some_and(|e| e.vertices[1-i] == self.vertex))
            && self.source.reverify()?)
    }
}

/// Author the preview and retain the isolated roots bound to its topology.
/// The preview still uses sampled vertex coordinates for editing and exchange.
pub fn sew_circular_rim_g2_with_roots(
    model: &Model, selected: &[usize], setback: f64,
) -> Result<(Model, Vec<CircularRimRoot>)> {
    let mut roots = Vec::new();
    let assembled = sew_rim(model, selected, setback, Some(&mut roots))?;
    Ok((assembled, roots))
}

/// Endpoint in the original carrier's parameter clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircularRimEndpoint {
    CarrierStart,
    Root(usize),
    CarrierEnd,
}

/// The transition and its planar neighbor use this same carrier interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CircularRimArc {
    pub edge: usize,
    pub planar_face: usize,
    pub endpoints: [CircularRimEndpoint; 2],
}

/// An affine source segment restricted by the same geometric root as its
/// two incident arcs. Its root parameter is obtained by projection onto the
/// segment, in the segment's clock, rather than copying the arc parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircularRimLine {
    pub edge: usize,
    pub carrier: [[f64; 3]; 2],
    pub endpoints: [CircularRimEndpoint; 2],
    pub root_parameter_interval: [f64; 2],
    /// The two ordered planar contour joins at the shared vertex.
    pub planar_joins: [CircularRimPlanarJoin; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CircularRimPlanarJoin {
    pub face: usize,
    pub wire: usize,
    /// Incoming edge followed by outgoing edge, in contour order.
    pub edges: [usize; 2],
}

pub struct CircularRimBoundary {
    pub transition_face: usize,
    pub carrier: Curve,
    pub planar_carrier: Curve,
    pub arcs: Vec<CircularRimArc>,
    pub lines: Vec<CircularRimLine>,
}

/// Recover the shared carrier and algebraic endpoint references for split
/// arcs. A root index refers to the supplied root table.
pub fn circular_rim_rooted_boundaries(
    model: &Model, roots: &[CircularRimRoot],
) -> Result<Vec<CircularRimBoundary>> {
    use CircularRimEndpoint::{CarrierEnd, CarrierStart, Root};
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (index, root) in roots.iter().enumerate() {
        if !root.reverify(model)? {
            return Err(refused("A shared root no longer matches its rim"));
        }
        groups.entry(root.transition_face).or_default().push(index);
    }
    let mut boundaries = Vec::new();
    for (transition_face, mut group) in groups {
        group.sort_by(|&a, &b| {
            roots[a].parameter_interval()[0].total_cmp(&roots[b].parameter_interval()[0])
        });
        let carrier = model.faces[transition_face].surface.iso(Axis::V, 0.)?;
        let first = roots[group[0]].arcs[0];
        let last = roots[*group.last().unwrap()].arcs[1];
        let mut intervals = Vec::with_capacity(group.len() + 1);
        intervals.push((first, [CarrierStart, Root(group[0])]));
        for pair in group.windows(2) {
            let [left, right] = [pair[0], pair[1]];
            ensure!(roots[left].parameter_interval()[1] < roots[right].parameter_interval()[0]);
            ensure_equal!(roots[left].arcs[1], roots[right].arcs[0]);
            intervals.push((roots[left].arcs[1], [Root(left), Root(right)]));
        }
        intervals.push((last, [Root(*group.last().unwrap()), CarrierEnd]));
        let mut planar_carrier = carrier.clone();
        for pole in &mut planar_carrier.control_points {
            ensure!(pole[2] == 0.);
            pole.truncate(2);
        }
        let mut arcs = Vec::with_capacity(intervals.len());
        for (edge, endpoints) in intervals {
            let mut owner = None;
            for (index, face) in model.faces.iter().enumerate() {
                if index == transition_face { continue; }
                let uses_edge = std::iter::once(face.outer).chain(face.holes.iter().copied())
                    .any(|wire| model.loops[wire].coedges.iter().any(|c| c.edge == edge));
                if uses_edge {
                    ensure!(owner.replace(index).is_none());
                    let surface = &face.surface;
                    ensure!(surface.degree_u == 1 && surface.degree_v == 1);
                    let ([u0, ua, ub, u1], [v0, va, vb, v1]) =
                        (surface.knots_u.as_slice(), surface.knots_v.as_slice()) else {
                            return Err(refused("Rim arc requires an affine planar chart"));
                        };
                    ensure!(u0 == ua && ub == u1 && v0 == va && vb == v1);
                    ensure!(surface.weights.iter().flatten().all(|&w| w == 1.));
                    ensure!(surface.control_points == [
                        vec![vec![*u0, *v0, 0.], vec![*u0, *v1, 0.]],
                        vec![vec![*u1, *v0, 0.], vec![*u1, *v1, 0.]],
                    ]);
                }
            }
            let planar_face = owner.ok_or_else(|| refused("Shared rim arc has no planar owner"))?;
            arcs.push(CircularRimArc { edge, planar_face, endpoints });
        }
        let mut lines = Vec::with_capacity(group.len());
        for index in group {
            let root = &roots[index];
            let edge = &model.edges[root.line];
            let segment = root.source.authored_segment()
                .ok_or_else(|| refused("Missing authored line for shared rim root"))?;
            let root_parameter_interval = root.source.line_interval()
                .ok_or_else(|| refused("Missing retained line root interval"))?;
            ensure!(edge.curve.degree == 1 && edge.curve.control_points.len() == 2);
            let root_at_start = edge.vertices[0] == root.vertex;
            let retained_end = usize::from(root_at_start);
            let remaining = model.vertices.get(edge.vertices[retained_end])
                .ok_or_else(|| refused("Missing retained line endpoint"))?;
            ensure_equal!(remaining.point, segment[retained_end]);
            let endpoints = if root_at_start { [Root(index), CarrierEnd] } else { [CarrierStart, Root(index)] };
            let mut planar_joins = Vec::with_capacity(2);
            for arc in arcs.iter().filter(|arc| root.arcs.contains(&arc.edge)) {
                let face = &model.faces[arc.planar_face];
                let mut join = None;
                for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                    let contour = &model.loops[wire].coedges;
                    for (i, incoming) in contour.iter().enumerate() {
                        let outgoing = &contour[(i + 1) % contour.len()];
                        let edges = [incoming.edge, outgoing.edge];
                        if edges != [root.line, arc.edge] && edges != [arc.edge, root.line] {
                            continue;
                        }
                        ensure_equal!(model.edges[incoming.edge].vertices[usize::from(!incoming.reversed)], root.vertex);
                        ensure_equal!(model.edges[outgoing.edge].vertices[usize::from(outgoing.reversed)], root.vertex);
                        ensure!(join.replace(CircularRimPlanarJoin { face: arc.planar_face, wire, edges }).is_none());
                    }
                }
                planar_joins.push(join.ok_or_else(|| refused("Rim root does not join consecutive planar edges"))?);
            }
            let planar_joins = planar_joins.try_into()
                .map_err(|_| refused("Rim root does not have two planar joins"))?;
            lines.push(CircularRimLine {
                edge: root.line, carrier: segment, endpoints, root_parameter_interval, planar_joins,
            });
        }
        boundaries.push(CircularRimBoundary { transition_face, carrier, planar_carrier, arcs, lines });
    }
    Ok(boundaries)
}

fn sew_rim(
    model: &Model, selected: &[usize], setback: f64,
    roots: Option<&mut Vec<CircularRimRoot>>,
) -> Result<Model> {
    if let Some((merged, selected)) = circular_rim_planar_merge::merge_rim_shards(model, selected)? {
        let mut assembled = sew_circular_rim_g2_impl(&merged, &selected, setback, None, roots)?;
        assembled.refresh_change_set(&[model]);
        return Ok(assembled);
    }
    sew_circular_rim_g2_impl(model, selected, setback, None, roots)
}

/// Inspect the exact lifts and UV joins of the reconstructed active carriers.
pub fn inspect_circular_rim_g2_active_edges(
    model: &Model, selected: &[usize], setback: f64, max_work: u64,
) -> Result<Option<crate::boundary_agreement::ExactReport>> {
    let Some(active) = sew_circular_rim_g2_active_edges(model, selected, setback)? else {
        return Ok(None);
    };
    crate::boundary_agreement::verify_exact_active_edges(&active, max_work).map(Some)
}

/// Assemble a candidate whose split circular edges retain the original 3D
/// carrier. Both incident coedges declare the same active 3D interval.
pub fn sew_circular_rim_g2_active_edges(
    model: &Model, selected: &[usize], setback: f64,
) -> Result<Option<Model>> {
    sew_active_rim(model, selected, setback, None).map(|(_, active, _)| active)
}

/// A closed candidate and the root equations bound to its active edges.
pub struct RootedCircularRim {
    pub model: Model,
    pub roots: Vec<CircularRimRoot>,
    pub boundaries: Vec<CircularRimBoundary>,
    transition_faces: std::ops::Range<usize>,
}

mod contact_audit;
pub use contact_audit::{RimFaceContactAudit, RimFacePairContact, inspect_circular_rim_face_contacts};
mod embedding_audit;
pub use embedding_audit::{CircularRimCurvatureAudit, CircularRimEmbeddingAudit};
mod seam_audit;
mod planar_winding;
mod volume_audit;
pub use volume_audit::{CircularRimChordAudit, CircularRimVolumeAudit, CircularRimWallAudit};
mod application_audit;
pub use application_audit::CircularRimApplicationAudit;
pub use seam_audit::{CircularRimSeamAudit, CircularRimSeamCheck};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RimPlanarJoinContact {
    Root(usize),
    ExactEndpoint,
    DifferentEndpoints,
    Unresolved,
}

/// Simplicity evidence for one rooted UV contour.
pub struct RimPlanarContourAudit {
    pub simple: bool,
    pub span_count: usize,
    pub injective_spans: usize,
    pub endpoint_only_joins: usize,
    pub separated_pairs: usize,
    pub total_nonadjacent_pairs: usize,
    pub cells: usize,
}

pub struct RimCrossContourAudit {
    pub separated_pairs: usize,
    pub shared_edge_pairs: usize,
    pub vertex_incident_pairs: usize,
    pub vertex_only_pairs: usize,
    pub unresolved: Vec<[usize; 2]>,
    pub cells: usize,
}

impl RootedCircularRim {
    /// Cover each symbolic span by a closed rational interval. The lower
    /// bound of a start root and upper bound of an end root are used, so
    /// separation of these supersets proves separation of the active arcs.
    pub fn enclosing_planar_spans(
        &self, face: usize, wire: usize,
    ) -> Result<Vec<(usize, crate::face_domain::ExactPcurveSpan)>> {
        use CircularRimEndpoint::{CarrierEnd, CarrierStart, Root};
        use num_rational::BigRational as Q;

        let owner = self.model.faces.get(face).ok_or_else(|| refused("Missing planar face"))?;
        ensure!(owner.outer == wire || owner.holes.contains(&wire));
        let boundaries = circular_rim_rooted_boundaries(&self.model, &self.roots)?;
        let mut spans = Vec::new();
        for coedge in &self.model.loops[wire].coedges {
            let arc = boundaries.iter().find_map(|boundary| {
                boundary.arcs.iter().find(|arc| arc.planar_face == face && arc.edge == coedge.edge)
                    .map(|arc| (boundary, arc))
            });
            let line = boundaries.iter().flat_map(|boundary| &boundary.lines).find(|line| {
                line.edge == coedge.edge && line.planar_joins.iter()
                    .any(|join| join.face == face && join.wire == wire)
            });
            let restricted = if let Some((boundary, arc)) = arc {
                let domain = boundary.planar_carrier.domain();
                let mut interval = std::array::from_fn(|end| match arc.endpoints[end] {
                    CarrierStart => domain[0],
                    CarrierEnd => domain[1],
                    Root(index) => self.roots[index].parameter_interval()[end],
                });
                if coedge.reversed { interval.reverse(); }
                crate::profile::pcurve_trim::exact_pcurve_spans(
                    &boundary.planar_carrier, interval.map(|t| Q::from_float(t).unwrap()),
                )?
            } else if let Some(line) = line {
                let mut interval = std::array::from_fn(|end| match line.endpoints[end] {
                    CarrierStart => 0.,
                    CarrierEnd => 1.,
                    Root(_) => line.root_parameter_interval[end],
                });
                if coedge.reversed { interval.reverse(); }
                let interval = interval.map(|t| Q::from_float(t).unwrap());
                let one = Q::from_integer(1.into());
                let poles = interval.iter().map(|t| {
                    let position = |axis| {
                        let a = Q::from_float(line.carrier[0][axis]).unwrap();
                        let b = Q::from_float(line.carrier[1][axis]).unwrap();
                        &a + t * (b - &a)
                    };
                    [position(0), position(1), one.clone()]
                }).collect();
                vec![crate::face_domain::ExactPcurveSpan { interval, poles }]
            } else {
                crate::face_domain::active_pcurve_spans(coedge)?
            };
            spans.extend(restricted.into_iter().map(|span| (coedge.edge, span)));
        }
        Ok(spans)
    }

    /// Classify consecutive spans of the symbolic contour. Root brackets
    /// may overlap at a declared root, so those pairs use the carrier proof.
    pub fn inspect_planar_span_joins(
        &self, face: usize, wire: usize,
    ) -> Result<Vec<([usize; 2], RimPlanarJoinContact)>> {
        let spans = self.enclosing_planar_spans(face, wire)?;
        self.classify_planar_span_joins(face, wire, &spans)
    }

    fn classify_planar_span_joins(
        &self, face: usize, wire: usize, spans: &[(usize, crate::face_domain::ExactPcurveSpan)],
    ) -> Result<Vec<([usize; 2], RimPlanarJoinContact)>> {
        use RimPlanarJoinContact::{DifferentEndpoints, ExactEndpoint, Root, Unresolved};
        let roots: BTreeMap<_, _> = self.unique_root_contacts()?.into_iter()
            .filter(|(join, _)| join.face == face && join.wire == wire)
            .map(|(join, root)| (join.edges, root))
            .collect();
        let mut results = Vec::with_capacity(spans.len());
        for ((a, incoming), (b, outgoing)) in spans.iter()
            .zip(spans.iter().cycle().skip(1))
        {
            let edges = [*a, *b];
            let contact = if let Some(&root) = roots.get(&edges) {
                Root(root)
            } else if crate::face_domain::exact_pcurve_spans_share_only_join(incoming, outgoing) {
                ExactEndpoint
            } else {
                let end = incoming.poles.last().unwrap();
                let start = &outgoing.poles[0];
                if (0..2).any(|axis| &end[axis] * &start[2] != &start[axis] * &end[2]) {
                    DifferentEndpoints
                } else {
                    Unresolved
                }
            };
            results.push((edges, contact));
        }
        Ok(results)
    }

    /// Check one contour without rounding its root-bounded spans.
    pub fn inspect_planar_contour(
        &self, face: usize, wire: usize, max_cells: usize,
    ) -> Result<RimPlanarContourAudit> {
        use crate::face_domain::separate_exact_pcurve_spans;

        ensure!((1..=100_000).contains(&max_cells));
        let spans = self.enclosing_planar_spans(face, wire)?;
        let n = spans.len();
        ensure!((3..=256).contains(&n));
        let injective_spans = spans.iter().filter(|(_, span)| strictly_ordered_span(span)).count();
        let endpoint_only_joins = self.classify_planar_span_joins(face, wire, &spans)?
            .iter().filter(|(_, contact)| matches!(contact,
                RimPlanarJoinContact::Root(_) | RimPlanarJoinContact::ExactEndpoint)).count();

        let mut cells = 0;
        let mut separated_pairs = 0;
        'pairs: for a in 0..n {
            for b in a + 2..n {
                if a == 0 && b == n - 1 {
                    continue;
                }
                if cells == max_cells {
                    break 'pairs;
                }
                let evidence = separate_exact_pcurve_spans(
                    &spans[a].1, &spans[b].1, (max_cells - cells).min(4096),
                )?;
                cells += evidence.cells;
                separated_pairs += usize::from(evidence.separated);
            }
        }
        let total_nonadjacent_pairs = n * (n - 3) / 2;
        let simple = injective_spans == n && endpoint_only_joins == n
            && separated_pairs == total_nonadjacent_pairs;
        Ok(RimPlanarContourAudit {
            simple, span_count: n, injective_spans, endpoint_only_joins,
            separated_pairs, total_nonadjacent_pairs, cells,
        })
    }

    /// Separate a rooted planar material region from other complete face
    /// supports. A simple outer loop contains its bounded interior within
    /// the convex hull of its enclosing spans.
    pub fn separate_planar_face_supports(
        &self, face: usize, max_cells: usize,
    ) -> Result<Vec<usize>> {
        use num_rational::BigRational as Q;
        use planar_support_gap::{hull, strictly_separated};

        let owner = self.model.faces.get(face).ok_or_else(|| refused("Missing planar face"))?;
        let boundaries = circular_rim_rooted_boundaries(&self.model, &self.roots)?;
        ensure!(boundaries.iter().any(|b| b.arcs.iter().any(|arc| arc.planar_face == face)));
        if !self.inspect_planar_contour(face, owner.outer, max_cells)?.simple {
            return Ok(Vec::new());
        }
        let spans = self.enclosing_planar_spans(face, owner.outer)?;
        let planar = hull(spans.iter().flat_map(|(_, span)| &span.poles)
            .map(|p| [&p[0] / &p[2], &p[1] / &p[2]]).collect());
        let mut disjoint = Vec::new();
        for (index, other) in self.model.faces.iter().enumerate() {
            if index == face { continue; }
            let points = || other.surface.control_points.iter().flatten();
            // With positive weights, a point on the plane of a one-sided
            // support can involve only poles on that plane.
            let one_sided = points().all(|p| p[2] >= 0.) || points().all(|p| p[2] <= 0.);
            let projected = points().filter(|p| !one_sided || p[2] == 0.)
                .map(|p| [Q::from_float(p[0]).unwrap(), Q::from_float(p[1]).unwrap()])
                .collect::<Vec<_>>();
            if projected.is_empty() || strictly_separated(&planar, &hull(projected)) {
                disjoint.push(index);
            }
        }
        Ok(disjoint)
    }

    /// Look for contact between two rooted outer contours. Shared topology
    /// remains explicit and requires its own edge/endpoint contact proof.
    pub fn inspect_cross_contour(
        &self, faces: [usize; 2], max_cells: usize,
    ) -> Result<RimCrossContourAudit> {
        ensure!((1..=100_000).contains(&max_cells) && faces[0] != faces[1]);
        let boundaries = circular_rim_rooted_boundaries(&self.model, &self.roots)?;
        ensure!(faces.iter().all(|face| boundaries.iter()
            .any(|boundary| boundary.arcs.iter().any(|arc| arc.planar_face == *face))));
        let get = |face| {
            let owner = self.model.faces.get(face)
                .ok_or_else(|| refused("Missing rooted planar face"))?;
            self.enclosing_planar_spans(face, owner.outer)
        };
        let [a, b] = [get(faces[0])?, get(faces[1])?];
        ensure!(a.len() <= 256 && b.len() <= 256);
        let mut rooted_pairs = BTreeSet::new();
        for root in &self.roots {
            ensure!(root.reverify(&self.model)?);
            for &arc in &root.arcs {
                rooted_pairs.insert(([root.line.min(arc), root.line.max(arc)], root.vertex));
            }
        }
        for boundary in boundaries {
            let carrier = &boundary.planar_carrier;
            let spans = crate::profile::pcurve_trim::exact_pcurve_spans(
                carrier, carrier.domain().map(|v| num_rational::BigRational::from_float(v).unwrap()),
            )?;
            if spans.len() == 1 && strictly_ordered_span(&spans[0]) {
                for adjacent in boundary.arcs.windows(2) {
                    let CircularRimEndpoint::Root(index) = adjacent[0].endpoints[1] else {
                        return Err(refused("Missing root between circular arcs"));
                    };
                    ensure_equal!(adjacent[1].endpoints[0], CircularRimEndpoint::Root(index));
                    let [a, b] = [adjacent[0].edge, adjacent[1].edge];
                    rooted_pairs.insert(([a.min(b), a.max(b)], self.roots[index].vertex));
                }
            }
        }
        let mut report = RimCrossContourAudit {
            separated_pairs: 0, shared_edge_pairs: 0, vertex_incident_pairs: 0, vertex_only_pairs: 0,
            unresolved: Vec::new(), cells: 0,
        };
        for (edge_a, span_a) in &a {
            for (edge_b, span_b) in &b {
                if edge_a == edge_b {
                    report.shared_edge_pairs += 1;
                    continue;
                }
                let vertices = self.model.edges[*edge_a].vertices;
                let mut common = self.model.edges[*edge_b].vertices.into_iter()
                    .filter(|v| vertices.contains(v));
                if let Some(vertex) = common.next() {
                    report.vertex_incident_pairs += 1;
                    let key = [(*edge_a).min(*edge_b), (*edge_a).max(*edge_b)];
                    if common.next().is_none() && (rooted_pairs.contains(&(key, vertex))
                        || spans_meet_only_at_vertex(span_a, span_b, self.model.vertices[vertex].point))
                    {
                        report.vertex_only_pairs += 1;
                    }
                    continue;
                }
                if report.cells < max_cells {
                    let proof = crate::face_domain::separate_exact_pcurve_spans(
                        span_a, span_b, (max_cells - report.cells).min(4096),
                    )?;
                    report.cells += proof.cells;
                    if proof.separated {
                        report.separated_pairs += 1;
                        continue;
                    }
                }
                report.unresolved.push([*edge_a, *edge_b]);
            }
        }
        Ok(report)
    }

    /// Prove contact only along the shared straight segments of two planar
    /// faces when one face lies in an open wedge avoided by the other loop.
    pub fn prove_planar_wedge_contact(
        &self, faces: [usize; 2], max_cells: usize,
    ) -> Result<bool> {
        use num_rational::BigRational as Q;
        use num_traits::Zero;
        use std::cmp::Ordering::{Equal, Greater, Less};

        let cross = self.inspect_cross_contour(faces, max_cells)?;
        if !cross.unresolved.is_empty() || cross.vertex_incident_pairs != cross.vertex_only_pairs
            || cross.shared_edge_pairs != 2 {
            return Ok(false);
        }
        let wires = faces.map(|face| self.model.faces[face].outer);
        for (face, wire) in faces.into_iter().zip(wires) {
            if !self.inspect_planar_contour(face, wire, max_cells)?.simple {
                return Ok(false);
            }
        }
        let spans = [
            self.enclosing_planar_spans(faces[0], wires[0])?,
            self.enclosing_planar_spans(faces[1], wires[1])?,
        ];
        let boundaries = circular_rim_rooted_boundaries(&self.model, &self.roots)?;
        let lines: Vec<_> = boundaries.iter().flat_map(|b| b.lines.iter().map(move |line| (b,line)))
            .filter(|(_, line)| spans.iter().all(|loop_| loop_.iter().any(|(edge, _)| *edge == line.edge)))
            .collect();
        let [(a, line_a), (b, line_b)] = lines.as_slice() else { return Ok(false) };
        let rational = |v| Q::from_float(v).unwrap();
        let delta = |line: &CircularRimLine| -> [Q; 2] {
            std::array::from_fn(|i| rational(line.carrier[1][i]) - rational(line.carrier[0][i]))
        };
        let [dx, dy] = delta(line_a);
        let [ex, ey] = delta(line_b);
        if (dx * ey - dy * ex).is_zero() {
            return Ok(false);
        }
        let sides = |boundary: &CircularRimBoundary, line: &CircularRimLine,
                     edge: usize, span: &crate::face_domain::ExactPcurveSpan| {
            let [dx, dy] = delta(line);
            let [x, y, _] = line.carrier[0].map(rational);
            let signs: Vec<_> = span.poles.iter().map(|p| {
                (&dx * (&p[1] - &y * &p[2]) - &dy * (&p[0] - &x * &p[2])).cmp(&Q::zero())
            }).collect();
            let mut side = [signs.iter().all(|&s| s != Less), signs.iter().all(|&s| s != Greater)];
            if !side[0] && !side[1] {
                let root = line.endpoints.iter().find_map(|endpoint| {
                    if let CircularRimEndpoint::Root(index) = *endpoint { Some(index) } else { None }
                });
                if let Some(index) = root {
                    if self.roots[index].arcs.contains(&edge) && boundary.arcs.iter()
                        .any(|arc| arc.edge == edge && arc.endpoints.contains(&CircularRimEndpoint::Root(index)))
                        && signs.first() != signs.last()
                    {
                        // The full carrier has only one intersection with
                        // this line. A parameter between the two enclosing
                        // ends and strictly outside the root bracket fixes
                        // the sign throughout the active interval interior.
                        let [lo, hi] = self.roots[index].parameter_interval().map(rational);
                        let mid = (&span.interval[0] + &span.interval[1]) / Q::from_integer(2.into());
                        if mid < lo || mid > hi {
                            let mut residuals: Vec<_> = span.poles.iter().map(|p| {
                                &dx * (&p[1] - &y * &p[2]) - &dy * (&p[0] - &x * &p[2])
                            }).collect();
                            let two = Q::from_integer(2.into());
                            while residuals.len() > 1 {
                                residuals = residuals.windows(2).map(|p| (&p[0] + &p[1]) / &two).collect();
                            }
                            side = match residuals[0].cmp(&Q::zero()) {
                                Greater => [true, false], Less => [false, true], Equal => [false, false],
                            };
                        }
                    }
                }
            }
            side
        };
        let classification = spans.each_ref().map(|loop_| loop_.iter().map(|(edge, span)| {
            [sides(a, line_a, *edge, span), sides(b, line_b, *edge, span)]
        }).collect::<Vec<_>>());
        for inside in 0..2 {
            let [outer, other] = [&classification[inside], &classification[1 - inside]];
            for first in 0..2 {
                for second in 0..2 {
                    if outer.iter().all(|s| s[0][first] && s[1][second])
                        && other.iter().all(|s| s[0][1 - first] || s[1][1 - second])
                    {
                        // The open wedge is connected and unbounded. It is
                        // disjoint from the other Jordan boundary, therefore
                        // belongs to that boundary's unbounded component.
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// Qualify the contact of a split transition row with its two planar
    /// owners. Contact on the other owner's arcs is possible only at the
    /// shared line roots, which are also endpoints of the owned arcs.
    pub fn inspect_split_row_contacts(
        &self, max_cells: usize, exact_work: u64,
    ) -> Result<Vec<([usize; 2], Vec<usize>)>> {
        use CircularRimEndpoint::{CarrierEnd, CarrierStart, Root};
        let model = &self.model;
        let agreement = crate::boundary_agreement::verify_exact_active_edges(model, exact_work)?;
        let contacts = circular_rim_rooted_boundaries(model, &self.roots)?;
        let mut results = Vec::new();
        for boundary in contacts {
            let owners: BTreeSet<_> = boundary.arcs.iter().map(|arc| arc.planar_face).collect();
            let [plane_a, plane_b]: [usize; 2] = match owners.into_iter().collect::<Vec<_>>().try_into() {
                Ok(owners) => owners,
                Err(_) => continue,
            };
            let [line_a, line_b] = boundary.lines.as_slice() else { continue };
            let root_index = |line: &CircularRimLine| line.endpoints.iter().find_map(|end| {
                if let Root(i) = end { Some(*i) } else { None }
            });
            let (Some(a), Some(b)) = (root_index(line_a), root_index(line_b)) else { continue };
            let [first, middle, last] = boundary.arcs.as_slice() else { continue };
            if first.endpoints != [CarrierStart, Root(a)] || middle.endpoints != [Root(a), Root(b)]
                || last.endpoints != [Root(b), CarrierEnd]
                || first.planar_face != last.planar_face || first.planar_face == middle.planar_face
                || !boundary.lines.iter().all(|line| [plane_a, plane_b].iter()
                    .all(|face| line.planar_joins.iter().any(|join| join.face == *face
                        && join.wire == model.faces[*face].outer)))
            {
                continue;
            }
            let face = &model.faces[boundary.transition_face];
            let patch = &face.surface;
            let end = patch.knots_v[patch.control_points[0].len()];
            if patch.periodic_v || patch.control_points[0].len() != patch.degree_v + 1
                || patch.knots_v[patch.degree_v] != 0.
                || patch.knots_v.iter().any(|&v| v != 0. && v != end)
                || !patch.control_points.iter().flatten().all(|p| p[2] >= 0.)
                || !patch.control_points.iter().all(|row| row[0][2] == 0. && row[patch.degree_v][2] > 0.)
            {
                continue;
            }
            let endpoints = |endpoint| match endpoint {
                CarrierStart => boundary.carrier.domain()[0],
                CarrierEnd => boundary.carrier.domain()[1],
                Root(i) => self.roots[i].source.point.parameter,
            };
            let all_edges_exact = boundary.arcs.iter().all(|arc| {
                let expected = arc.endpoints.map(endpoints);
                let patch_use = model.loops[face.outer].coedges.iter().find(|c| c.edge == arc.edge);
                patch_use.is_some_and(|c| {
                    c.pcurve.degree == 1 && !c.pcurve.periodic && !c.reversed
                        && c.pcurve.control_points == [vec![expected[0], 0.], vec![expected[1], 0.]]
                        && c.trim().is_some_and(|trim| trim.curve_parameter == expected
                            && trim.pcurve_parameter == c.pcurve.domain())
                }) && [boundary.transition_face, arc.planar_face].iter().all(|&owner| {
                    agreement.uses.iter().any(|use_| use_.face == owner && use_.edge == arc.edge
                        && use_.decision.as_ref().is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal))
                })
            });
            if !all_edges_exact || !self.prove_planar_wedge_contact([plane_a, plane_b], max_cells)? {
                continue;
            }
            for plane in [plane_a, plane_b] {
                let transition = boundary.transition_face;
                let edges = boundary.arcs.iter().filter(|arc| arc.planar_face == plane)
                    .map(|arc| arc.edge).collect();
                results.push(([plane.min(transition), plane.max(transition)], edges));
            }
        }
        Ok(results)
    }

    /// Ordered joins whose two source carriers meet at exactly one point.
    /// The isolated root belongs to both active symbolic intervals.
    pub fn unique_root_contacts(&self) -> Result<Vec<(CircularRimPlanarJoin, usize)>> {
        use CircularRimEndpoint::{CarrierEnd, CarrierStart, Root};
        let boundaries = circular_rim_rooted_boundaries(&self.model, &self.roots)?;
        let mut contacts = Vec::new();
        for boundary in &boundaries {
            for line in &boundary.lines {
                let ([CarrierStart, Root(index)] | [Root(index), CarrierEnd]) = line.endpoints else {
                    return Err(refused("Invalid rooted line interval"));
                };
                let root = &self.roots[index];
                for join in line.planar_joins {
                    let arc = boundary.arcs.iter().find(|arc| {
                        arc.planar_face == join.face && root.arcs.contains(&arc.edge)
                            && join.edges.contains(&arc.edge)
                    }).ok_or_else(|| refused("Root join has no incident arc"))?;
                    ensure!(arc.endpoints.contains(&Root(index)));
                    ensure!(root.source.matches_carrier(&boundary.carrier));
                    // Reverification isolates a unique root over the full
                    // quadratic carrier and proves it interior to this line.
                    contacts.push((join, index));
                }
            }
        }
        Ok(contacts)
    }
}

fn strictly_ordered_span(span: &crate::face_domain::ExactPcurveSpan) -> bool {
    use num_rational::BigRational as Q;
    use std::cmp::Ordering;
    let zero = Q::from_integer(0.into());
    let one = Q::from_integer(1.into());
    [[&one, &zero], [&zero, &one]].into_iter().any(|axis| {
        matches!(crate::face_domain::exact_pcurve_span_projection_order(span, axis),
            Some(Ordering::Less | Ordering::Greater))
    })
}

fn spans_meet_only_at_vertex(
    a: &crate::face_domain::ExactPcurveSpan,
    b: &crate::face_domain::ExactPcurveSpan,
    point: [f64; 3],
) -> bool {
    use crate::face_domain::{ExactPcurveSpan, exact_pcurve_spans_share_only_join};
    use num_rational::BigRational as Q;
    let [x, y, _] = point.map(|v| Q::from_float(v).unwrap());
    let at_vertex = |p: &[Q; 3]| p[0] == &x * &p[2] && p[1] == &y * &p[2];
    let direction = |s: &ExactPcurveSpan, incoming: bool| {
        let first = at_vertex(&s.poles[0]);
        let last = at_vertex(s.poles.last().unwrap());
        if first == last { return None; }
        let mut poles = s.poles.clone();
        if first == incoming { poles.reverse(); }
        Some(ExactPcurveSpan { poles, interval: s.interval.clone() })
    };
    direction(a, true).zip(direction(b, false))
        .is_some_and(|(a,b)| exact_pcurve_spans_share_only_join(&a, &b))
}

pub fn sew_circular_rim_g2_rooted(
    model: &Model, selected: &[usize], setback: f64,
) -> Result<Option<RootedCircularRim>> {
    sew_circular_rim_g2_with_active_candidate(model, selected, setback)
        .map(|(_, rooted)| rooted)
}

/// Construct the editable candidate and the display model in the same pass.
pub fn sew_circular_rim_g2_with_active_candidate(
    source: &Model, selected: &[usize], setback: f64,
) -> Result<(Model, Option<RootedCircularRim>)> {
    let mut roots = Vec::new();
    let (sampled, candidate, transition_faces) =
        sew_active_rim(source, selected, setback, Some(&mut roots))?;
    let Some(model) = candidate else {
        return Ok((sampled, None));
    };
    let boundaries = circular_rim_rooted_boundaries(&model, &roots)?;
    for boundary in &boundaries {
        for arc in &boundary.arcs {
            let expected = arc.endpoints.map(|endpoint| match endpoint {
                CircularRimEndpoint::CarrierStart => boundary.carrier.domain()[0],
                CircularRimEndpoint::CarrierEnd => boundary.carrier.domain()[1],
                CircularRimEndpoint::Root(i) => roots[i].source.point.parameter,
            });
            ensure_equal!(model.edges[arc.edge].curve, boundary.carrier);
            for face in [boundary.transition_face, arc.planar_face] {
                let face = &model.faces[face];
                let uses = std::iter::once(face.outer).chain(face.holes.iter().copied())
                    .flat_map(|wire| &model.loops[wire].coedges)
                    .filter(|coedge| coedge.edge == arc.edge)
                    .collect::<Vec<_>>();
                ensure_equal!(uses.len(), 1);
                ensure!(uses[0].trim().is_some_and(|trim| trim.curve_parameter == expected));
            }
        }
    }
    Ok((sampled, Some(RootedCircularRim { model, roots, boundaries, transition_faces })))
}

/// Closure in the rooted contour representation, alongside the independent
/// report on the floating-point B-rep intervals.
pub struct RootedCircularRimClosure {
    pub numeric: crate::boundary_agreement::ExactReport,
    /// Each entry identifies a numeric mismatch and the root that joins it.
    pub root_joins: Vec<(crate::boundary_agreement::TrimmedJoinIssue, usize)>,
    pub all_rooted_contours_closed: bool,
}

pub fn inspect_circular_rim_g2_rooted_closure(
    model: &Model, selected: &[usize], setback: f64, max_work: u64,
) -> Result<Option<RootedCircularRimClosure>> {
    let Some(rim) = sew_circular_rim_g2_rooted(model, selected, setback)? else {
        return Ok(None);
    };
    rim.audit_closure(max_work).map(Some)
}

impl RootedCircularRim {
    pub fn audit_closure(&self, max_work: u64) -> Result<RootedCircularRimClosure> {
        let numeric = crate::boundary_agreement::verify_exact_active_edges(&self.model, max_work)?;
        let mut declared = BTreeMap::new();
        for (join, index) in self.unique_root_contacts()? {
            ensure!(declared.insert((join.face, join.wire, join.edges), index).is_none());
        }
        let root_joins: Vec<_> = numeric.trimmed_join_issues.iter().filter_map(|issue| {
            let &root = declared.get(&(issue.face, issue.wire, issue.edges))?;
            (issue.equal == Some(false) && self.roots[root].vertex == issue.vertex)
                .then(|| (issue.clone(), root))
        }).collect();
        let all_rooted_contours_closed = numeric.joins.iter().all(|&(face, wire, closed)| {
            if closed == Some(true) {
                return true;
            }
            if closed != Some(false) {
                return false;
            }
            let mismatches = numeric.trimmed_join_issues.iter()
                .filter(|issue| issue.face == face && issue.wire == wire).count();
            mismatches > 0 && root_joins.iter()
                .filter(|(issue, _)| issue.face == face && issue.wire == wire).count() == mismatches
        });
        Ok(RootedCircularRimClosure { numeric, root_joins, all_rooted_contours_closed })
    }
}

fn sew_active_rim(
    model: &Model, selected: &[usize], setback: f64,
    roots: Option<&mut Vec<CircularRimRoot>>,
) -> Result<(Model, Option<Model>, std::ops::Range<usize>)> {
    let mut active = None;
    let (sampled, first_transition) = if let Some((merged, selected)) = circular_rim_planar_merge::merge_rim_shards(model, selected)? {
        let mut sampled = sew_circular_rim_g2_impl(&merged, &selected, setback, Some(&mut active), roots)?;
        sampled.refresh_change_set(&[model]);
        if let Some(candidate) = &mut active {
            candidate.refresh_change_set(&[model]);
        }
        (sampled, merged.faces.len())
    } else {
        (
            sew_circular_rim_g2_impl(model, selected, setback, Some(&mut active), roots)?,
            model.faces.len(),
        )
    };
    let transition_faces = first_transition..sampled.faces.len();
    Ok((sampled, active, transition_faces))
}

fn sew_circular_rim_g2_impl(
    model: &Model, selected: &[usize], setback: f64,
    active_output: Option<&mut Option<Model>>,
    roots: Option<&mut Vec<CircularRimRoot>>,
) -> Result<Model> {
    ensure!(model.bodies.len() == 1 && model.shells.len() == 1 && model.shells[0].closed);
    let prepared = prepare_circular_rim_g2(model, selected, setback)?;
    let mut rim_edges = BTreeSet::new();
    let mut rim_vertices = BTreeSet::new();
    // Keep each root event with the single vertex it owns. Both the
    // circular subranges and the retained linear edge use that event.
    let mut split_lines = BTreeMap::<usize, (RimLineContact, usize)>::new();
    let mut root_incidence = Vec::new();
    let mut assembled = model.clone();
    let mut planar_carriers = BTreeMap::new();
    let mut active_carriers = BTreeMap::new();
    let mut new_planar = BTreeMap::<usize, Vec<Coedge>>::new();
    let mut plane_vertices = BTreeMap::new();
    let mut side_edges = BTreeMap::<usize, usize>::new();
    let planar_faces: Vec<_> = model
        .faces
        .iter()
        .enumerate()
        .filter(|(_, face)| {
            face.surface.degree_u == 1
                && face.surface.degree_v == 1
                && face
                    .surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[2] == 0.)
        })
        .map(|(i, _)| Ok((i, FaceDomain::new(model, i, 1e-10)?)))
        .collect::<Result<_>>()?;
    for item in prepared {
        let index = item.edge;
        let mut patch = item.transition;
        for (col, v) in [0, 2].into_iter().zip(model.edges[index].vertices) {
            if let Some(&owned) = side_edges.get(&v) {
                let shared = &assembled.edges[owned].curve.control_points;
                ensure!(
                    patch.control_points[col]
                        .iter()
                        .zip(shared)
                        .all(|(a, b)| crate::distance(a, b) < model.tolerance_mm)
                );
                patch.control_points[col].clone_from(shared);
            }
        }
        rim_edges.insert(index);
        rim_vertices.extend(model.edges[index].vertices);
        let boundary = patch.iso(Axis::V, 0.)?;
        let mut roots_by_parameter = Vec::new();
        let mut planar_uses = vec![0; model.edges.len()];
        for (face, _) in &planar_faces {
            let face = &model.faces[*face];
            for loop_index in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for coedge in &model.loops[loop_index].coedges {
                    planar_uses[coedge.edge] += 1;
                }
            }
        }
        for (edge_index, edge) in model.edges.iter().enumerate().filter(|(i, edge)| {
            planar_uses[*i] == 2
                && edge.curve.degree == 1
                && edge
                    .vertices
                    .iter()
                    .any(|v| model.edges[index].vertices.contains(v))
        }) {
            // The retained end also bounds other edges of the Boolean.
            // Author the new straight segment through that shared point,
            // before isolating the other end on the transition carrier.
            let [first, last] = edge.curve.control_points.as_slice() else {
                return Err(refused("Rim partition requires a single straight span"));
            };
            let mut ends = [point3(first.clone())?, point3(last.clone())?];
            let rim_vertex = |vertex| model.edges[index].vertices.contains(&vertex);
            let retained = match edge.vertices.map(rim_vertex) {
                [true, false] => 1,
                [false, true] => 0,
                _ => continue,
            };
            let shared = model.vertices[edge.vertices[retained]].point;
            ensure!(crate::distance(&shared, &ends[retained]) <= model.tolerance_mm);
            ends[retained] = shared;
            let Some(hit) = rim_line_contact(&boundary, ends, [0., 0., 1.], 1e-9)? else {
                continue;
            };
            let vertex = assembled.vertices.len();
            assembled.vertices.push(Vertex { point: hit.point.point });
            roots_by_parameter.push(edge_index);
            ensure!(split_lines.insert(edge_index, (hit, vertex)).is_none());
        }
        roots_by_parameter.sort_by(|a, b| {
            split_lines[a].0.point.parameter_interval[0]
                .total_cmp(&split_lines[b].0.point.parameter_interval[0])
        });
        let mut previous_root_end = boundary.domain()[0];
        for edge in &roots_by_parameter {
            let contact = &split_lines[edge].0;
            if active_output.is_some() {
                ensure!(contact.reverify()?);
            }
            let root = &contact.point;
            let [lo, hi] = root.parameter_interval;
            ensure!(previous_root_end < lo && lo <= root.parameter && root.parameter <= hi);
            ensure!(hi < boundary.domain()[1]);
            previous_root_end = hi;
        }
        let face = item.cylinder_face;
        let support = &model.faces[face].surface;
        let contact_v = item.contact_v;
        let mut shortened = support.trim([0., 1., contact_v, 1.])?;
        let cylinder_contact = shortened.iso(Axis::V, contact_v)?;
        let patch_contact = patch.iso(Axis::V, 1.)?;
        ensure_equal!(cylinder_contact.degree, patch_contact.degree);
        ensure_equal!(cylinder_contact.knots, patch_contact.knots);
        for (support_pole, patch_pole) in cylinder_contact
            .control_points
            .iter()
            .zip(&patch_contact.control_points)
        {
            ensure!(
                support_pole
                    .iter()
                    .zip(patch_pole)
                    .all(|(a, b)| (a - b).abs() < 1e-10)
            );
        }
        let support_scale = cylinder_contact.weights[0];
        let patch_scale = patch_contact.weights[0];
        ensure!(
            cylinder_contact
                .weights
                .iter()
                .zip(&patch_contact.weights)
                .all(|(a, b)| (a / support_scale - b / patch_scale).abs() < 1e-12)
        );
        let rim_pair = model.edges[index].vertices;
        for (pos, v) in rim_pair.into_iter().enumerate() {
            if let std::collections::btree_map::Entry::Vacant(entry) = plane_vertices.entry(v) {
                let u = pos as f64;
                let side = patch.iso(Axis::U, u)?;
                let plane_v = assembled.vertices.len();
                assembled.vertices.push(Vertex {
                    point: point3(side.evaluate(0.)?.point)?,
                });
                assembled.vertices[v].point = point3(side.evaluate(1.)?.point)?;
                entry.insert(plane_v);
                let edge = assembled.edges.len();
                assembled.edges.push(Edge {
                    curve: side,
                    vertices: [plane_v, v],
                    degenerate: false,
                });
                side_edges.insert(v, edge);
            }
        }
        for (row, pole) in shortened
            .control_points
            .iter_mut()
            .zip(&patch_contact.control_points)
        {
            row[0].clone_from(pole);
        }
        // Restricting the axial parameter leaves each constant weight row
        // unchanged. Keep the authored weights instead of the rounded blend.
        for (row, source) in shortened.weights.iter_mut().zip(&support.weights) {
            if source.iter().all(|&weight| weight == source[0]) {
                row.fill(source[0]);
            }
        }
        assembled.faces[face].surface = shortened;
        assembled.edges[index].curve = patch_contact;
        let cylinder_loop = model.faces[face].outer;
        for coedge in &mut assembled.loops[cylinder_loop].coedges {
            for pole in &mut coedge.pcurve.control_points {
                if pole[1] == 0. {
                    pole[1] = contact_v;
                }
            }
        }
        let mut patch_loop = Vec::new();
        let line = |a: [f64; 2], b: [f64; 2]| Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![a.to_vec(), b.to_vec()],
            weights: vec![1., 1.],
            periodic: false,
        };

        let mut endpoints = Vec::with_capacity(roots_by_parameter.len() + 2);
        endpoints.push((0., plane_vertices[&rim_pair[0]]));
        endpoints.extend(roots_by_parameter.iter().map(|edge| {
            let (root, vertex) = &split_lines[edge];
            (root.point.parameter, *vertex)
        }));
        endpoints.push((1., plane_vertices[&rim_pair[1]]));
        let first_arc = assembled.edges.len();
        let mut preceding: Option<Vec<f64>> = None;
        for interval in endpoints.windows(2) {
            let [(start, start_vertex), (end, end_vertex)] = [interval[0], interval[1]];
            let range = [start, end];
            // Keep the complete boundary's authored rational poles. A full
            // trim round-trips them through homogeneous coordinates and can
            // change a pole by one ulp, even without a parameter cut.
            let segment = if range == boundary.domain() {
                boundary.clone()
            } else {
                boundary.trim(range[0], range[1])?
            };
            let patch_pcurve = line([range[0], 0.], [range[1], 0.]);
            // A clamped iso-column copies the original rational basis
            // exactly. Restriction with the same U clock preserves identity.
            let [lo, hi] = boundary.domain();
            ensure_equal!(patch.iso(Axis::V, 0.)?, boundary);
            ensure!(lo <= start && start < end && end <= hi);
            let mut owner = None;
            for (face, domain) in &planar_faces {
                let candidate =
                    rim_contact_on_affine_plane(&segment, &model.faces[*face].surface, 1e-9)?;
                let point = candidate.evaluate((range[0] + range[1]) / 2.)?.point;
                if point.iter().all(|u| (0. ..=1.).contains(u)) {
                    let box_uv = [[point[0]; 2], [point[1]; 2]];
                    if domain.classify(box_uv, 8192)?.location == Location::Inside {
                        ensure!(owner.replace((*face, candidate)).is_none());
                    }
                }
            }
            let (face, mut pcurve) =
                owner.ok_or_else(|| refused("Trim interval has no planar owner"))?;
            let mut segment = segment;
            for c in [&mut segment, &mut pcurve] {
                let [lo, hi] = c.domain();
                for knot in &mut c.knots {
                    *knot = (*knot - lo) / (hi - lo);
                }
            }
            let new_edge = assembled.edges.len();
            planar_carriers.insert(new_edge, (boundary.clone(), [range[0], range[1]]));
            assembled.edges.push(Edge {
                curve: segment.clone(),
                vertices: [start_vertex, end_vertex],
                degenerate: false,
            });
            new_planar
                .entry(face)
                .or_default()
                .push(Coedge::new(new_edge, false, pcurve));
            patch_loop.push(Coedge::new(new_edge, false, patch_pcurve));
            let start = segment.evaluate(0.)?.point;
            if let Some(end) = preceding.take() {
                ensure!(end.iter().zip(start).all(|(a, b)| (a - b).abs() < 1e-10));
            }
            preceding = Some(segment.evaluate(1.)?.point);
        }
        let [a, b] = rim_pair;
        patch_loop.extend([
            Coedge::new(side_edges[&b], false, line([1., 0.], [1., 1.])),
            Coedge::new(index, true, line([1., 1.], [0., 1.])),
            Coedge::new(side_edges[&a], true, line([0., 1.], [0., 0.])),
        ]);
        let outer = assembled.loops.len();
        assembled.loops.push(Loop {
            coedges: patch_loop,
        });
        let patch_face = assembled.faces.len();
        if roots.is_some() {
            root_incidence.extend(roots_by_parameter.iter().enumerate().map(|(i, &line)|
                (line, [first_arc+i, first_arc+i+1], patch_face)
            ));
        }
        assembled.faces.push(Face {
            surface: patch,
            outer,
            holes: vec![],
        });
        assembled.shells[0].faces.push(FaceUse {
            face: patch_face,
            reversed: false,
        });
    }
    let rebuilt_planar: BTreeSet<_> = new_planar.keys().copied().collect();
    for (face, mut contour) in new_planar {
        let original = &model.faces[face];
        ensure!(original.holes.iter().all(|&hole| model.loops[hole].coedges.iter()
            .all(|use_| !rim_edges.contains(&use_.edge) && !split_lines.contains_key(&use_.edge))));
        for coedge in &model.loops[original.outer].coedges {
            if rim_edges.contains(&coedge.edge) {
                continue;
            }
            if let Some((root, root_vertex)) = split_lines.get(&coedge.edge) {
                let end = model.edges[coedge.edge]
                    .vertices
                    .iter()
                    .position(|v| rim_vertices.contains(v))
                    .ok_or_else(|| refused("Split line does not meet the selected rim"))?;
                let edge = &mut assembled.edges[coedge.edge];
                edge.vertices[end] = *root_vertex;
                edge.curve.control_points[end] = root.point.point.to_vec();
                edge.curve.control_points[1 - end] =
                    model.vertices[edge.vertices[1 - end]].point.to_vec();
                let mut directed = edge.curve.clone();
                if coedge.reversed {
                    directed.control_points.reverse();
                    directed.weights.reverse();
                }
                let pcurve = rim_contact_on_affine_plane(&directed, &original.surface, 1e-9)?;
                contour.push(Coedge::new(coedge.edge, coedge.reversed, pcurve));
            } else {
                contour.push(coedge.clone());
            }
        }
        let traversal = |c: &Coedge| {
            let [a, b] = assembled.edges[c.edge].vertices;
            if c.reversed { [b, a] } else { [a, b] }
        };
        let first = contour
            .pop()
            .ok_or_else(|| refused("Empty retained planar contour"))?;
        let [start, mut end] = traversal(&first);
        let mut ordered = vec![first];
        while !contour.is_empty() {
            let mut successors = contour
                .iter()
                .enumerate()
                .filter(|(_, edge)| traversal(edge)[0] == end);
            let (next, _) = successors
                .next()
                .ok_or_else(|| refused("Retained planar contour has a gap"))?;
            ensure!(successors.next().is_none());
            let c = contour.swap_remove(next);
            end = traversal(&c)[1];
            ordered.push(c);
        }
        ensure_equal!(start, end);
        let outer_count = ordered.len();
        for &hole in &original.holes {
            ordered.extend(assembled.loops[hole].coedges.iter().cloned());
        }
        if use_cartesian_planar_chart(&mut assembled, face, &mut ordered)? {
            let mut hole_uses = ordered.split_off(outer_count).into_iter();
            for &hole in &original.holes {
                let count = assembled.loops[hole].coedges.len();
                assembled.loops[hole].coedges = hole_uses.by_ref().take(count).collect();
            }
            for coedge in &ordered {
                let Some((carrier, range)) = planar_carriers.remove(&coedge.edge) else {
                    continue;
                };
                let mut pcurve = carrier.clone();
                for pole in &mut pcurve.control_points {
                    pole.truncate(2);
                }
                // The chart above is the exact map (u,v) -> (u,v,z).
                // XY projection preserves the entire homogeneous clock;
                // certify the restricted pcurve fits the chart, even when
                // the unused poles of the carrier lie outside it.
                let chart = &assembled.faces[face].surface;
                let z = chart.control_points[0][0][2];
                ensure!(carrier.control_points.iter().all(|p| p[2] == z));
                let exact = |v| num_rational::BigRational::from_float(v).unwrap();
                let bounds = [&chart.knots_u, &chart.knots_v]
                    .map(|knots| [exact(knots[1]), exact(knots[2])]);
                for span in crate::profile::pcurve_trim::exact_pcurve_spans(&pcurve, range.map(exact))? {
                    for pole in span.poles {
                        ensure!(pole[2] > exact(0.));
                        ensure!((0..2).all(|k| {
                            &bounds[k][0] * &pole[2] <= pole[k]
                                && pole[k] <= &bounds[k][1] * &pole[2]
                        }));
                    }
                }
                if active_output.is_some() && range != carrier.domain() {
                    active_carriers.insert(coedge.edge, (carrier, pcurve, range, original.outer));
                }

            }
        } else {
            ordered.truncate(outer_count);
            close_planar_pcurve_joins(&mut ordered)?;
        }
        assembled.loops[original.outer].coedges = ordered;
    }
    let vertices = &assembled.0.vertices;
    for (i, e) in assembled
        .0
        .edges
        .iter_mut()
        .enumerate()
        .take(model.edges.len())
    {
        if rim_edges.contains(&i) {
            continue;
        }
        for (end, v) in e.vertices.into_iter().enumerate() {
            if rim_vertices.contains(&v) {
                ensure_equal!(e.curve.degree, 1);
                e.curve.control_points[end] = vertices[v].point.to_vec();
            }
        }
    }
    for face in 0..model.faces.len() {
        let retained = &assembled.faces[face];
        if rebuilt_planar.contains(&face) || !retained.holes.is_empty() {
            continue;
        }
        let outer = retained.outer;
        let mut contour = assembled.loops[outer].coedges.clone();
        if use_cartesian_planar_chart(&mut assembled, face, &mut contour)? {
            assembled.loops[outer].coedges = contour;
        }
    }
    bind_vertical_rectangles_to_vertices(&mut assembled)?;
    assembled.inherit_topology_ids(&[model]);
    bind_retained_wall_corners(&mut assembled, &rim_edges)?;
    bind_inherited_curved_wall_corners(&mut assembled, &rim_edges)?;
    bind_straight_edges_to_exact_lifts(&mut assembled, &rim_edges)?;
    assembled.validate()?;
    if let Some(output) = active_output.filter(|_| !active_carriers.is_empty()) {
        let mut active = assembled.clone();
        for (wire_id, wire) in active.loops.iter_mut().enumerate() {
            for use_ in &mut wire.coedges {
                let Some((_, planar_pcurve, range, planar_loop)) =
                    active_carriers.get(&use_.edge)
                else {
                    continue;
                };
                ensure!(!use_.reversed);
                let uv_range = if wire_id == *planar_loop {
                    use_.pcurve.clone_from(planar_pcurve);
                    *range
                } else {
                    use_.pcurve.domain()
                };
                *use_ = use_.clone().with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: *range,
                    pcurve_parameter: uv_range,
                    periodic_lift: [[0; 2]; 2],
                })?;
            }
        }
        for (index, (carrier, _, _, _)) in active_carriers {
            active.edges[index].curve = carrier;
        }
        active.validate_active_edge_geometry()?;
        *output = Some(active);
    }

    // The sampled validator already checked the immutable topology and UV
    // loops. Continue with the full-interval geometry check on that model.
    let agreement = crate::boundary_agreement::verify_for_defects(&assembled, 100_000)?;
    if let Some(failed) = agreement.uses.iter().find(|reference| {
        reference.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance
    }) {
        return Err(Error::new(
            "BREP_CIRCULAR_RIM_G2_REFUSED",
            format!(
                "Edge {} and face {} do not have confirmed boundary agreement",
                failed.edge, failed.face
            ),
        ));
    }
    ensure!(agreement.complete);

    ensure!(assembled.shells[0].closed);
    ensure_equal!(assembled.shell_genus(0), model.shell_genus(0));
    if let Some(roots) = roots {
        for (line, arcs, transition_face) in root_incidence {
            let (source, vertex) = split_lines.remove(&line)
                .ok_or_else(|| refused("Missing shared rim root"))?;
            let root = CircularRimRoot { vertex, line, arcs, transition_face, source };
            ensure!(root.reverify(&assembled)?);
            roots.push(root);
        }
    }
    Ok(assembled)
}

/// Weld the far corners of a shortened cylindrical support without moving
/// its common transition curve. Keep the adjustment only if the complete
/// affected transition seam still passes the geometric G2 checks.
fn bind_retained_wall_corners(model: &mut Model, rim_edges: &BTreeSet<usize>) -> Result<()> {
    use crate::sweep_smoothness::geometric::{self, Tolerances};
    let tolerance = model.tolerance_mm;
    for face in 0..model.faces.len() {
        let f = &model.faces[face];
        let surface = &f.surface;
        if surface.degree_v != 1 || surface.control_points[0].len() != 2
            || surface.periodic_u || surface.periodic_v
        {
            continue;
        }
        let wire = &model.loops[f.outer];
        let [u0,u1] = [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]];
        let [v0,v1] = [surface.knots_v[1], surface.knots_v[2]];
        let Some(seam) = wire.coedges.iter().find(|c| {
            rim_edges.contains(&c.edge)
                && c.pcurve.control_points.iter().all(|p| p[1] == v0)
        }).map(|c| c.edge) else { continue };
        let mut replacement = surface.clone();
        let mut moved_vertices = BTreeSet::new();
        let last = surface.control_points.len() - 1;
        for c in &wire.coedges {
            let Some(p) = c.pcurve.control_points.first() else { continue };
            if c.trim().is_some() || p[1] != v1 {
                continue;
            }
            let row = if p[0] == u0 { 0 } else if p[0] == u1 { last } else { continue };
            let vertex = model.edges[c.edge].vertices[usize::from(c.reversed)];
            let point = model.vertices[vertex].point;
            let old = &surface.control_points[row][1];
            if point.as_slice() != old && can_weld_wall_corner(&point, old, tolerance) {
                replacement.control_points[row][1] = point.to_vec();
                moved_vertices.insert(vertex);
            }
        }
        if replacement == *surface {
            continue;
        }
        let mut preserves_lifts = true;
        for c in &wire.coedges {
            if c.trim().is_some() {
                preserves_lifts = false;
                break;
            }
            let curve = &model.edges[c.edge].curve;
            let exact = |surface| -> Result<bool> {
                Ok(nurbs_core::curve_surface_agreement::verify_exact(
                    curve, &c.pcurve, surface, c.reversed, 1_000_000,
                )?.is_some_and(|p| p.outcome == cad_predicates::BezierIdentity::Equal))
            };
            if exact(surface)? && !exact(&replacement)? {
                preserves_lifts = false;
                break;
            }
        }
        if !preserves_lifts {
            if let Some(candidate) = weld_wall_corner_neighborhood(model, &moved_vertices, rim_edges)? {
                *model = candidate;
            }
            continue;
        }
        let saved = std::mem::replace(&mut model.faces[face].surface, replacement);
        let seam_report = geometric::inspect_edges_with_graph_work(
            model, &[seam], Tolerances { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
            100_000, 1_000_000, 100_000_000,
        );
        if !seam_report.is_ok_and(|result| result.report.complete && result.report.within_tolerance) {
            model.faces[face].surface = saved;
        }
    }
    Ok(())
}

/// Reconcile source wall corners elsewhere in the same shell. The
/// neighborhood proof preserves every previously exact edge use.
fn bind_inherited_curved_wall_corners(model: &mut Model, rim_edges: &BTreeSet<usize>) -> Result<()> {
    let rim_vertices: BTreeSet<_> = rim_edges.iter().flat_map(|&edge| model.edges[edge].vertices).collect();
    let mut candidates = BTreeSet::new();
    for face in &model.faces {
        let s = &face.surface;
        if s.degree_u != 2 || s.degree_v != 1 || s.periodic_u || s.periodic_v
            || s.knots_u.len() != 6 || s.knots_v.len() != 4
            || model.loops[face.outer].coedges.iter().any(|c| rim_edges.contains(&c.edge))
        {
            continue;
        }
        let [u,v] = [[s.knots_u[2],s.knots_u[3]], [s.knots_v[1],s.knots_v[2]]];
        if s.knots_u != [u[0],u[0],u[0],u[1],u[1],u[1]]
            || s.knots_v != [v[0],v[0],v[1],v[1]] { continue; }
        for c in &model.loops[face.outer].coedges {
            if c.trim().is_some() || c.pcurve.periodic { continue; }
            let Some(uv) = c.pcurve.control_points.first() else { continue };
            if !u.contains(&uv[0]) || !v.contains(&uv[1]) { continue; }
            let vertex = model.edges[c.edge].vertices[usize::from(c.reversed)];
            let point = model.vertices[vertex].point;
            let old = &s.control_points[2 * usize::from(uv[0] == u[1])][usize::from(uv[1] == v[1])];
            if !rim_vertices.contains(&vertex) && point.as_slice() != old
                && can_weld_wall_corner(&point, old, model.tolerance_mm)
            {
                candidates.insert(vertex);
            }
        }
    }
    for vertex in candidates {
        if let Some(candidate) = weld_wall_corner_neighborhood(model, &BTreeSet::from([vertex]), rim_edges)? {
            *model = candidate;
        }
    }
    Ok(())
}

/// Use the shared vertex segment only when both complete face lifts prove
/// it exactly. The repair changes neither of the supporting surfaces.
fn bind_straight_edges_to_exact_lifts(
    model: &mut Model, protected: &BTreeSet<usize>,
) -> Result<()> {
    let mut uses = vec![Vec::new(); model.edges.len()];
    for (face, f) in model.0.faces.iter().enumerate() {
        for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &model.0.loops[wire].coedges {
                uses[c.edge].push((face, c));
            }
        }
    }
    for (index, edge) in model.0.edges.iter_mut().enumerate() {
        let curve = &edge.curve;
        let [(face_a, a), (face_b, b)] = uses[index].as_slice() else { continue };
        if face_a == face_b || protected.contains(&index) || curve.degree != 1 || curve.periodic
            || curve.control_points.len() != 2 || a.trim().is_some() || b.trim().is_some()
        {
            continue;
        }
        let points = edge.vertices.map(|v| model.0.vertices[v].point);
        if points.iter().zip(&curve.control_points).all(|(a,b)| a.as_slice() == b)
            || !points.iter().zip(&curve.control_points)
                .all(|(a,b)| can_weld_wall_corner(a, b, model.0.tolerance_mm))
        {
            continue;
        }
        let mut candidate = curve.clone();
        candidate.control_points = points.map(|p| p.to_vec()).to_vec();
        let exact = |face: usize, c: &Coedge| -> Result<bool> {
            Ok(nurbs_core::curve_surface_agreement::verify_exact(
                &candidate, &c.pcurve, &model.0.faces[face].surface, c.reversed, 1_000_000,
            )?.is_some_and(|proof| proof.outcome == cad_predicates::BezierIdentity::Equal))
        };
        if exact(*face_a, a)? && exact(*face_b, b)? {
            edge.curve = candidate;
        }
    }
    Ok(())
}

fn can_weld_wall_corner(point: &[f64; 3], old: &[f64], tolerance: f64) -> bool {
    let scale = old.iter().fold(1.0_f64, |s, x| s.max(x.abs()));
    point[2] == old[2] && crate::distance(point, old) <= tolerance.min(32. * f64::EPSILON * scale)
}

fn weld_wall_corner_neighborhood(
    model: &Model, vertices: &BTreeSet<usize>, rim_edges: &BTreeSet<usize>,
) -> Result<Option<Model>> {
    use crate::sweep_smoothness::geometric::{self, Tolerances};
    let mut candidate = model.clone();
    let mut changed_faces = BTreeSet::new();
    for (index, edge) in model.edges.iter().enumerate() {
        if !edge.vertices.iter().any(|v| vertices.contains(v)) { continue; }
        let curve = &edge.curve;
        let n = curve.control_points.len();
        let [a,b] = curve.domain();
        if rim_edges.contains(&index) || curve.periodic
            || !curve.knots[..=curve.degree].iter().all(|&t| t == a)
            || !curve.knots[n..].iter().all(|&t| t == b)
        {
            return Ok(None);
        }
        for (i, v) in edge.vertices.into_iter().enumerate().filter(|(_, v)| vertices.contains(v)) {
            let pole = i * (n - 1);
            let point = model.vertices[v].point;
            if !can_weld_wall_corner(&point, &curve.control_points[pole], model.tolerance_mm) {
                return Ok(None);
            }
            candidate.edges[index].curve.control_points[pole] = point.to_vec();
        }
    }
    for (index, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        if s.periodic_u || s.periodic_v { continue; }
        let degrees = [s.degree_u,s.degree_v];
        let knots = [&s.knots_u,&s.knots_v];
        let size = [s.control_points.len(),s.control_points[0].len()];
        let ranges: [[f64;2];2] = std::array::from_fn(|i| [knots[i][degrees[i]],knots[i][size[i]]]);
        if !(0..2).all(|i| knots[i][..=degrees[i]].iter().all(|&t| t == ranges[i][0])
            && knots[i][size[i]..].iter().all(|&t| t == ranges[i][1]))
        {
            continue;
        }
        for c in std::iter::once(face.outer).chain(face.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
        {
            if c.trim().is_some() || c.pcurve.periodic { continue; }
            let mut vs = model.edges[c.edge].vertices;
            if c.reversed { vs.reverse(); }
            for (i,v) in vs.into_iter().enumerate().filter(|(_,v)| vertices.contains(v)) {
                let uv = if i == 0 { c.pcurve.control_points.first() } else { c.pcurve.control_points.last() };
                let Some(uv) = uv else { continue };
                if !(0..2).all(|axis| ranges[axis].contains(&uv[axis])) { continue; }
                let [u,w] = std::array::from_fn(|axis| usize::from(uv[axis] == ranges[axis][1]) * (size[axis] - 1));
                let pole = &mut candidate.faces[index].surface.control_points[u][w];
                let point = model.vertices[v].point;
                if !can_weld_wall_corner(&point, pole, model.tolerance_mm) { return Ok(None); }
                if point.as_slice() != pole {
                    *pole = point.to_vec();
                    changed_faces.insert(index);
                }
            }
        }
    }
    if changed_faces.is_empty() || candidate.validate_continuous(100_000).is_err() {
        return Ok(None);
    }
    let before = crate::boundary_agreement::verify_exact(model, 1_000_000)?;
    let after = crate::boundary_agreement::verify_exact(&candidate, 1_000_000)?;
    let equal = |entry: &crate::boundary_agreement::ExactUse| entry.decision.as_ref()
        .is_some_and(|proof| proof.outcome == cad_predicates::BezierIdentity::Equal);
    if before.uses.iter().zip(&after.uses).any(|(a,b)| equal(a) && !equal(b))
        || !before.uses.iter().zip(&after.uses).any(|(a,b)| !equal(a) && equal(b))
        || (before.all_joins_exact && !after.all_joins_exact)
    {
        return Ok(None);
    }
    let seams: BTreeSet<_> = changed_faces.into_iter().flat_map(|f| {
        let face = &model.faces[f];
        std::iter::once(face.outer).chain(face.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges).map(|c| c.edge)
    }).filter(|e| rim_edges.contains(e)).collect();
    for seam in seams {
        let checked = geometric::inspect_edges_with_graph_work(
            &candidate, &[seam], Tolerances { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
            100_000, 1_000_000, 100_000_000,
        );
        if !checked.is_ok_and(|r| r.report.complete && r.report.within_tolerance) {
            return Ok(None);
        }
    }
    Ok(Some(candidate))
}

/// Transfer the existing vertex coordinates to a linear vertical rectangle.
/// The tensor weights are unity, so the maximum corner motion bounds the
/// displacement over the entire chart.
fn bind_vertical_rectangles_to_vertices(model: &mut Model) -> Result<()> {
    let tolerance = model.tolerance_mm;
    for face in 0..model.faces.len() {
        let f = &model.faces[face];
        let s = &f.surface;
        let corners = &s.control_points;
        if !f.holes.is_empty() || s.periodic_u || s.periodic_v
            || s.degree_u != 1 || s.degree_v != 1
            || s.knots_u.len() != 4 || s.knots_v.len() != 4
            || s.weights.iter().flatten().any(|&weight| weight != 1.)
            || !(0..2).any(|axis| corners.iter().flatten().all(|p| p[axis] == corners[0][0][axis]))
        {
            continue;
        }
        let span = |knots: &[f64]| [knots[1], knots[2]];
        let [u,v] = [span(&s.knots_u), span(&s.knots_v)];
        if s.knots_u != [u[0],u[0],u[1],u[1]] || s.knots_v != [v[0],v[0],v[1],v[1]] {
            continue;
        }
        let contour = &model.loops[f.outer].coedges;
        if contour.len() != 4 { continue; }
        let mut mapped = [[None;2];2];
        let mut supported = true;
        for c in contour {
            let p = &c.pcurve;
            let edge = &model.edges[c.edge];
            let [a,b] = p.control_points.as_slice() else { supported = false; break };
            if c.trim().is_some() || p.degree != 1 || p.periodic || edge.curve.degree != 1
                || ![a,b].iter().all(|p| u.contains(&p[0]) && v.contains(&p[1]))
                || (a[0] == b[0]) == (a[1] == b[1])
            {
                supported = false;
                break;
            }
            let [i,j] = [usize::from(a[0] == u[1]), usize::from(a[1] == v[1])];
            let vertex = edge.vertices[usize::from(c.reversed)];
            let point = model.vertices[vertex].point;
            if mapped[i][j].replace(point).is_some()
                || crate::distance(&point, &corners[i][j]) > tolerance
            {
                supported = false;
                break;
            }
        }
        if supported {
            let [[Some(a), Some(b)], [Some(c), Some(d)]] = mapped else { continue };
            model.faces[face].surface.control_points =
                vec![vec![a.to_vec(), b.to_vec()], vec![c.to_vec(), d.to_vec()]];
        }
    }
    Ok(())
}

// The contour has already been ordered by shared topological vertices.
// Give each incident pair one literal UV endpoint and recheck the resulting
// whole 3D lift below the model tolerance before returning the assembly.
fn close_planar_pcurve_joins(coedges: &mut [Coedge]) -> Result<()> {
    const UV_TOLERANCE: f64 = 1e-9;
    for coedge in coedges.iter_mut() {
        let c = &mut coedge.pcurve;
        let [lo, hi] = c.domain();
        ensure!(
            c.knots[..=c.degree].iter().all(|&k| k == lo)
                && c.knots[c.control_points.len()..].iter().all(|&k| k == hi)
        );
        for value in c.control_points.iter_mut().flatten() {
            if *value < 0. && *value > -UV_TOLERANCE {
                *value = 0.;
            } else if *value > 1. && *value < 1. + UV_TOLERANCE {
                *value = 1.;
            }
        }
    }
    for i in 0..coedges.len() {
        let next = (i + 1) % coedges.len();
        let points = &coedges[i].pcurve.control_points;
        let end = &points[points.len() - 1];
        let start = &coedges[next].pcurve.control_points[0];
        if end
            .iter()
            .zip(start)
            .any(|(a, b)| (a - b).abs() > UV_TOLERANCE)
        {
            return Err(refused(
                "Adjacent planar curves do not meet at the shared vertex",
            ));
        }
        coedges[next].pcurve.control_points[0] = end.clone();
    }
    Ok(())
}

// Use homogeneous XY coordinates directly on an axis-aligned planar carrier.
// A power-of-two domain gives an exact affine lift without dividing each
// rational pole by a separately rounded chart scale.
fn use_cartesian_planar_chart(model: &mut Model, face: usize, uses: &mut [Coedge]) -> Result<bool> {
    let support = &model.faces[face].surface;
    let p = &support.control_points;
    if support.degree_u != 1
        || support.degree_v != 1
        || p.len() != 2
        || p[0].len() != 2
        || p[1].len() != 2
        || support.weights.iter().flatten().any(|&weight| weight != 1.)
        || p[0][0][0] != p[0][1][0]
        || p[1][0][0] != p[1][1][0]
        || p[0][0][1] != p[1][0][1]
        || p[0][1][1] != p[1][1][1]
        || p[0][0][0] >= p[1][0][0]
        || p[0][0][1] >= p[0][1][1]
    {
        return Ok(false);
    }
    let height = p[0][0][2];
    if p.iter().flatten().any(|pole| pole[2] != height) {
        return Ok(false);
    }
    if uses.iter().any(|use_| {
        let curve = &model.edges[use_.edge].curve;
        curve.periodic
            || use_.trim().is_some()
            || curve.control_points.iter().any(|pole| pole[2] != height)
            || model.edges[use_.edge]
                .vertices
                .iter()
                .any(|&vertex| model.vertices[vertex].point[2] != height)
    }) {
        return Ok(false);
    }
    let mut chart = support.clone();
    let mut chart_ranges = [[0.; 2]; 2];
    let model_tolerance = model.tolerance_mm;
    for use_ in uses.iter_mut() {
        let edge = &mut model.0.edges[use_.edge];
        let curve = &mut edge.curve;
        let last = curve.control_points.len() - 1;
        for (pole, vertex) in [0, last].into_iter().zip(edge.vertices) {
            let point = model.0.vertices[vertex].point;
            ensure!(crate::distance(&curve.control_points[pole], &point) < model_tolerance);
            curve.control_points[pole] = point.to_vec();
        }
        let mut pcurve = if use_.reversed {
            curve.reverse()?
        } else {
            curve.clone()
        };
        for pole in &mut pcurve.control_points {
            pole.truncate(2);
            for k in 0..2 {
                chart_ranges[k][0] = f64::min(chart_ranges[k][0], pole[k]);
                chart_ranges[k][1] = f64::max(chart_ranges[k][1], pole[k]);
            }
        }
        use_.pcurve = pcurve;
    }
    let bounds = chart_ranges.map(|[lo, hi]| {
        let limit = 2_f64.powf(lo.abs().max(hi.abs()).log2().ceil());
        [
            if lo < 0. { -limit } else { 0. },
            if hi > 0. { limit } else { 0. },
        ]
    });
    let [[lo_u, hi_u], [lo_v, hi_v]] = bounds;
    ensure!(lo_u < hi_u && lo_v < hi_v);
    chart.knots_u = vec![lo_u, lo_u, hi_u, hi_u];
    chart.knots_v = vec![lo_v, lo_v, hi_v, hi_v];
    chart.control_points = vec![
        vec![vec![lo_u, lo_v, height], vec![lo_u, hi_v, height]],
        vec![vec![hi_u, lo_v, height], vec![hi_u, hi_v, height]],
    ];
    chart.validate()?;
    model.faces[face].surface = chart;
    Ok(true)
}
