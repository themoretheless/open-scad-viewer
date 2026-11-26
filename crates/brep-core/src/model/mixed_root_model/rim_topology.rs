//! Storage for exact restrictions of rational rims at algebraic SS points.
use super::*;
use num_rational::BigRational as Q;

#[derive(Clone, Debug)]
pub struct RestrictedRimEdge {
    carrier: Curve,
    source_edge: usize,
    clocks: [[Q; 2]; 2],
    ends: [MixedVertex; 2],
    // Second chart selector for the same certified, unique root of the original rim.
    pub(super) incident_selectors: [Option<Arc<ss::OriginalSsRootPoint>>; 2],
}

impl RestrictedRimEdge {
    pub fn carrier(&self) -> &Curve { &self.carrier }
    pub fn source_edge(&self) -> usize { self.source_edge }
    pub fn clocks(&self) -> &[[Q; 2]; 2] { &self.clocks }

    pub(super) fn owns_vertex(&self, side: usize, vertex: &MixedVertex) -> bool {
        match (&self.ends[side], vertex) {
            (MixedVertex::Rational(a), MixedVertex::Rational(b)) => a == b,
            (MixedVertex::Root(a), MixedVertex::Root(b)) => a.same_selector(b),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RestrictedRimPcurve {
    edge: Arc<RestrictedRimEdge>,
    carrier: Curve,
    clocks: [[Q; 2]; 2],
    surface: Surface,
    source_trim: Option<brep_topology::CoedgeTrim>,
    reversed: bool,
}

impl RestrictedRimPcurve {
    pub fn carrier(&self) -> &Curve { &self.carrier }
    /// Parameter bounds at the two ends, in increasing world-clock order.
    pub fn clocks(&self) -> &[[Q; 2]; 2] { &self.clocks }

    /// Original trim metadata, including native period lifts at the authored
    /// ends. Fragment ends retain their own exact parameter enclosures.
    pub fn source_trim(&self) -> Option<brep_topology::CoedgeTrim> {
        self.source_trim
    }

    pub(super) fn owns_use(&self, edge: &Arc<RestrictedRimEdge>, surface: &Surface, reversed: bool) -> bool {
        Arc::ptr_eq(&self.edge, edge) && &self.surface == surface && self.reversed == reversed
    }
}

pub struct InsertedIsoRimSplit {
    pub model: MixedBrep,
    pub split: IsoRimSplit,
    /// The vertex owned by each contour event, in contour event order.
    pub event_vertices: Vec<usize>,
}

/// Insert both uses of each restricted rim into the closed source shell.
/// Algebraic cut vertices share the original SS selectors.
pub fn insert_iso_rim_fragments(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<InsertedIsoRimSplit> {
    let split = split_iso_rims_and_ss_wire(solid, face, wire, support, limits)?;
    let topology = MixedBrep::from_closed_solid(solid)?.topology;
    insert_rim_split(solid.model(), topology, split)
}

/// Install both uses of each split open rim into its shared source topology.
pub fn insert_open_ss_rim_fragments(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<InsertedIsoRimSplit> {
    let split = super::split_ss_wire_at_open_ss_rims(network, side, descendant, wire, support, limits)?;
    let source = &network.models()[network.cuts()[0].sides[side].model];
    let topology = MixedBrep::from_active_edge_model(source)?.topology;
    insert_rim_split(source, topology, split)
}

fn insert_rim_split(
    source: &crate::Model,
    mut topology: MixedTopology,
    split: IsoRimSplit,
) -> Result<InsertedIsoRimSplit> {
    let mut replacements = std::collections::BTreeMap::new();
    let mut event_vertices = vec![None; split.contour_events.len()];
    for rim in &split.rims {
        let original = &source.edges[rim.edge];
        let mut vertices = vec![original.vertices[0]];
        for event in &rim.events {
            let index = split.contour_events.iter().position(|(_, candidate)|
                Arc::ptr_eq(&candidate.witness, &event.witness)
            ).ok_or_else(|| unproved("Rim cut lost its paired SS event"))?;
            let vertex = topology.vertices.len();
            topology.vertices.push(brep_topology::Vertex {
                point: MixedVertex::Root(event.witness.point().clone()),
            });
            if event_vertices[index].replace(vertex).is_some() {
                return Err(unproved("SS event is owned by more than one rim cut"));
            }
            vertices.push(vertex);
        }
        vertices.push(original.vertices[1]);
        for (index, fragment) in rim.fragments.iter().enumerate() {
            let vertices = [vertices[index], vertices[index + 1]];
            let edge = Arc::new(RestrictedRimEdge {
                incident_selectors: [None, None],
                carrier: original.curve.clone(),
                source_edge: rim.edge,
                clocks: fragment.world_clocks.clone(),
                ends: vertices.map(|id| topology.vertices[id].point.clone()),
            });
            let new = brep_topology::Edge { curve: MixedEdge::RestrictedRim(edge.clone()), vertices, degenerate: false };
            let id = if index == 0 {
                topology.edges[rim.edge] = new;
                rim.edge
            } else {
                let id = topology.edges.len();
                topology.edges.push(new);
                id
            };
            for use_ in &fragment.uses {
                let coedge = &source.loops[use_.wire].coedges[use_.coedge];
                let surface = &source.faces.iter().find(|face|
                    face.outer == use_.wire || face.holes.contains(&use_.wire)
                ).ok_or_else(|| unproved("Restricted rim use has no source face"))?.surface;
                let pcurve = MixedPcurve::RestrictedRim(RestrictedRimPcurve {
                    edge: edge.clone(),
                    carrier: coedge.pcurve.clone(),
                    clocks: use_.pcurve_clocks.clone(),
                    surface: surface.clone(),
                    source_trim: coedge.trim(),
                    reversed: coedge.reversed,
                });
                replacements.entry((use_.wire, use_.coedge)).or_insert_with(Vec::new)
                    .push(brep_topology::Coedge::new(id, coedge.reversed, pcurve));
            }
        }
    }
    for (id, loop_) in topology.loops.iter_mut().enumerate() {
        let original = std::mem::take(&mut loop_.coedges);
        for (index, coedge) in original.into_iter().enumerate() {
            if let Some(mut fragments) = replacements.remove(&(id, index)) {
                if coedge.reversed {
                    fragments.reverse();
                }
                loop_.coedges.extend(fragments);
            } else {
                loop_.coedges.push(coedge);
            }
        }
    }
    let event_vertices = event_vertices.into_iter().collect::<Option<Vec<_>>>()
        .ok_or_else(|| unproved("A contour event lacks its rim vertex"))?;
    Ok(InsertedIsoRimSplit { model: MixedBrep::from_topology(topology)?, split, event_vertices })
}

/// Split one hole-free open SS descendant by a closed contour already proved
/// to lie strictly inside the original face. Both children share the exact cut.
pub fn split_open_ss_descendant(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    cut: &super::ClosedCutCandidate,
    limits: RimEventLimits,
) -> Result<(MixedBrep, [usize; 2])> {
    validate_open_ss_split(network, side, cut)?;
    let (_, _, wire, support, tolerance) = cut.open_descendant_source();
    let inserted = insert_open_ss_rim_fragments(network, side, descendant, wire, support, limits)?;
    let source = &network.models()[network.cuts()[0].sides[side].model];
    let mut topology = inserted.model.topology.clone();
    let children = split_inserted_descendant(
        &mut topology, source, descendant, &inserted, support, tolerance, limits,
    )?;
    Ok((MixedBrep::from_topology(topology)?, children))
}

/// Subdivide both descendants of a shared open cut in one source topology.
pub fn split_paired_open_ss_descendants(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    cut: &super::ClosedCutCandidate,
    limits: RimEventLimits,
) -> Result<(MixedBrep, [[usize; 2]; 2])> {
    validate_open_ss_split(network, side, cut)?;
    let &[first, second] = network.faces()[side].as_slice() else {
        return Err(unproved("Joint SS split needs two open descendants"));
    };
    let (_, _, wire, support, tolerance) = cut.open_descendant_source();
    let inserted = insert_open_ss_rim_fragments(network, side, first, wire, support, limits)?;
    let second_events = super::discover_open_ss_rim_events(network, side, second, wire, support, limits)?;
    if second_events.len() != inserted.split.contour_events.len()
        || second_events.iter().zip(&inserted.split.contour_events).any(|(a, (_, b))| {
            a.rim_edge != b.rim_edge || a.contour_edge != b.contour_edge
                || a.contour_clock() != b.contour_clock() || a.native_uv() != b.native_uv()
        })
    {
        return Err(unproved("Open SS descendants do not share the same contour crossings"));
    }
    let source = &network.models()[network.cuts()[0].sides[side].model];
    let mut topology = inserted.model.topology.clone();
    let first = split_inserted_descendant(&mut topology, source, first, &inserted, support, tolerance, limits)?;
    let second = split_inserted_descendant(&mut topology, source, second, &inserted, support, tolerance, limits)?;
    Ok((MixedBrep::from_topology(topology)?, [first, second]))
}

fn validate_open_ss_split(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    cut: &super::ClosedCutCandidate,
) -> Result<()> {
    let (solid, original_face, _, _, _) = cut.open_descendant_source();
    if network.original_face_on(side, solid.model())? != original_face
        || !solid.model().faces[original_face].holes.is_empty()
    {
        return Err(unproved("Open SS split needs the same original face without holes"));
    }
    Ok(())
}

fn split_inserted_descendant(
    topology: &mut MixedTopology,
    source: &crate::Model,
    descendant: usize,
    inserted: &InsertedIsoRimSplit,
    support: usize,
    tolerance: f64,
    limits: RimEventLimits,
) -> Result<[usize; 2]> {
    use nurbs_core::trim_domain::Location;
    use num_traits::ToPrimitive;

    let [start, end] = inserted.event_vertices.as_slice() else {
        return Err(unproved("Open SS descendant split requires two crossings"));
    };
    let start = *start;
    let end = *end;
    let face = &source.faces[descendant];
    if !face.holes.is_empty() || face.surface.periodic_u || face.surface.periodic_v {
        return Err(unproved("Open SS descendant split needs one nonperiodic outer boundary"));
    }
    let domain = crate::face_domain::FaceDomain::new(source, descendant, tolerance)?;
    let fragments = inserted.split.wire.edges();
    let arcs = [0, 1].map(|i| {
        let first = inserted.split.contour_events[i].0;
        let last = inserted.split.contour_events[1 - i].0;
        fragments.iter().cycle().skip(first + 1)
            .take((last + fragments.len() - first) % fragments.len()).collect::<Vec<_>>()
    });
    let classify = |arc: &[&ss::OriginalSsRootEdge]| -> Result<Location> {
        // Consecutive crossings delimit a connected arc. Any strictly
        // interior station with a conclusive domain test locates that arc.
        let mut remaining = 100_000;
        for edge in arc {
            let [a, b] = [edge.start().parameter_bounds(), edge.end().parameter_bounds()];
            let (lo, hi) = if edge.forward() { (&a[1], &b[0]) } else { (&b[1], &a[0]) };
            let Some(station) = ((lo + hi) / Q::from_integer(2.into())).to_f64() else {
                continue;
            };
            let Some(exact) = Q::from_float(station) else { continue };
            if exact <= *lo || exact >= *hi {
                continue;
            }
            let uv = edge.curve().enclose([station; 2], limits.geometry)?.uv;
            let proof = domain.classify([uv[2 * support], uv[2 * support + 1]], remaining)?;
            remaining = remaining.checked_sub(proof.cells)
                .ok_or_else(|| unproved("Open SS arc exhausted its domain budget"))?;
            let location = proof.location;
            if location != Location::Unresolved {
                return Ok(location);
            }
        }
        Err(unproved("Open SS arc lacks a separated interior station"))
    };
    let (arc, start, end) = match (classify(&arcs[0])?, classify(&arcs[1])?) {
        (Location::Inside, Location::Outside) => (&arcs[0], start, end),
        (Location::Outside, Location::Inside) => (&arcs[1], end, start),
        _ => return Err(unproved("Open SS contour arcs do not separate the descendant")),
    };

    let outer = topology.faces[descendant].outer;
    let boundary = &topology.loops[outer].coedges;
    let position = |vertex| boundary.iter().position(|coedge| {
        topology.edges[coedge.edge].vertices[usize::from(coedge.reversed)] == vertex
    }).ok_or_else(|| unproved("Open SS crossing is not on the descendant outer loop"));
    let a = position(start)?;
    let b = position(end)?;
    let segment = |from, to| {
        boundary.iter().cycle().skip(from).take((to + boundary.len() - from) % boundary.len())
            .cloned().collect::<Vec<_>>()
    };
    let mut first = segment(b, a);
    let mut second = segment(a, b);
    let mut previous = start;
    let mut edges = Vec::new();
    for (i, edge) in arc.iter().enumerate() {
        let next = if i + 1 == arc.len() {
            end
        } else {
            let id = topology.vertices.len();
            topology.vertices.push(brep_topology::Vertex { point: MixedVertex::Root(edge.end().point().clone()) });
            id
        };
        let id = topology.edges.len();
        topology.edges.push(brep_topology::Edge {
            vertices: [previous, next], degenerate: false, curve: MixedEdge::Root((*edge).clone()),
        });
        edges.push(id);
        previous = next;
    }
    let coedge = |id, reversed| brep_topology::Coedge::new(
        id, reversed, MixedPcurve::Root(crate::root_model::RootPcurve { world_edge: id, support, reversed }),
    );
    first.extend(edges.iter().map(|&id| coedge(id, false)));
    second.extend(edges.iter().rev().map(|&id| coedge(id, true)));
    topology.loops[outer].coedges = first;
    let second_outer = topology.loops.len();
    topology.loops.push(brep_topology::Loop { coedges: second });
    let child = topology.faces.len();
    topology.faces.push(brep_topology::Face { surface: face.surface.clone(), outer: second_outer, holes: Vec::new() });
    for shell in &mut topology.shells {
        if let Some(use_) = shell.faces.iter().find(|use_| use_.face == descendant) {
            let reversed = use_.reversed;
            shell.faces.push(brep_topology::FaceUse { face: child, reversed });
        }
    }
    Ok([descendant, child])
}

/// Associate proved material boxes with their exact child faces after a
/// joint SS split. Boxes crossing either trim have no child owner.
pub fn qualify_open_ss_child_material(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    cut: &super::ClosedCutCandidate,
    query: crate::closed_solid::BooleanFace<'_>,
    probes: &[[[f64; 2]; 2]],
    directions: &[[f64; 3]],
    rim: RimEventLimits,
    material: super::CutMaterialLimits,
) -> Result<(MixedBrep, Vec<Option<(usize, crate::closed_solid::QualifiedBooleanFaceBox)>>)> {
    use crate::closed_solid::{BooleanSourceSide, qualify_boolean_face_box};
    use nurbs_core::{interval_eval::{self, Interval}, trim_domain::Location};
    use num_traits::ToPrimitive;

    let (solid, original_face, wire, support, tolerance) = cut.open_descendant_source();
    let source = match query.side {
        BooleanSourceSide::First => query.solids[0],
        BooleanSourceSide::Second => query.solids[1],
    };
    if query.face != original_face || source.model() != solid.model() || probes.len() > 1024 {
        return Err(unproved("Material queries must identify the original finite cut face"));
    }
    let (model, children) = split_open_ss_descendant(network, side, descendant, cut, rim)?;
    let topology = model.topology();
    let winding = |box_| wire.winding_box(support, box_, material.region.winding)
        .map(|proof| proof.winding());
    let mut signatures = [0; 2];
    for (slot, face) in children.into_iter().enumerate() {
        let boundary = &topology.loops[topology.faces[face].outer];
        let witness = boundary.coedges.iter().find_map(|use_| {
            let MixedPcurve::RestrictedRim(uv) = &use_.pcurve else { return None; };
            let [a, b] = uv.clocks();
            let (lo, hi) = if a[1] < b[0] { (&a[1], &b[0]) } else { (&b[1], &a[0]) };
            let clock = ((lo + hi) / Q::from_integer(2.into())).to_f64()?;
            let exact = Q::from_float(clock)?;
            if exact <= *lo || exact >= *hi { return None; }
            let uv = interval_eval::evaluate_interval(uv.carrier(), Interval::point(clock)).ok()?;
            winding([[uv[0].lo, uv[0].hi], [uv[1].lo, uv[1].hi]]).ok()
        }).ok_or_else(|| unproved("Open SS child lacks a separated boundary witness"))?;
        signatures[slot] = witness.abs();
    }
    if !matches!(signatures, [0, 1] | [1, 0]) {
        return Err(unproved("Open SS children lack distinct material regions"));
    }
    let source = &network.models()[network.cuts()[0].sides[side].model];
    let domain = crate::face_domain::FaceDomain::new(source, descendant, tolerance)?;
    let mut remaining = material.region.domain_cells;
    let mut decisions = Vec::with_capacity(probes.len());
    for &probe in probes {
        let placement = domain.classify(probe, remaining.min(100_000))?;
        remaining = remaining.checked_sub(placement.cells)
            .ok_or_else(|| unproved("Open SS material domain allowance exhausted"))?;
        let mut decision = None;
        if placement.location == Location::Inside
            && let Ok(wind) = winding(probe)
            && let Some(slot) = signatures.iter().position(|&value| value == wind.abs())
        {
            let proof = qualify_boolean_face_box(query, probe, directions, material.boolean)?;
            decision = Some((children[slot], proof));
        }
        decisions.push(decision);
    }
    Ok((model, decisions))
}

/// Material proof for a rectangle containing a complete joint-cut child.
pub struct OpenSsChildMaterial {
    face: usize,
    disposition: crate::closed_solid::BooleanFaceDisposition,
    bounds: [[f64; 2]; 2],
    cover: Vec<crate::closed_solid::QualifiedSurfaceMaterialBox>,
    snapshot: super::StorageSnapshot,
}

impl OpenSsChildMaterial {
    pub fn face(&self) -> usize { self.face }
    pub fn disposition(&self) -> crate::closed_solid::BooleanFaceDisposition { self.disposition }
    pub fn bounds(&self) -> [[f64; 2]; 2] { self.bounds }
    pub fn cover(&self) -> &[crate::closed_solid::QualifiedSurfaceMaterialBox] { &self.cover }

    /// Supply the oriented face use to the exact shell stitcher.
    pub fn retained_use(&self, model: &MixedBrep) -> Result<Option<brep_topology::FaceUse>> {
        use crate::closed_solid::BooleanFaceDisposition::{Discard, Keep, Reverse};

        if model.snapshot != self.snapshot {
            return Err(unproved("Child material proof belongs to a different topology"));
        }
        if self.disposition == Discard {
            return Ok(None);
        }
        let mut uses = model.topology().shells.iter().flat_map(|shell| &shell.faces)
            .filter(|use_| use_.face == self.face);
        let use_ = uses.next().ok_or_else(|| unproved("Child face has no source shell use"))?;
        if uses.next().is_some() {
            return Err(unproved("Child face has multiple source shell uses"));
        }
        let reversed = match self.disposition {
            Keep => use_.reversed,
            Reverse => !use_.reversed,
            Discard => unreachable!(),
        };
        Ok(Some(brep_topology::FaceUse { face: self.face, reversed }))
    }
}

/// Prove uniform material over both complete child faces. An enclosing box
/// that reaches an opposing boundary must be refined before it can be used.
pub fn qualify_open_ss_child_faces(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    cut: &super::ClosedCutCandidate,
    query: crate::closed_solid::BooleanFace<'_>,
    directions: &[[f64; 3]],
    rim: RimEventLimits,
    limits: crate::closed_solid::SurfaceMaterialBoxLimits,
) -> Result<(MixedBrep, [OpenSsChildMaterial; 2])> {
    let other = child_material_opponent(cut, query)?;
    let (model, children) = split_open_ss_descendant(network, side, descendant, cut, rim)?;
    let qualify = |face| qualify_child_material(&model, face, other, query, directions, rim, limits);
    let faces = [qualify(children[0])?, qualify(children[1])?];
    Ok((model, faces))
}

/// Classify every child on the joint topology, retaining each proof or refusal
/// independently so the caller can refine only the unresolved children.
pub fn qualify_paired_open_ss_child_faces(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    cut: &super::ClosedCutCandidate,
    query: crate::closed_solid::BooleanFace<'_>,
    directions: &[[f64; 3]],
    rim: RimEventLimits,
    limits: crate::closed_solid::SurfaceMaterialBoxLimits,
) -> Result<(MixedBrep, [(usize, Result<OpenSsChildMaterial>); 4])> {
    let other = child_material_opponent(cut, query)?;
    let (model, [[a, b], [c, d]]) = split_paired_open_ss_descendants(network, side, cut, rim)?;
    let decisions = [a, b, c, d].map(|face| {
        (face, qualify_child_material(&model, face, other, query, directions, rim, limits))
    });
    Ok((model, decisions))
}

fn child_material_opponent<'a>(
    cut: &super::ClosedCutCandidate,
    query: crate::closed_solid::BooleanFace<'a>,
) -> Result<&'a crate::closed_solid::QualifiedClosedSolid> {
    use crate::closed_solid::BooleanSourceSide;

    let (solid, original_face, _, _, _) = cut.open_descendant_source();
    let (source, other) = match query.side {
        BooleanSourceSide::First => (query.solids[0], query.solids[1]),
        BooleanSourceSide::Second => (query.solids[1], query.solids[0]),
    };
    if query.face != original_face || source.model() != solid.model() {
        return Err(unproved("Material query does not identify the original finite cut face"));
    }
    Ok(other)
}

fn qualify_child_material(
    model: &MixedBrep,
    id: usize,
    other: &crate::closed_solid::QualifiedClosedSolid,
    query: crate::closed_solid::BooleanFace<'_>,
    directions: &[[f64; 3]],
    rim: RimEventLimits,
    limits: crate::closed_solid::SurfaceMaterialBoxLimits,
) -> Result<OpenSsChildMaterial> {
    use crate::closed_solid::qualify_surface_material_cover;

    let topology = model.topology();
    let face: &brep_topology::Face<Surface> = &topology.faces[id];
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for use_ in &topology.loops[face.outer].coedges {
        use nurbs_core::interval_eval::{Interval, evaluate_interval};
        let curve_box = |curve: &Curve, [lo, hi]: [f64; 2]| -> Result<[[f64; 2]; 2]> {
            let uv = evaluate_interval(curve, Interval::new(lo, hi)?)?;
            Ok([[uv[0].lo, uv[0].hi], [uv[1].lo, uv[1].hi]])
        };
        let projected = match &use_.pcurve {
            MixedPcurve::Rational(curve) => {
                let mut range = use_.trim().map_or_else(|| curve.domain(), |trim| trim.pcurve_parameter);
                range.sort_by(f64::total_cmp);
                curve_box(curve, range)?
            }
            MixedPcurve::RestrictedRim(uv) => {
                use num_traits::ToPrimitive;
                let [a, b] = uv.clocks();
                let lo = a[0].clone().min(b[0].clone());
                let hi = a[1].clone().max(b[1].clone());
                let lower = lo.to_f64().ok_or_else(|| unproved("Rim clock overflow"))?;
                let upper = hi.to_f64().ok_or_else(|| unproved("Rim clock overflow"))?;
                curve_box(uv.carrier(), [lower.next_down(), upper.next_up()])?
            }
            MixedPcurve::Root(uv) => {
                let MixedEdge::Root(edge) = &topology.edges[use_.edge].curve else {
                    return Err(unproved("Missing root carrier for child material cover"));
                };
                let box_ = edge.enclose(rim.geometry)?.uv;
                [box_[2 * uv.support], box_[2 * uv.support + 1]]
            }
        };
        for (range, part) in bounds.iter_mut().zip(projected) {
            range[0] = range[0].min(part[0]);
            range[1] = range[1].max(part[1]);
        }
    }
    let natural = crate::boolean_robustness::surface_uv_domains(&face.surface);
    for (range, native) in bounds.iter_mut().zip(natural) {
        range[0] = range[0].max(native[0]);
        range[1] = range[1].min(native[1]);
    }
    let (inside, cover) = qualify_surface_material_cover(other, &face.surface, bounds, directions, limits, 4)?;
    let disposition = query.operation.face_disposition(query.side, inside);
    Ok(OpenSsChildMaterial { face: id, disposition, bounds, cover, snapshot: model.snapshot.clone() })
}

mod path_patch;
pub(crate) use path_patch::{store_path_patch,restricted_uv_clocks};

mod section_rims;
pub(crate) use section_rims::store_section_rims;
