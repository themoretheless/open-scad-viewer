//! Candidate finite-face subdivision retaining original world and UV geometry.
use super::*;
#[derive(Clone, Debug)]
pub struct RootFaceChordSplit {
    source: Arc<RootBrep>,
    output: Arc<RootBrep>,
    face: usize,
    chord: ss::OriginalSsRootEdge,
    support: usize,
    hole_sides: Vec<bool>,
    new_face: usize,
    new_edge: usize,
    periodic: bool,
}
impl RootFaceChordSplit {
    /// Hole sides are explicit candidate assignments (false: original face,
    /// true: appended face). This operation proves incidence, not material or
    /// nonintersection of the chord with other boundary geometry.
    pub fn split(
        source: Arc<RootBrep>,
        face: usize,
        chord: ss::OriginalSsRootEdge,
        support: usize,
        hole_sides: Vec<bool>,
    ) -> Result<Self> {
        Self::split_impl(source, face, chord, support, hole_sides, false)
    }

    /// Assemble both child contours with exact periodic endpoint incidence.
    /// The result is a candidate subdivision. Material qualification is separate.
    pub fn split_periodic(
        source: Arc<RootBrep>,
        face: usize,
        chord: ss::OriginalSsRootEdge,
        support: usize,
        hole_sides: Vec<bool>,
    ) -> Result<Self> {
        Self::split_impl(source, face, chord, support, hole_sides, true)
    }

    fn split_impl(
        source: Arc<RootBrep>,
        face: usize,
        chord: ss::OriginalSsRootEdge,
        support: usize,
        hole_sides: Vec<bool>,
        periodic: bool,
    ) -> Result<Self> {
        let split = RootFacePathSplit::split_impl(
            &source,
            face,
            std::slice::from_ref(&chord),
            support,
            &hole_sides,
            periodic,
        )?;
        Ok(Self {
            source,
            output: split.output,
            face,
            chord,
            support,
            hole_sides,
            new_face: split.children[1],
            new_edge: split.inserted_edges.start,
            periodic,
        })
    }
}

#[derive(Clone, Debug)]
pub struct RootFacePathSplit {
    output: Arc<RootBrep>,
    children: [usize; 2],
    inserted_edges: std::ops::Range<usize>,
}
/// An exact boundary event on an original outer-loop edge.
#[derive(Clone, Debug)]
pub struct RootFacePathBoundaryCut {
    pub edge: usize,
    pub port: ss::QualifiedOriginalSsPort,
}

impl RootFacePathSplit {
    /// Candidate split along an ordered exact SS chain between two existing
    /// boundary vertices. Region and material qualification are separate.
    pub fn split(
        source: &RootBrep,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        hole_sides: &[bool],
    ) -> Result<Self> {
        Self::split_impl(source, face, chain, support, hole_sides, false)
    }

    /// Trim against a complete, embedded original intersection component.
    /// The finite face still verifies contacts against its own trim boundary.
    pub fn trim_embedded_arc(
        source: Arc<RootBrep>,
        face: usize,
        arc: &ss::QualifiedEmbeddedOpenFiberArc,
        support: usize,
        limits: RootPairedChordLimits,
    ) -> Result<Self> {
        Self::trim(source, face, arc.edges(), support, limits)
    }

