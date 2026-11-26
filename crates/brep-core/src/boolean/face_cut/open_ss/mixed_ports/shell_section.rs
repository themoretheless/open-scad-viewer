//! Continue original SS paths across the shared rational rims of a closed shell.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub enum ShellPathGeometry {
    Charts(ss::OrientedOpenFiberPath),
    Strip(ss::QualifiedSeparatedSsBranches),
    CrossingEllipse(ss::AxialConicSection),
}

pub struct ShellSectionPath {
    pub face: usize,
    pub path: ShellPathGeometry,
    /// Source world edge reached at the first and last path selector.
    pub rim_edges: [usize; 2],
    /// Parameter bounds on the original 3D edges, in native path order.
    pub rim_parameters: [[Q; 2]; 2],
}

pub struct ShellSection {
    oval_censuses: BTreeMap<usize, (ss::DiscoveredMixedFiberComponents, usize)>,
    pub paths: Vec<ShellSectionPath>,
    /// One shared vertex clock on each intersected source edge. Both original
    /// face charts isolate its unique intersection with the opposing carrier.
    pub rim_vertices: BTreeMap<usize, [Q; 2]>,
    pub crossing_patches: Vec<(usize, CrossingPatch)>,
    /// Directed path uses in each closed intersection on the opposing face.
    /// The boolean reverses the native direction of the path.
    pub cycles: Vec<Vec<(usize, bool)>>,
    /// Components contained wholly within one source face.
    pub interior_wires: Vec<(usize, ss::OriginalSsRootWire)>,
}

pub(super) use crate::face_cut::source_partition::control_bounds;

