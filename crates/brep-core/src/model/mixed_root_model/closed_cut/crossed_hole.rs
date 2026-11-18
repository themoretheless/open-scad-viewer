//! Assemble material-side loops from a contour and its crossed hole rims.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub struct CrossedHoleCut {
    pub model: MixedBrep,
    pub inside_face: usize,
    inside_faces: Vec<usize>,
    pub(super) cut_snapshot: super::super::StorageSnapshot,
    pub(super) source: crate::closed_solid::QualifiedClosedSolid,
    pub(super) source_face: usize,
    pub(super) source_wire: ss::OriginalSsRootWire,
    pub(super) support: usize,
    pub(super) tolerance_uv: f64,
    pub(super) orientation: i32,
    pub(super) inherited_holes: Vec<usize>,
    pub(super) work: [usize; 2],
}

impl CrossedHoleCut {
    pub fn inside_faces(&self) -> &[usize] {
        &self.inside_faces
    }
}

pub fn split_contour_crossing_iso_hole(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    seed: [f64; 2],
    limits: RimEventLimits,
) -> Result<CrossedHoleCut> {
    assemble_crossed_holes(
        solid,
        face,
        wire,
        support,
        seed,
        limits,
        ClosedCutLimits::default(),
    )
}

pub(super) fn assemble_crossed_holes(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    seed: [f64; 2],
    limits: RimEventLimits,
    cut_limits: ClosedCutLimits,
) -> Result<CrossedHoleCut> {
    let mut geometry = cut_limits.placement_geometry;
    let mut queries = 0;
    let mut cells = 0;
    let inserted = super::super::insert_iso_rim_fragments(solid, face, wire, support, limits)?;
    let source = solid.model();
    let parent = &source.faces[face];
    let events = &inserted.split.contour_events;
    if events.len() < 2 || events.len() % 2 != 0 {
        return Err(unproved(
            "Crossed hole assembly needs paired isolated rim events",
        ));
    }
    let mut crossed_holes = BTreeMap::<usize, Vec<usize>>::new();
    for ((_, event), &vertex) in events.iter().zip(&inserted.event_vertices) {
        let hole = parent
            .holes
            .iter()
            .copied()
            .find(|&id| {
                source.loops[id]
                    .coedges
                    .iter()
                    .any(|c| c.edge == event.rim_edge)
            })
            .ok_or_else(|| unproved("Rim event lost its original hole"))?;
        crossed_holes.entry(hole).or_default().push(vertex);
    }
    if crossed_holes.values().any(|vertices| {
        vertices.len() % 2 != 0 || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
    }) {
        return Err(unproved("Crossed hole assembly needs distinct paired events on each rim"));
    }
    use crate::face_domain::FaceDomain;
    let periodic = parent.surface.periodic_u || parent.surface.periodic_v;
    let (chart, native) = if periodic {
        let chart = PeriodicRectangleDomain::new(source, face, cut_limits.tolerance_uv)?
            .ok_or_else(|| unproved("Crossed hole assembly needs a complete periodic outer chart"))?;
        (Some(chart), None)
    } else {
        (None, Some((
            FaceDomain::nonperiodic_outer(source, face, cut_limits.tolerance_uv)?,
            FaceDomain::new(source, face, cut_limits.tolerance_uv)?,
        )))
    };
    for edge in wire.edges() {
        if queries == cut_limits.placement_queries {
            return Err(unproved("Crossed hole placement query allowance exhausted"));
        }
        queries += 1;
        let bounds = edge.enclose(geometry)?;
        charge(&mut geometry, &bounds)?;
        let uv = bounds.uv;
        let uv = [uv[2 * support], uv[2 * support + 1]];
        let in_outer = if let Some((outer, _)) = &native {
            let remaining = (cut_limits.placement_domain_cells - cells).min(100000);
            if remaining == 0 {
                return Err(unproved("Crossed hole outer-domain allowance exhausted"));
            }
            let proof = outer.classify(uv, remaining)?;
            cells += proof.cells;
            proof.location == Location::Inside
        } else {
            chart.as_ref().unwrap().contains_outer_interior(uv)
        };
        if !in_outer {
            return Err(unproved(
                "SS contour does not stay strictly within the physical outer rim",
            ));
        }
    }

    let lifted = Arc::new(RootBrep::periodic_face_contours(
        parent.surface.clone(),
        RootFaceContour {
            wire: wire.clone(),
            supports: vec![support; wire.edges().len()],
        },
        Vec::new(),
        source.tolerance_mm,
    )?);
    lifted.audit_face_trim_arc_separation(0, limits.geometry)?;
    let winding_limits = cut_limits.per_boundary_winding;
    let (orientation, _) = cut_winding(
        wire,
        support,
        Some(&lifted),
        seed.map(|v| [v; 2]),
        winding_limits,
    )?;
    if !matches!(orientation, -1 | 1) {
        return Err(unproved(
            "Crossed hole assembly needs a unit contour orientation",
        ));
    }

    let split_edges = inserted.split.wire.edges();
    let mut sample = |edge: &ss::OriginalSsRootEdge| -> Result<Location> {
        let start = edge.start().parameter_bounds();
        let end = edge.end().parameter_bounds();
        let (lo, hi) = if edge.forward() {
            (&start[1], &end[0])
        } else {
            (&end[1], &start[0])
        };
        let t = (lo + hi) / num_rational::BigRational::from_integer(2.into());
        let f = t
            .to_f64()
            .ok_or_else(|| unproved("SS material sample clock is out of range"))?;
        let rounded = num_rational::BigRational::from_float(f).unwrap();
        if !(*lo < rounded && rounded < *hi) {
            return Err(unproved(
                "SS material sample lacks a strictly interior clock",
            ));
        }
        if queries == cut_limits.placement_queries || cells == cut_limits.placement_domain_cells {
            return Err(unproved("Crossed hole classification allowance exhausted"));
        }
        queries += 1;
        let bounds = edge.curve().enclose([f; 2], geometry)?;
        charge(&mut geometry, &bounds)?;
        let uv = bounds.uv;
        let uv = [uv[2 * support], uv[2 * support + 1]];
        let remaining = (cut_limits.placement_domain_cells - cells).min(100000);
        let (location, used) = if let Some((_, material)) = &native {
            let proof = material.classify(uv, remaining)?;
            (proof.location, proof.cells)
        } else {
            chart.as_ref().unwrap().classify(uv, remaining)?.unwrap_or((Location::Unresolved, 0))
        };
        cells += used;
        Ok(location)
    };
    // The complete rim census and the outer enclosure allow one witness to
    // label each connected arc between consecutive boundary events.
    let mut topology = inserted.model.topology;
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    let mut rim_inside_starts = BTreeSet::new();
    let mut material = Vec::with_capacity(events.len());
    for (i, (first, _)) in events.iter().enumerate() {
        let next = (i + 1) % events.len();
        let last = events[next].0;
        let count = (last + split_edges.len() - first) % split_edges.len();
        let arc: Vec<_> = split_edges
            .iter()
            .cycle()
            .skip(first + 1)
            .take(count)
            .collect();
        let Some(branch) = arc.first() else {
            return Err(unproved("Adjacent SS events leave no intervening arc"));
        };
        match sample(branch)? {
            Location::Inside => material.push(true),
            Location::Outside => {
                material.push(false);
                continue;
            }
            _ => return Err(unproved("SS arc material between rim events is unresolved")),
        }

        let inner_reverse = orientation < 0;
        rim_inside_starts.insert(inserted.event_vertices[if inner_reverse { i } else { next }]);
        let mut ids = Vec::with_capacity(arc.len());
        for edge in arc {
            let vertices = [edge.start(), edge.end()].map(|port| {
                if let Some(id) = topology.vertices.iter().position(|v| {
                    matches!(&v.point, MixedVertex::Root(point) if point.same_selector(port.point()))
                }) {
                    id
                } else {
                    let id = topology.vertices.len();
                    topology.vertices.push(brep_topology::Vertex { point: MixedVertex::Root(port.point().clone()) });
                    id
                }
            });
            ids.push(topology.edges.len());
            topology.edges.push(brep_topology::Edge {
                vertices,
                curve: MixedEdge::Root(edge.clone()),
                degenerate: false,
            });
        }
        for edge in ids {
            for (uses, reverse) in [(&mut inside, inner_reverse), (&mut outside, !inner_reverse)] {
                uses.push(brep_topology::Coedge::new(
                    edge,
                    reverse,
                    MixedPcurve::Root(crate::root_model::RootPcurve {
                        world_edge: edge,
                        support,
                        reversed: reverse,
                    }),
                ));
            }
        }
    }
    if material
        .iter()
        .zip(material.iter().cycle().skip(1))
        .any(|(a, b)| a == b)
    {
        return Err(unproved(
            "SS rim contacts do not alternate material membership",
        ));
    }

    let start_vertex = |c: &brep_topology::Coedge<MixedPcurve>| {
        topology.edges[c.edge].vertices[usize::from(c.reversed)]
    };
    for (&hole, events) in &crossed_holes {
        let rim = &topology.loops[hole].coedges;
        for (position, coedge) in rim
            .iter()
            .enumerate()
            .filter(|(_, c)| events.contains(&start_vertex(c)))
        {
            let output = if rim_inside_starts.contains(&start_vertex(coedge)) {
                &mut inside
            } else {
                &mut outside
            };
            output.push(coedge.clone());
            output.extend(
                rim.iter()
                    .cycle()
                    .skip(position + 1)
                    .take_while(|c| !events.contains(&start_vertex(c)))
                    .cloned(),
            );
        }
    }
    let inner = closed_cycles(&topology, inside)?;
    let mut outer = closed_cycles(&topology, outside)?;
    if outer.len() != 1 {
        return Err(unproved("Crossed hole cut needs one exterior hole boundary"));
    }
    let outside_loop = *crossed_holes.keys().next().unwrap();
    topology.loops[outside_loop].coedges = outer.pop().unwrap();
    let mut inside_holes = Vec::new();
    let mut outside_holes = vec![outside_loop];
    for &id in &parent.holes {
        if crossed_holes.contains_key(&id) {
            continue;
        }
        let c = &source.loops[id].coedges[0];
        let t = c
            .trim()
            .map_or_else(|| c.pcurve.domain()[0], |trim| trim.pcurve_parameter[0]);
        let uv = interval_eval::evaluate_interval(&c.pcurve, Interval::point(t))?;
        let (winding, _) = cut_winding(
            wire,
            support,
            Some(&lifted),
            [[uv[0].lo, uv[0].hi], [uv[1].lo, uv[1].hi]],
            winding_limits,
        )?;
        if winding == orientation {
            inside_holes.push(id);
        } else if winding == 0 {
            outside_holes.push(id);
        } else {
            return Err(unproved(
                "Crossed hole cut leaves another hole's nesting unresolved",
            ));
        }
    }
    topology.faces[face].holes = outside_holes;
    if inner.len() > 1 && !inside_holes.is_empty() {
        return Err(unproved("Disconnected inner regions need individual inherited hole ownership"));
    }
    let mut inside_faces = Vec::with_capacity(inner.len());
    for coedges in inner {
        let outer = topology.loops.len();
        topology.loops.push(brep_topology::Loop { coedges });
        inside_faces.push(topology.faces.len());
        topology.faces.push(brep_topology::Face {
            surface: parent.surface.clone(),
            outer,
            holes: inside_holes.clone(),
        });
    }
    for shell in &mut topology.shells {
        if let Some(use_) = shell.faces.iter().find(|u| u.face == face) {
            let reversed = use_.reversed;
            shell.faces.extend(inside_faces.iter().map(|&face| brep_topology::FaceUse { face, reversed }));
        }
    }
    for &id in crossed_holes.keys().rev().filter(|&&id| id != outside_loop) {
        topology.loops.remove(id);
        for face in &mut topology.faces {
            for loop_id in std::iter::once(&mut face.outer).chain(&mut face.holes) {
                if *loop_id > id {
                    *loop_id -= 1;
                }
            }
        }
    }
    let model = MixedBrep::from_topology(topology)?;
    Ok(CrossedHoleCut {
        cut_snapshot: model.snapshot.clone(),
        model,
        inside_face: inside_faces[0],
        inside_faces,
        source: solid.clone(),
        source_face: face,
        source_wire: wire.clone(),
        support,
        tolerance_uv: cut_limits.tolerance_uv,
        orientation,
        inherited_holes: inside_holes,
        work: [queries, cells],
    })
}

fn closed_cycles(
    topology: &MixedTopology,
    uses: Vec<brep_topology::Coedge<MixedPcurve>>,
) -> Result<Vec<Vec<brep_topology::Coedge<MixedPcurve>>>> {
    let mut outgoing = BTreeMap::new();
    for coedge in uses {
        let [lo, hi] = topology.edges[coedge.edge].vertices;
        let (start, end) = if coedge.reversed { (hi, lo) } else { (lo, hi) };
        if outgoing.insert(start, (end, coedge)).is_some() {
            return Err(unproved("Crossed rim loop branches at an exact vertex"));
        }
    }
    if outgoing.is_empty() {
        return Err(unproved("Empty crossed rim boundary"));
    }
    let mut cycles = Vec::new();
    while let Some(&first) = outgoing.keys().next() {
        let mut next = first;
        let mut cycle = Vec::new();
        while let Some((end, coedge)) = outgoing.remove(&next) {
            cycle.push(coedge);
            next = end;
        }
        if next != first {
            return Err(unproved("Crossed rim region has an open boundary"));
        }
        cycles.push(cycle);
    }
    Ok(cycles)
}