    /// Trim one nonperiodic face along a chain of exact surface-intersection
    /// edges. Qualify boundary contact, interior placement, hole routing and
    /// the UV contours of both children before returning the subdivision.
    pub fn trim(
        source: Arc<RootBrep>,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        limits: RootPairedChordLimits,
    ) -> Result<Self> {
        let f = source
            .topology()
            .faces
            .get(face)
            .ok_or_else(|| unproved("Missing trim face"))?;
        if f.surface.periodic_u || f.surface.periodic_v {
            return Err(unproved("SS path trim requires a nonperiodic face chart"));
        }
        qualify_root_face_path_boundary(&source, face, chain, support, limits.boundary)?;
        let mut audit = limits.boundary.geometry;
        source.audit_face_trim_arcs(face, &mut audit)?;
        for edge in chain {
            use num_traits::ToPrimitive;
            let (lo, hi) = if edge.forward() {
                (
                    edge.start().parameter_bounds(),
                    edge.end().parameter_bounds(),
                )
            } else {
                (
                    edge.end().parameter_bounds(),
                    edge.start().parameter_bounds(),
                )
            };
            let middle = ((&lo[1] + &hi[0]) / num_rational::BigRational::from_integer(2.into()))
                .to_f64()
                .ok_or_else(|| unproved("Interior SS station clock overflow"))?;
            let binary = num_rational::BigRational::from_float(middle)
                .ok_or_else(|| unproved("Interior SS station clock is not finite"))?;
            if lo[1] >= binary || binary >= hi[0] {
                return Err(unproved("No representable strict interior SS station"));
            }
            let uv = winding::project(edge.curve(), [middle; 2], support, &mut audit)?;
            let region =
                QualifiedRootFaceRegion::qualify(source.clone(), face, uv, limits.holes.winding)?;
            if region.region() != &RootFaceRegion::InsideSupport {
                return Err(unproved(
                    "SS path station lies outside the original trimmed region",
                ));
            }
        }
        let split = Self::split_with_automatic_holes(source, face, chain, support, limits.holes)?;
        for child in split.children {
            split.output.audit_face_trim_arcs(child, &mut audit)?;
        }
        Ok(split)
    }

    /// Construct a candidate cut and route all original holes by proved
    /// winding of their complete boundaries. Child shell/material selection
    /// remains a separate operation.
    pub fn split_with_automatic_holes(
        source: Arc<RootBrep>,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        limits: RootHoleAssignmentLimits,
    ) -> Result<Self> {
        let original = source
            .topology()
            .faces
            .get(face)
            .ok_or_else(|| unproved("Missing cut face"))?;
        let holes = &original.holes;
        let candidate = Self::split_with_discovered_boundary_cuts(
            source.clone(),
            face,
            chain,
            support,
            &vec![false; holes.len()],
        )?;
        let (sides, _, _) = hole_assignment::assign_hole_sides(
            &source,
            face,
            candidate.output(),
            candidate.children,
            None,
            limits,
        )?;
        let mut topology = candidate.output.topology().clone();
        for child in candidate.children {
            topology.faces[child].holes.clear();
        }
        for (&hole, side) in holes.iter().zip(sides) {
            topology.faces[candidate.children[usize::from(side)]]
                .holes
                .push(hole);
        }
        Ok(Self {
            output: Arc::new(RootBrep::from_topology(topology)?),
            ..candidate
        })
    }

    /// Locate endpoint cuts on the outer contour using exact graph membership
    /// or the path port's sealed triple-surface witness. This constructs a
    /// candidate split; boundary intersection census and material are separate.
    pub fn split_with_discovered_boundary_cuts(
        source: Arc<RootBrep>,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        hole_sides: &[bool],
    ) -> Result<Self> {
        let first = chain
            .first()
            .ok_or_else(|| unproved("Missing SS cut path"))?;
        let last = chain.last().unwrap();
        let t = source.topology();
        let f = t
            .faces
            .get(face)
            .ok_or_else(|| unproved("Missing cut face"))?;
        let outer = &t.loops[f.outer].coedges;
        if outer.len() > 256 {
            return Err(unproved(
                "Boundary cut discovery exceeds the outer coedge limit",
            ));
        }
        let mut cuts = Vec::new();
        for endpoint in [first.start(), last.end()] {
            if outer.iter().any(|c| {
                let v = t.edges[c.edge].vertices[usize::from(c.reversed)];
                t.vertices[v].point.selector.same_selector(endpoint.point())
            }) {
                continue;
            }
            let mut candidate = None;
            for coedge in outer {
                let edge = &t.edges[coedge.edge].curve;
                let Ok(port) = bind_boundary_port(endpoint, edge.curve()) else {
                    continue;
                };
                let (lo, hi) = if edge.forward() {
                    (edge.start(), edge.end())
                } else {
                    (edge.end(), edge.start())
                };
                if !(lo.parameter_bounds()[1] < port.parameter_bounds()[0]
                    && port.parameter_bounds()[1] < hi.parameter_bounds()[0])
                {
                    continue;
                }
                if candidate.is_some() {
                    return Err(unproved("SS endpoint matches several outer edge uses"));
                }
                candidate = Some(RootFacePathBoundaryCut {
                    edge: coedge.edge,
                    port,
                });
            }
            cuts.push(
                candidate.ok_or_else(|| unproved("No proved outer edge cut for SS endpoint"))?,
            );
        }
        Self::split_after_cuts(source, face, chain, support, hole_sides, cuts)
    }