pub fn discover_shell_section(
    model: &crate::Model,
    shell: usize,
    target: &crate::Model,
    opposite_face: usize,
    limits: ss::ClosedSSBuildLimits,
) -> Result<ShellSection> {
    model.validate()?;
    target.validate()?;
    let shell_index = shell;
    let shell = model
        .shells
        .get(shell)
        .filter(|s| s.closed)
        .ok_or_else(|| invalid("Expected closed source shell"))?;
    let other = target
        .faces
        .get(opposite_face)
        .ok_or_else(|| invalid("Missing opposing face"))?;
    let s = &other.surface;
    rectangular_rim_sides(
        target,
        opposite_face,
        [
            [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
            [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
        ],
    )?;
    let bounds = control_bounds(s)?;
    let mut result = ShellSection {
        oval_censuses: BTreeMap::new(),
        paths: vec![],
        rim_vertices: BTreeMap::new(),
        crossing_patches: vec![],
        cycles: vec![],
        interior_wires: vec![],
    };
    let mut joins = BTreeMap::<usize, Vec<(usize, usize)>>::new();
    for face_use in &shell.faces {
        let face = face_use.face;
        let surface = &model.faces[face].surface;
        let b = control_bounds(surface)?;
        if (0..3).any(|k| b[k][1] < bounds[k][0] || bounds[k][1] < b[k][0]) {
            continue;
        }
        rectangular_rim_sides(
            model,
            face,
            [
                [
                    surface.knots_u[surface.degree_u],
                    surface.knots_u[surface.control_points.len()],
                ],
                [
                    surface.knots_v[surface.degree_v],
                    surface.knots_v[surface.control_points[0].len()],
                ],
            ],
        )?;
        let pair = ss::FiberSources::new(surface, s)?;
        if let Ok(Some(section)) = ss::discover_axial_conic_section(&pair) {
            let bind = |end: usize| {
                let bounds = section.ends()[end]
                    .each_ref()
                    .map(|r| [r.clone(), r.clone()]);
                bind_port_bounds(model, face, &section, surface, 0, end == 1, &bounds)
            };
            let rim = partition_bound_rim(model, [bind(0)?, bind(1)?])?;
            let rim_parameters = rim.ports.each_ref().map(|p| p.edge_parameter.clone());
            let rim_edges = rim.ports.each_ref().map(|p| p.edge);
            let patch = crossing_patch::crossing_patch(&rim, face, s, shell_index)?;
            result.crossing_patches.push((face, patch));
            for (end, edge) in rim_edges.into_iter().enumerate() {
                joins
                    .entry(edge)
                    .or_default()
                    .push((result.paths.len(), end));
            }
            if rim_edges[0] == rim_edges[1] {
                return Err(unproven(
                    "Crossing section reaches the same source rim twice",
                ));
            }
            result.paths.push(ShellSectionPath {
                face,
                path: ShellPathGeometry::CrossingEllipse(section),
                rim_edges,
                rim_parameters,
            });
            continue;
        }
        let owner = match ss::discover_regular_ss_components(&pair, limits) {
            Ok(owner) => owner,
            Err(error) => {
                let Some(strip) = ss::discover_separated_ss_branches(&pair, limits)? else {
                    return Err(error.into());
                };
                let rim = partition_mixed_rim(model, face, &strip, 0, 64)?;
                let rim_parameters = rim.ports.each_ref().map(|p| p.edge_parameter.clone());
                let rim_edges = rim.ports.each_ref().map(|p| p.edge);
                if rim_edges[0] == rim_edges[1] {
                    return Err(unproven("Separated path returns to the same rim"));
                }
                for (end, edge) in rim_edges.into_iter().enumerate() {
                    joins
                        .entry(edge)
                        .or_default()
                        .push((result.paths.len(), end));
                }
                let closed = strip.closed_branches();
                for branch in 0..closed.branches().len() {
                    let cycle = ss::order_closed_fiber_cycle(closed, branch, Default::default())?;
                    result
                        .interior_wires
                        .push((face, cycle.to_root_wire(Default::default())?));
                }
                result.paths.push(ShellSectionPath {
                    face,
                    path: ShellPathGeometry::Strip(strip),
                    rim_edges,
                    rim_parameters,
                });
                continue;
            }
        };
        let census = owner.proof();
        let ports = census
            .complete_simple_boundary_ports()
            .ok_or_else(|| unproven("Unresolved shell section port census"))?;
        let mut visited_rim = BTreeSet::new();
        for (id, ends) in ports.iter().enumerate() {
            if ends.is_empty() {
                let wire = ss::interior_component_root_wire(
                    &owner,
                    id,
                    limits.physical,
                    Default::default(),
                    Default::default(),
                )?;
                result.interior_wires.push((face, wire));
                continue;
            }
            let path = census.oriented_open_path(id, Default::default())?;
            let rim = partition_oriented_path_rim(model, face, &path, 0)?;
            let rim_parameters = rim.ports.each_ref().map(|p| p.edge_parameter.clone());
            let rim_edges = rim.ports.each_ref().map(|port| port.edge);
            for (end, edge) in rim_edges.into_iter().enumerate() {
                // Each incidence identifies the unique root on this complete
                // source edge against the same opposing carrier.
                if !visited_rim.insert(edge) {
                    return Err(unproven(
                        "Multiple shell section ports require ordered root identities",
                    ));
                }
                joins
                    .entry(edge)
                    .or_default()
                    .push((result.paths.len(), end));
            }
            result.paths.push(ShellSectionPath {
                face,
                path: ShellPathGeometry::Charts(path),
                rim_edges,
                rim_parameters,
            });
        }
        if ports.len() == 2 {
            if let Some(oval) = ports.iter().position(|ends| ends.is_empty()) {
                result.oval_censuses.insert(face, (owner, oval));
            }
        }
    }
    let mut links = vec![[None; 2]; result.paths.len()];
    for (edge, pair) in joins {
        let &[a, b] = pair.as_slice() else {
            return Err(unproven("Shell rim lacks two incident original paths"));
        };
        if result.paths[a.0].face == result.paths[b.0].face {
            return Err(unproven("Shell section returns to the same face at a join"));
        }
        let first = &result.paths[a.0].rim_parameters[a.1];
        let second = &result.paths[b.0].rim_parameters[b.1];
        let lo = std::cmp::max(&first[0], &second[0]);
        let hi = std::cmp::min(&first[1], &second[1]);
        if lo > hi {
            return Err(unproven("Incident cuts isolate disjoint clocks on the shared source edge"));
        }
        result.rim_vertices.insert(edge, [lo.clone(), hi.clone()]);
        links[a.0][a.1] = Some(b);
        links[b.0][b.1] = Some(a);
    }
    let mut seen = vec![false; links.len()];
    for start in 0..links.len() {
        if seen[start] {
            continue;
        }
        let mut cycle = vec![];
        let mut at = (start, 0);
        loop {
            if seen[at.0] {
                if at != (start, 0) {
                    return Err(unproven("Section closes at a different directed port"));
                }
                break;
            }
            seen[at.0] = true;
            cycle.push((at.0, at.1 == 1));
            at =
                links[at.0][1 - at.1].ok_or_else(|| unproven("Missing shell section successor"))?;
        }
        result.cycles.push(cycle);
    }
    Ok(result)
}

impl ShellSection {
    pub(crate) fn oval_placement(&self, source: &Model, path: &ShellSectionPath,
        charts: &ss::OrientedOpenFiberPath, wire: &ss::OriginalSsRootWire) -> Result<(usize, bool)> {
        let (owner, oval) = self.oval_censuses.get(&path.face)
            .ok_or_else(|| unproven("Missing original compound face census"))?;
        let contours = oriented_path_face_contours(source, path.face, charts, 0, Default::default())?;
        let parent = contours.interior_component_walk(owner.proof(), *oval)?;
        let (winding, _) = super::root_wire_witness(wire, 0)?;
        Ok((parent, contours.oval_agrees_with_rim(winding)?))
    }
    pub fn opposite_boundary_walks(&self)->Result<OppositeLoops>{opposite_loops::assemble(self)}
}
