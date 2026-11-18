//! Exact SS contacts with inherited rational rim edges, before loop assembly.
use super::*;
use num_rational::BigRational as Q;

#[derive(Clone, Copy, Debug)]
pub struct RimEventLimits {
    pub max_censuses: usize,
    pub algebra: ss::ExactSsGroebnerLimits,
    pub branch: ss::SsThirdSurfaceBranchLimits,
    pub geometry: ss::OriginalSsCurveLimits,
}

impl Default for RimEventLimits {
    fn default() -> Self {
        Self {
            max_censuses: 256,
            algebra: Default::default(),
            branch: Default::default(),
            geometry: Default::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RimEvent {
    pub contour_edge: usize,
    pub rim_edge: usize,
    pub witness: Arc<ss::QualifiedSsThirdSurfacePoint>,
    contour_clock: [Q; 2],
    native_uv: [[Q; 2]; 2],
    rim_pcurve_clock: [Q; 2],
    rim_phase: [i32; 2],
}

impl RimEvent {
    pub fn contour_clock(&self) -> &[Q; 2] {
        &self.contour_clock
    }

    pub fn rim_pcurve_clock(&self) -> &[Q; 2] {
        &self.rim_pcurve_clock
    }

    /// Period translation from the SS chart to the authored rim chart.
    pub fn rim_phase(&self) -> [i32; 2] {
        self.rim_phase
    }

    pub fn native_uv(&self) -> &[[Q; 2]; 2] {
        &self.native_uv
    }
}

/// Enumerate contacts on active iso-parametric hole rims of a qualified body.
/// An unresolved boundary, overlapping component, or corner event refuses the
/// census. Every returned vertex has original triple-surface authority.
pub fn discover_iso_rim_events(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<Vec<RimEvent>> {
    let model = solid.model();
    let wall = model
        .faces
        .get(face)
        .ok_or_else(|| unproved("Missing SS rim face"))?;
    let rims = wall.holes.iter().flat_map(|&id| &model.loops[id].coedges);
    discover_rim_events(model, face, wire, support, rims, None, limits)
}

/// Find where a closed contour meets the inserted edges of one open SS descendant.
pub fn discover_open_ss_rim_events(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<Vec<RimEvent>> {
    open_ss_events(network, side, descendant, wire, support, limits).map(|(_, events)| events)
}

fn open_ss_events<'a>(
    network: &'a crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<(&'a crate::Model, Vec<RimEvent>)> {
    if side >= 2 || !network.faces()[side].contains(&descendant) {
        return Err(unproved("Unknown open SS descendant"));
    }
    let mut owners = network.cuts().iter().map(|cut| &cut.sides[side]);
    let first = owners.next().ok_or_else(|| unproved("Open SS network has no cut edges"))?;
    let model = &network.models()[first.model];
    let mut edges = std::collections::BTreeSet::new();
    for cut in std::iter::once(first).chain(owners) {
        if cut.model != first.model {
            return Err(unproved("Open SS descendant has multiple model owners"));
        }
        edges.extend(cut.edges.iter().copied());
    }
    let face = &model.faces[descendant];
    if network.original_surface(side) != Some(&face.surface) {
        return Err(unproved("Open SS descendant has a different support chart"));
    }
    let third = network.original_surface(1 - side)
        .ok_or_else(|| unproved("Missing opposing open SS surface"))?;
    let rims = std::iter::once(face.outer).chain(face.holes.iter().copied())
        .flat_map(|id| &model.loops[id].coedges)
        .filter(|rim| edges.contains(&rim.edge));
    let events = discover_rim_events(model, descendant, wire, support, rims, Some(third), limits)?;
    Ok((model, events))
}

pub(super) fn discover_rim_events<'a>(
    model: &crate::Model,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    rims: impl Iterator<Item = &'a crate::Coedge> + Clone,
    third_surface: Option<&crate::Surface>,
    limits: RimEventLimits,
) -> Result<Vec<RimEvent>> {
    let wall = &model.faces[face];
    if support >= 2 || !(1..=4096).contains(&limits.max_censuses) {
        return Err(unproved("Invalid SS rim census policy"));
    }
    let surface = &wall.surface;
    let knots = [&surface.knots_u, &surface.knots_v];
    let periodic = [surface.periodic_u, surface.periodic_v];
    let periods = crate::root_model::face_periods(surface);
    for (axis, enabled) in periodic.into_iter().enumerate() {
        if enabled
            && nurbs_core::periodic_trim::verify_surface_seam_identity(surface, axis)?.is_none()
        {
            return Err(unproved("SS rim period needs exact original seam identity"));
        }
    }
    let q = |x| Q::from_float(x).unwrap();
    let mut attempts = 0;
    let mut events = Vec::new();
    for (contour_edge, edge) in wire.edges().iter().enumerate() {
        let first_event = events.len();
        let source = edge.curve().source();
        if [source.first(), source.second()][support] != surface {
            return Err(unproved("SS rim census has a different original support"));
        }
        let enclosure = edge.enclose(limits.geometry)?;
        let world = enclosure.world;
        let ports = [
            edge.start().parameter_bounds(),
            edge.end().parameter_bounds(),
        ];
        let (start, end) = if edge.forward() {
            (ports[0], ports[1])
        } else {
            (ports[1], ports[0])
        };
        let mut transferred = None;
        for rim in rims.clone() {
            let curve = &model.edges[rim.edge].curve;
            if (0..3).any(|axis| {
                curve
                    .control_points
                    .iter()
                    .all(|p| p[axis] < world[axis][0])
                    || curve
                        .control_points
                        .iter()
                        .all(|p| p[axis] > world[axis][1])
            }) {
                continue;
            }
            let pcurves = crate::face_domain::active_coedge_pcurves(surface, rim)?;
            let [pcurve] = pcurves.as_slice() else {
                return Err(unproved(
                    "SS rim census needs one active iso-parametric pcurve",
                ));
            };
            if pcurve.degree != 1 || pcurve.periodic || pcurve.control_points.len() != 2 {
                return Err(unproved(
                    "SS rim census needs a linear iso-parametric pcurve",
                ));
            }
            let a = &pcurve.control_points[0];
            let b = &pcurve.control_points[1];
            let fixed = (0..2)
                .find(|&k| a[k] == b[k] && a[1 - k] != b[1 - k])
                .ok_or_else(|| unproved("SS rim is not a nondegenerate iso-parameter segment"))?;
            let free = 1 - fixed;
            let range = [q(a[free].min(b[free])), q(a[free].max(b[free]))];
            let station = q(a[fixed]);
            let chart_bounds = [enclosure.uv[2 * support], enclosure.uv[2 * support + 1]];
            let authored = std::array::from_fn(|axis| [a[axis].min(b[axis]), a[axis].max(b[axis])]);
            let phase_bounds = crate::root_model::overlapping_period_offsets(
                chart_bounds,
                authored,
                &periods,
                periodic,
            )?;
            let mut phases = Vec::new();
            crate::root_model::visit_period_offsets(phase_bounds, |phase| {
                let shift: [Q; 2] =
                    std::array::from_fn(|k| &periods[k] * Q::from_integer(phase[k].into()));
                phases.push((phase, shift));
                Ok(())
            })?;
            if phases.is_empty() {
                continue;
            }
            let third = third_surface.or_else(|| model
                .faces
                .iter()
                .enumerate()
                .find(|(id, other)| {
                    *id != face
                        && std::iter::once(other.outer)
                            .chain(other.holes.iter().copied())
                            .any(|id| {
                                model.loops[id]
                                    .coedges
                                    .iter()
                                    .any(|coedge| coedge.edge == rim.edge)
                            })
                })
                .map(|(_, other)| &other.surface))
                .ok_or_else(|| unproved("SS rim requires its adjacent original surface"))?;
            if transferred.is_none() {
                transferred = Some(edge.curve().qualify_third_surface_chart(
                    limits.algebra,
                    ss::DeflatedSsFiberLimits {
                        max_interval_operations: limits.geometry.interval_operations,
                        projection: limits.geometry.projection,
                        ..Default::default()
                    },
                )?);
            }
            let chart = transferred.as_ref().unwrap();
            let source_clock = edge.curve().original_clock_bounds(&[q(0.), q(1.)])?;
            let clock_scale = &source_clock[1] - &source_clock[0];
            for u in third.degree_u..third.control_points.len() {
                for v in third.degree_v..third.control_points[0].len() {
                    if third.knots_u[u] == third.knots_u[u + 1]
                        || third.knots_v[v] == third.knots_v[v + 1]
                    {
                        continue;
                    }
                    if attempts == limits.max_censuses {
                        return Err(unproved("SS rim census allowance exhausted"));
                    }
                    attempts += 1;
                    let candidates = Arc::new(chart.third_surface_candidates(
                        third,
                        [u, v],
                        limits.algebra,
                    )?);
                    let census = ss::QualifiedSsThirdSurfaceBranchCensus::qualify(
                        candidates,
                        chart.clone(),
                        limits.branch,
                    )?;
                    for entry in census.entries() {
                        let ss::SsThirdSurfaceBranchEntry::Inside(witness) = entry else {
                            continue;
                        };
                        let original = witness.source().original();
                        let spans = &original.spans()[2 * support..2 * support + 2];
                        let uv: [[Q; 2]; 2] = std::array::from_fn(|k| {
                            let offset = q(knots[k][spans[k]]);
                            let scale = q(knots[k][spans[k] + 1]) - &offset;
                            witness.local_bounds()[2 * support + k]
                                .each_ref()
                                .map(|local| &offset + &scale * local)
                        });
                        let mut matching = None;
                        for &(phase, ref shift) in &phases {
                            let fixed_bounds = uv[fixed].each_ref().map(|x| x + &shift[fixed]);
                            let free_bounds = uv[free].each_ref().map(|x| x + &shift[free]);
                            if fixed_bounds[1] < station
                                || station < fixed_bounds[0]
                                || free_bounds[1] < range[0]
                                || range[1] < free_bounds[0]
                            {
                                continue;
                            }
                            if matching
                                .replace((phase, fixed_bounds, free_bounds))
                                .is_some()
                            {
                                return Err(unproved(
                                    "SS rim event overlaps multiple authored period images",
                                ));
                            }
                        }
                        let Some((phase, fixed_bounds, free_bounds)) = matching else {
                            continue;
                        };
                        let clock = witness
                            .point()
                            .with_query_policy(ss::SsAlgebraicPointLimits {
                                bisections: limits.branch.point.bisections,
                                clock: limits.branch.point.clock,
                                geometry: limits.geometry,
                            })?
                            .clock_bounds()?;
                        let clock = chart.original_clock_bounds(&clock)?.map(|value| {
                            (value - &source_clock[0]) / &clock_scale
                        });
                        if clock[1] < start[0] || end[1] < clock[0] {
                            continue;
                        }
                        if fixed_bounds != [station.clone(), station.clone()]
                            || !(range[0] < free_bounds[0] && free_bounds[1] < range[1])
                            || !(start[1] < clock[0] && clock[1] < end[0])
                        {
                            return Err(unproved("SS rim event has unresolved interior ownership"));
                        }
                        let weights = [q(pcurve.weights[0]), q(pcurve.weights[1])];
                        let domain = rim
                            .trim()
                            .map_or_else(|| rim.pcurve.domain(), |trim| trim.pcurve_parameter)
                            .map(q);
                        let first = q(a[free]);
                        let signed_width = q(b[free]) - &first;
                        let mut rim_pcurve_clock = free_bounds.each_ref().map(|coordinate| {
                            let fraction = (coordinate - &first) / &signed_width;
                            let numerator = &fraction * &weights[0];
                            let normalized =
                                &numerator / (&numerator + (q(1.) - fraction) * &weights[1]);
                            &domain[0] + (&domain[1] - &domain[0]) * normalized
                        });
                        rim_pcurve_clock.sort();
                        events.push(RimEvent {
                            contour_edge,
                            rim_edge: rim.edge,
                            witness: witness.clone(),
                            contour_clock: clock,
                            native_uv: uv,
                            rim_pcurve_clock,
                            rim_phase: phase,
                        });
                    }
                }
            }
        }
        let ordered = &mut events[first_event..];
        ordered.sort_by(|a, b| a.contour_clock[0].cmp(&b.contour_clock[0]));
        if ordered
            .windows(2)
            .any(|pair| pair[0].contour_clock[1] >= pair[1].contour_clock[0])
        {
            return Err(unproved(
                "SS rim events do not have distinct ordered clocks",
            ));
        }
        if !edge.forward() {
            ordered.reverse();
        }
    }
    Ok(events)
}

/// Restrict the original SS wire at every certified inherited-hole event.
/// Event indices identify the incoming piece; the next piece starts at the
/// same original selector. The source seam phases stay on the original ports.
pub fn split_ss_wire_at_iso_rims(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<(ss::OriginalSsRootWire, Vec<(usize, RimEvent)>)> {
    let events = discover_iso_rim_events(solid, face, wire, support, limits)?;
    split_wire(wire, events, limits)
}

/// Split the closed contour and open rim intervals from the same exact census.
pub fn split_ss_wire_at_open_ss_rims(
    network: &crate::ss_face_membership::QualifiedOpenSSNetwork<'_, '_, '_, '_, '_>,
    side: usize,
    descendant: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<IsoRimSplit> {
    let (model, events) = open_ss_events(network, side, descendant, wire, support, limits)?;
    let rims = partition_rims(model, descendant, events.clone())?;
    let (wire, contour_events) = split_wire(wire, events, limits)?;
    Ok(IsoRimSplit { wire, contour_events, rims })
}

fn split_wire(
    wire: &ss::OriginalSsRootWire,
    events: Vec<RimEvent>,
    limits: RimEventLimits,
) -> Result<(ss::OriginalSsRootWire, Vec<(usize, RimEvent)>)> {
    let mut events = events.into_iter().peekable();
    let mut pieces = Vec::new();
    let mut lineage = Vec::new();
    for (index, edge) in wire.edges().iter().enumerate() {
        let mut edge_events = Vec::new();
        let mut ports = Vec::new();
        while events
            .peek()
            .is_some_and(|event| event.contour_edge == index)
        {
            let event = events.next().unwrap();
            let point = event
                .witness
                .point()
                .with_query_policy(ss::SsAlgebraicPointLimits {
                    bisections: limits.branch.point.bisections,
                    clock: limits.branch.point.clock,
                    geometry: limits.geometry,
                })?;
            ports.push(ss::bind_original_ss_port(
                Arc::new(point),
                edge.curve().clone(),
                [0; 4],
                limits.geometry,
            )?);
            edge_events.push(event);
        }
        if edge_events.is_empty() {
            pieces.push(edge.clone());
            continue;
        }
        let partition = ss::QualifiedOriginalSsEdgePartition::qualify(
            edge.clone(),
            ports,
            ss::SsRootEdgePartitionLimits {
                clock: limits.branch.point.clock,
                geometry: limits.geometry,
                ..Default::default()
            },
        )?;
        for (event, &vertex) in edge_events.into_iter().zip(partition.cut_vertices()) {
            if !(1..partition.pieces().len()).contains(&vertex) {
                return Err(unproved("SS rim event did not split its source edge"));
            }
            lineage.push((pieces.len() + vertex - 1, event));
        }
        pieces.extend_from_slice(partition.pieces());
    }
    Ok((ss::OriginalSsRootWire::new(pieces)?, lineage))
}

/// A source edge restriction. The inner pairs enclose the exact endpoints,
/// which are identified by the events at the corresponding interior stations.
#[derive(Clone, Debug)]
pub struct RimEdgeFragment {
    pub world_clocks: [[Q; 2]; 2],
    pub events: [Option<usize>; 2],
    pub uses: Vec<RimUseFragment>,
}

#[derive(Clone, Debug)]
pub struct RimUseFragment {
    pub wire: usize,
    pub coedge: usize,
    /// Pcurve endpoint clocks in increasing world-parameter order.
    pub pcurve_clocks: [[Q; 2]; 2],
}

#[derive(Clone, Debug)]
pub struct RimEdgePartition {
    pub edge: usize,
    pub events: Vec<RimEvent>,
    pub fragments: Vec<RimEdgeFragment>,
}

fn rim_use_clocks(curve: &Curve, use_: &crate::Coedge) -> ([Q; 2], [Q; 2]) {
    let q = |x| Q::from_float(x).unwrap();
    let world_domain = curve.domain().map(q);
    let (mut world, uv) = match use_.trim() {
        Some(trim) => (trim.curve_parameter.map(q), trim.pcurve_parameter.map(q)),
        None => (world_domain.clone(), use_.pcurve.domain().map(q)),
    };
    if use_.reversed {
        for clock in &mut world {
            *clock = &world_domain[0] + &world_domain[1] - &*clock;
        }
    }
    (world, uv)
}

fn map_clock(value: &[Q; 2], from: &[Q; 2], to: &[Q; 2]) -> [Q; 2] {
    let mut mapped = value
        .each_ref()
        .map(|clock| &to[0] + (clock - &from[0]) * (&to[1] - &to[0]) / (&from[1] - &from[0]));
    mapped.sort();
    mapped
}

/// Split inherited rim parameter ranges at the certified SS events. Each
/// restriction keeps the original world curve and both original pcurves.
pub fn partition_iso_rim_edges(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<Vec<RimEdgePartition>> {
    let events = discover_iso_rim_events(solid, face, wire, support, limits)?;
    partition_rims(solid.model(), face, events)
}

#[derive(Clone, Debug)]
pub struct IsoRimSplit {
    pub wire: ss::OriginalSsRootWire,
    /// Each index identifies the piece ending at the accompanying event.
    pub contour_events: Vec<(usize, RimEvent)>,
    pub rims: Vec<RimEdgePartition>,
}

/// Split both carriers from a single census so their corresponding endpoints
/// hold the same original event witness, including for non-binary parameters.
pub fn split_iso_rims_and_ss_wire(
    solid: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    limits: RimEventLimits,
) -> Result<IsoRimSplit> {
    let events = discover_iso_rim_events(solid, face, wire, support, limits)?;
    let rims = partition_rims(solid.model(), face, events.clone())?;
    let (wire, contour_events) = split_wire(wire, events, limits)?;
    Ok(IsoRimSplit {
        wire,
        contour_events,
        rims,
    })
}

fn partition_rims(
    model: &crate::Model,
    face: usize,
    events: Vec<RimEvent>,
) -> Result<Vec<RimEdgePartition>> {
    let mut by_edge = std::collections::BTreeMap::<usize, Vec<RimEvent>>::new();
    for event in events {
        by_edge.entry(event.rim_edge).or_default().push(event);
    }
    let mut partitions = Vec::with_capacity(by_edge.len());
    for (edge, events) in by_edge {
        let curve = &model.edges[edge].curve;
        let uses: Vec<_> = model
            .loops
            .iter()
            .enumerate()
            .flat_map(|(id, wire)| {
                wire.coedges
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, use_)| {
                        (use_.edge == edge).then_some((id, index, use_))
                    })
            })
            .collect();
        let source = uses
            .iter()
            .find(|(id, _, _)| *id == model.faces[face].outer || model.faces[face].holes.contains(id))
            .ok_or_else(|| unproved("SS rim partition lost its source pcurve"))?;
        let (world, uv) = rim_use_clocks(curve, source.2);
        let mut active = world.clone();
        active.sort();
        if uses.len() != 2
            || uses.iter().any(|(_, _, use_)| {
                let (mut other, _) = rim_use_clocks(curve, use_);
                other.sort();
                other != active
            })
        {
            return Err(unproved(
                "SS rim restrictions need two uses of the same world interval",
            ));
        }
        let mut cuts: Vec<_> = events
            .into_iter()
            .map(|event| {
                let clock = map_clock(event.rim_pcurve_clock(), &uv, &world);
                (clock, event)
            })
            .collect();
        cuts.sort_by(|a, b| a.0[0].cmp(&b.0[0]));
        let mut stations = vec![[active[0].clone(), active[0].clone()]];
        let mut events = Vec::with_capacity(cuts.len());
        for (clock, event) in cuts {
            stations.push(clock);
            events.push(event);
        }
        stations.push([active[1].clone(), active[1].clone()]);
        if stations.windows(2).any(|pair| pair[0][1] >= pair[1][0]) {
            return Err(unproved("SS rim world clocks are not strictly ordered"));
        }
        let fragments = stations
            .windows(2)
            .enumerate()
            .map(|(index, ends)| {
                let world_clocks = [ends[0].clone(), ends[1].clone()];
                let uses = uses
                    .iter()
                    .map(|&(wire, coedge, use_)| {
                        let (world, uv) = rim_use_clocks(curve, use_);
                        RimUseFragment {
                            wire,
                            coedge,
                            pcurve_clocks: world_clocks
                                .each_ref()
                                .map(|clock| map_clock(clock, &world, &uv)),
                        }
                    })
                    .collect();
                RimEdgeFragment {
                    world_clocks,
                    events: [
                        index.checked_sub(1),
                        (index < events.len()).then_some(index),
                    ],
                    uses,
                }
            })
            .collect();
        partitions.push(RimEdgePartition {
            edge,
            events,
            fragments,
        });
    }
    Ok(partitions)
}