    /// Insert the certified boundary event vertices before applying the
    /// candidate path split. Events on one edge are subdivided together so
    /// both original coedge uses preserve their source and orientation.
    pub fn split_at_boundary_cuts(
        source: Arc<RootBrep>,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        hole_sides: &[bool],
        cuts: [RootFacePathBoundaryCut; 2],
    ) -> Result<Self> {
        let first = chain
            .first()
            .ok_or_else(|| unproved("Missing SS cut path"))?;
        let last = chain.last().unwrap();
        for (cut, endpoint) in cuts.iter().zip([first.start(), last.end()]) {
            if !endpoint.point().same_selector(cut.port.point()) {
                return Err(unproved(
                    "Boundary cut selector differs from the SS path endpoint",
                ));
            }
        }
        Self::split_after_cuts(source, face, chain, support, hole_sides, cuts)
    }

    fn split_after_cuts(
        source: Arc<RootBrep>,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        hole_sides: &[bool],
        cuts: impl IntoIterator<Item = RootFacePathBoundaryCut>,
    ) -> Result<Self> {
        let topology = source.topology();
        let face_use = topology
            .faces
            .get(face)
            .ok_or_else(|| unproved("Missing cut face"))?;
        let outer = &topology.loops[face_use.outer];
        let mut groups = std::collections::BTreeMap::<usize, Vec<_>>::new();
        for cut in cuts {
            if outer.coedges.iter().filter(|c| c.edge == cut.edge).count() != 1 {
                return Err(unproved(
                    "Path endpoint needs a shared selector on a unique outer edge use",
                ));
            }
            groups.entry(cut.edge).or_default().push(cut.port);
        }
        let mut requests = Vec::with_capacity(groups.len());
        for (edge, mut ports) in groups {
            let original = &topology.edges[edge].curve;
            ports.sort_by(|a, b| a.parameter_bounds()[0].cmp(&b.parameter_bounds()[0]));
            if !original.forward() {
                ports.reverse();
            }
            let partition = ss::QualifiedOriginalSsEdgePartition::qualify(
                original.clone(),
                ports,
                Default::default(),
            )?;
            requests.push(RootEdgePartitionRequest {
                edge,
                partition: Arc::new(partition),
            });
        }
        let subdivision =
            QualifiedRootBrepEdgeSubdivision::qualify(source, requests, Default::default())?;
        Self::split(subdivision.model(), face, chain, support, hole_sides)
    }

    pub fn output(&self) -> &Arc<RootBrep> {
        &self.output
    }

    pub fn face_children(&self) -> [usize; 2] {
        self.children
    }

    pub fn inserted_edges(&self) -> std::ops::Range<usize> {
        self.inserted_edges.clone()
    }

    fn split_impl(
        source: &RootBrep,
        face: usize,
        chain: &[ss::OriginalSsRootEdge],
        support: usize,
        hole_sides: &[bool],
        periodic: bool,
    ) -> Result<Self> {
        let t = source.topology();
        let f = t
            .faces
            .get(face)
            .ok_or_else(|| unproved("Missing chord-split face"))?;
        if support >= 2 || hole_sides.len() != f.holes.len() || !(1..=256).contains(&chain.len()) {
            return Err(unproved("Invalid chord chain, support or hole assignments"));
        }
        for chord in chain {
            let s = chord.curve().source();
            let selected = if support == 0 { s.first() } else { s.second() };
            if selected != &f.surface {
                return Err(unproved("Chord belongs to another original surface"));
            }
        }
        let ends = [chain[0].start(), chain[chain.len() - 1].end()];
        if t.faces
            .iter()
            .enumerate()
            .any(|(i, x)| i != face && (x.outer == f.outer || x.holes.contains(&f.outer)))
        {
            return Err(unproved("Chord split needs a uniquely owned outer loop"));
        }
        let uses = &t.loops[f.outer].coedges;
        let mut positions = [Vec::new(), Vec::new()];
        for (i, c) in uses.iter().enumerate() {
            let edge = &t.edges[c.edge].curve;
            let start = if c.reversed { edge.end() } else { edge.start() };
            for (k, p) in ends.into_iter().enumerate() {
                if start.point().same_selector(p.point()) {
                    positions[k].push(i);
                }
            }
        }
        if positions.iter().any(|v| v.len() != 1) || positions[0][0] == positions[1][0] {
            return Err(unproved(
                "Chord endpoints must be distinct unique outer-loop vertices",
            ));
        }
        let a = positions[0][0];
        let b = positions[1][0];
        // Check both incident boundary ports at each endpoint, preserving UV
        // branches even on surfaces that are not world-injective.
        let qualify_joint =
            |a: &ss::QualifiedOriginalSsPort, sa, b: &ss::QualifiedOriginalSsPort, sb| {
                if periodic {
                    qualify_root_uv_joint_period_delta(a, sa, b, sb).map(|_| ())
                } else {
                    qualify_root_uv_joint(a, sa, b, sb)
                }
            };
        for pair in chain.windows(2) {
            qualify_joint(pair[0].end(), support, pair[1].start(), support)?;
        }
        for (index, port) in [a, b].into_iter().zip(ends) {
            let prev = &uses[(index + uses.len() - 1) % uses.len()];
            let next = &uses[index];
            let ep = &t.edges[prev.edge].curve;
            let en = &t.edges[next.edge].curve;
            qualify_joint(
                if prev.reversed { ep.start() } else { ep.end() },
                prev.pcurve.support,
                port,
                support,
            )?;
            qualify_joint(
                port,
                support,
                if next.reversed { en.end() } else { en.start() },
                next.pcurve.support,
            )?;
        }
        let mut output = t.clone();
        let new_edge = output.edges.len();
        let new_face = output.faces.len();
        let vertices = [a, b].map(|i| {
            let c = &uses[i];
            t.edges[c.edge].vertices[usize::from(c.reversed)]
        });
        let mut start = vertices[0];
        for (index, chord) in chain.iter().enumerate() {
            let end = if index + 1 == chain.len() {
                vertices[1]
            } else {
                let id = output.vertices.len();
                output.vertices.push(brep_topology::Vertex {
                    point: RootVertex {
                        selector: chord.end().point().clone(),
                    },
                });
                id
            };
            output.edges.push(brep_topology::Edge {
                curve: chord.clone(),
                vertices: [start, end],
                degenerate: false,
            });
            start = end;
        }
        let inserted_edges = new_edge..output.edges.len();
        let path = |start: usize, end: usize| {
            let mut out = Vec::new();
            let mut i = start;
            while i != end {
                out.push(uses[i].clone());
                i = (i + 1) % uses.len();
            }
            out
        };
        let mut first = path(a, b);
        let mut second = path(b, a);
        let coedge = |edge, reversed| {
            brep_topology::Coedge::new(
                edge,
                reversed,
                RootPcurve {
                    world_edge: edge,
                    support,
                    reversed,
                },
            )
        };
        first.extend(inserted_edges.clone().rev().map(|edge| coedge(edge, true)));
        second.extend(inserted_edges.clone().map(|edge| coedge(edge, false)));
        output.loops[f.outer] = brep_topology::Loop { coedges: first };
        let new_loop = output.loops.len();
        output.loops.push(brep_topology::Loop { coedges: second });
        let mut first_holes = Vec::new();
        let mut second_holes = Vec::new();
        for (&id, &side) in f.holes.iter().zip(hole_sides) {
            if side {
                second_holes.push(id)
            } else {
                first_holes.push(id)
            }
        }
        output.faces[face].holes = first_holes;
        output.faces.push(brep_topology::Face {
            surface: f.surface.clone(),
            outer: new_loop,
            holes: second_holes,
        });
        for shell in &mut output.shells {
            if let Some(u) = shell.faces.iter().find(|u| u.face == face).cloned() {
                shell.faces.push(brep_topology::FaceUse {
                    face: new_face,
                    reversed: u.reversed,
                });
            }
        }
        let output = Arc::new(RootBrep::from_topology(output)?);
        if periodic {
            let topology = output.topology();
            for child in [face, new_face] {
                let f = &topology.faces[child];
                for id in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                    uv_closure::qualify_loop_lift(&output, child, id, false)?;
                }
            }
        }
        Ok(Self {
            output,
            children: [face, new_face],
            inserted_edges,
        })
    }
}
fn bind_boundary_port(
    endpoint: &ss::QualifiedOriginalSsPort,
    target: &Arc<ss::OriginalSsRootCurve>,
) -> Result<ss::QualifiedOriginalSsPort> {
    let owner = endpoint.point().curve().source();
    let sources = target.source();
    if owner.first() == sources.first() && owner.second() == sources.second()
        && let Ok(port) = ss::bind_original_ss_port(
            endpoint.point().clone(), target.clone(), [0; 4], Default::default(),
        )
    {
        return Ok(port);
    }
    if let Some((witness, _)) = endpoint.third_surface_binding() {
        let source = witness.source();
        let original = source.original().source();
        let roles = [original.first(), original.second(), source.third()];
        let role = |surface: &Surface| {
            let mut matches = roles
                .iter()
                .enumerate()
                .filter(|(_, candidate)| **candidate == surface);
            let (index, _) = matches.next()?;
            matches.next().is_none().then_some(index)
        };
        let targets = target.source();
        if let (Some(a), Some(b)) = (role(targets.first()), role(targets.second())) {
            return Ok(ss::bind_original_ss_third_port(
                witness.clone(),
                target.clone(),
                [a, b],
                Default::default(),
            )?);
        }
    }
    Ok(ss::bind_original_ss_port(
        endpoint.point().clone(),
        target.clone(),
        [0; 4],
        Default::default(),
    )?)
}

impl RootFaceChordSplit {
    pub(super) fn is_periodic(&self) -> bool {
        self.periodic
    }

    pub fn chord(&self) -> &ss::OriginalSsRootEdge {
        &self.chord
    }
    pub fn support(&self) -> usize {
        self.support
    }
    pub fn source(&self) -> &Arc<RootBrep> {
        &self.source
    }
    pub fn output(&self) -> &Arc<RootBrep> {
        &self.output
    }
    pub fn face_children(&self) -> [usize; 2] {
        [self.face, self.new_face]
    }
    pub fn inserted_edge(&self) -> usize {
        self.new_edge
    }
    pub fn reverify(&self) -> Result<()> {
        self.source.reverify()?;
        self.chord.reverify()?;
        self.output.reverify()?;
        let fresh = Self::split_impl(
            self.source.clone(),
            self.face,
            self.chord.clone(),
            self.support,
            self.hole_sides.clone(),
            self.periodic,
        )?;
        if fresh.new_face != self.new_face || fresh.new_edge != self.new_edge {
            return Err(unproved("Chord subdivision lineage changed"));
        }
        Ok(())
    }
}
