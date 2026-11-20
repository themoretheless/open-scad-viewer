//! Topology-owned support discovery and cyclic corner neighborhoods.
//! Surface-pair proposals are not admitted trimmed contacts or sewn solids.
use crate::{
    region_replacement::{plan_radius_network, EdgeRadius, RadiusNetwork},
    Model,
};
use nurbs_core::{offset::fillet_surfaces::FilletOptions, Error, Result};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq)]
pub struct CornerFan {
    pub vertex: usize,
    /// Cyclic original edges; rotation starts at the smallest edge index.
    pub edges: Vec<usize>,
    /// faces[i] joins edges[i] to edges[(i+1)%n].
    pub faces: Vec<usize>,
    /// Prescribed radius for each original edge, None for unselected edges.
    pub radii_mm: Vec<Option<f64>>,
    /// True when each listed sector follows its oriented shell face at this vertex.
    pub follows_shell_orientation: bool,
}
pub struct Discovery {
    pub network: RadiusNetwork,
    pub fans: Vec<CornerFan>,
    pub topology_visits: usize,
}
fn refuse(message: &str) -> Error {
    Error::new("BREP_CONTACT_TOPOLOGY", message)
}
/// Discover without coordinate sorting, normal fitting, or vertex welding.
/// Supports arbitrary valid source NURBS definitions; this is combinatorial,
/// not evidence that a geometric blend exists for the prescribed radii.
pub fn discover(
    source: &Model,
    shell: usize,
    requested: &[EdgeRadius],
    max_visits: usize,
) -> Result<Discovery> {
    let network = plan_radius_network(source, shell, requested, max_visits)?;
    let mut visits = network.topology_visits;
    let mut tick = || -> Result<()> {
        if visits >= max_visits {
            return Err(refuse("Corner fan work exhausted"));
        }
        visits += 1;
        Ok(())
    };
    let radii: BTreeMap<_, _> = network
        .edges
        .iter()
        .map(|e| (e.edge, e.radius_mm))
        .collect();
    let mut neighborhoods: BTreeMap<_, BTreeMap<usize, Vec<(usize, usize, bool)>>> = network
        .corners
        .iter()
        .map(|c| (c.vertex, BTreeMap::new()))
        .collect();
    // Each oriented wire junction belongs to one vertex. Index selected
    // junctions once even when many selected edges share the same shell.
    for owned in &source.shells[shell].faces {
        tick()?;
        let face = &source.faces[owned.face];
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let coedges = &source.loops[wire].coedges;
            for i in 0..coedges.len() {
                tick()?;
                let a = &coedges[i];
                let b = &coedges[(i + 1) % coedges.len()];
                let vertex = source.edges[a.edge].vertices[usize::from(!a.reversed)];
                let Some(adj) = neighborhoods.get_mut(&vertex) else {
                    continue;
                };
                if a.edge == b.edge
                    || source.edges[b.edge].vertices[usize::from(b.reversed)] != vertex
                {
                    return Err(refuse("Ambiguous corner incidence"));
                }
                adj.entry(a.edge).or_default().push((b.edge, owned.face, !owned.reversed));
                adj.entry(b.edge).or_default().push((a.edge, owned.face, owned.reversed));
            }
        }
    }
    let mut fans = Vec::new();
    for corner in &network.corners {
        let incident: BTreeSet<_> = corner.incident.iter().copied().collect();
        let adjacency = &neighborhoods[&corner.vertex];
        if incident.len() < 3
            || adjacency.len() != incident.len()
            || adjacency.values().any(|a| a.len() != 2 || a[0].0 == a[1].0)
        {
            return Err(refuse("Corner needs one simple closed face fan"));
        }
        let first = *incident.first().unwrap();
        let mut edges = vec![first];
        let mut faces = Vec::new();
        let mut visited = BTreeSet::from([first]);
        let mut orientation = None;
        let mut previous = None;
        let mut current = first;
        loop {
            tick()?;
            let next = adjacency[&current]
                .iter()
                .filter(|(edge, _, _)| Some(*edge) != previous)
                .min()
                .copied()
                .ok_or_else(|| refuse("Broken fan"))?;
            if orientation.replace(next.2).is_some_and(|forward| forward != next.2) {
                return Err(refuse("Inconsistent oriented corner sectors"));
            }
            faces.push(next.1);
            if next.0 == first {
                break;
            }
            if !visited.insert(next.0) {
                return Err(refuse("Disconnected or repeated fan"));
            }
            edges.push(next.0);
            previous = Some(current);
            current = next.0;
        }
        if edges.len() != incident.len() {
            return Err(refuse("Disconnected corner fan"));
        }
        fans.push(CornerFan {
            vertex: corner.vertex,
            follows_shell_orientation: orientation.ok_or_else(|| refuse("Empty fan"))?,
            radii_mm: edges.iter().map(|e| radii.get(e).copied()).collect(),
            edges,
            faces,
        });
    }
    drop(tick);
    Ok(Discovery {
        network,
        fans,
        topology_visits: visits,
    })
}

/// A fresh complete original-edge/support lift check, before offset marching.
/// This binds source incidence geometrically; it does not bind a future offset
/// branch to the edge or prove that contacts lie inside the trimmed faces.
pub fn inspect_source_edge(
    source: &Model,
    shell: usize,
    request: EdgeRadius,
    max_visits: usize,
    max_cells: usize,
    max_exact: u64,
) -> Result<nurbs_core::surface_g2_pcurves::Positions> {
    let plan = plan_radius_network(source, shell, &[request], max_visits)?;
    let edge = &plan.edges[0];
    let coedges = edge.supports.map(|f| {
        let face = &source.faces[f];
        std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .flat_map(|w| &source.loops[w].coedges)
            .find(|c| c.edge == edge.edge)
            .unwrap()
    });
    let curve = &source.edges[edge.edge].curve;
    let pcurves = coedges.map(|c| &c.pcurve);
    let supports = edge.supports.map(|f| &source.faces[f].surface);
    let reversed = coedges.map(|c| c.reversed);
    if let Some(world) = coedges[0].edge_interval() {
        let trims = coedges.map(|c| c.trim().unwrap());
        if trims.iter().any(|trim| trim.periodic_lift != [[0; 2]; 2]) {
            return Err(refuse("Active fillet support needs an unwrapped UV chart"));
        }
        return nurbs_core::surface_g2_pcurves::verify_trimmed_positions(
            curve,
            pcurves,
            supports,
            reversed,
            (world, trims.map(|trim| trim.pcurve_parameter)),
            source.tolerance_mm,
            max_cells,
            max_exact,
        );
    }
    nurbs_core::surface_g2_pcurves::verify_positions(
        curve,
        pcurves,
        supports,
        reversed,
        source.tolerance_mm,
        max_cells,
        max_exact,
    )
}

/// Automatically select the original two support charts of a requested edge.
/// The existing numerical surface-pair marcher may discover another branch:
/// even VerifiedContacts certifies lifts only, NOT association to this edge,
/// trimmed-face membership, G2, curvature <=10/mm, corner ends, or closure.
/// Callers must retain this report as a proposal until those gates pass.
pub fn propose_edge(
    source: &Model,
    shell: usize,
    request: EdgeRadius,
    options: &FilletOptions,
    max_visits: usize,
    max_cells: usize,
    max_exact: u64,
) -> Result<super::Report> {
    let plan = plan_radius_network(source, shell, &[request], max_visits)?;
    let edge = &plan.edges[0];
    let original = inspect_source_edge(source, shell, request, max_visits, max_cells, max_exact)?;
    if !original.proven {
        return Err(refuse("Original edge/support lifts remain unproven"));
    }
    let supports = edge.supports.map(|f| &source.faces[f].surface);
    super::build_g2(
        supports,
        edge.radius_mm,
        options,
        source.tolerance_mm,
        max_cells.saturating_sub(original.cells),
        max_exact.saturating_sub(original.exact_work),
    )
}

pub struct BoundEdgeProposal {
    /// Surface construction and fresh contact-lift report.
    pub candidate: super::Report,
    /// Absent when the builder could not produce both actual contacts.
    /// Bound concerns selected-edge collar ownership only, never solid admission.
    pub branch: Option<super::branch::Report>,
    /// Separate partial/full ownership status for convex nonrectangular charts.
    pub convex_branch: Option<super::convex_branch::Report>,
}
/// Propose automatically and freshly attempt selected-edge branch ownership.
/// All geometric cell/exact work is shared across proposal and binding. A
/// successful numerical proposal cannot silently acquire an ownership flag.
pub fn propose_bound_edge(
    source: &Model,
    shell: usize,
    request: EdgeRadius,
    options: &FilletOptions,
    max_visits: usize,
    max_cells: usize,
    max_exact: u64,
) -> Result<BoundEdgeProposal> {
    let original = inspect_source_edge(source, shell, request, max_visits, max_cells, max_exact)?;
    if !original.proven {
        return Err(refuse("Original edge/support lifts remain unproven"));
    }
    let plan = plan_radius_network(source, shell, &[request], max_visits)?;
    let edge = &plan.edges[0];
    let mut candidate = super::build_g2(
        edge.supports.map(|f| &source.faces[f].surface),
        request.radius_mm,
        options,
        source.tolerance_mm,
        max_cells.saturating_sub(original.cells),
        max_exact.saturating_sub(original.exact_work),
    )?;
    candidate.cells += original.cells;
    candidate.exact_work += original.exact_work;
    let branch =
        if let (Some(skin), Some(contacts)) = (&candidate.fillet.surface, &candidate.contacts) {
            Some(super::branch::inspect(
                source,
                shell,
                request,
                skin,
                [&contacts[0], &contacts[1]],
                super::branch::RibbonBudget {
                    max_visits,
                    max_cells: max_cells.saturating_sub(candidate.cells),
                    max_exact: max_exact.saturating_sub(candidate.exact_work),
                },
            )?)
        } else {
            None
        };
    let convex_branch = if let (Some(skin), Some(contacts), Some(first)) =
        (&candidate.fillet.surface, &candidate.contacts, &branch)
    {
        if first.decision == super::branch::Decision::Unresolved {
            Some(super::convex_branch::inspect(
                source,
                shell,
                request,
                skin,
                [&contacts[0], &contacts[1]],
                super::convex_branch::BranchBudget {
                    max_visits: max_visits,
                    max_cells: max_cells
                        .saturating_sub(candidate.cells)
                        .saturating_sub(first.cells),
                    max_exact: max_exact
                        .saturating_sub(candidate.exact_work)
                        .saturating_sub(first.exact_work),
                    max_uv_work: max_visits.min(1000000),
                },
            )?)
        } else {
            None
        }
    } else {
        None
    };
    Ok(BoundEdgeProposal {
        candidate,
        branch,
        convex_branch,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extend(c: &crate::Curve, a: f64, b: f64) -> crate::Curve {
        assert!((1..=2).contains(&c.degree));
        assert_eq!(c.control_points.len(), c.degree + 1);
        assert!(c.weights.iter().all(|w| *w == 1.));
        let mut out = c.clone();
        for axis in 0..c.control_points[0].len() {
            let p = c.control_points[0][axis];
            let d = c.control_points[1][axis] - p;
            let q = if c.degree == 2 {
                c.control_points[2][axis] - p - 2. * d
            } else {
                0.
            };
            let value = |t| p + c.degree as f64 * d * t + q * t * t;
            out.control_points[0][axis] = value(a);
            out.control_points[c.degree][axis] = value(b);
            if c.degree == 2 {
                out.control_points[1][axis] = value(a) + (b - a) * (d + a * q);
            }
        }
        out.knots = [0., 1.]
            .into_iter()
            .flat_map(|k| std::iter::repeat_n(k, c.degree + 1))
            .collect();
        out
    }

    fn assert_active_lifts(mut model: Model, edge: usize) {
        model.edges[edge].curve = extend(&model.edges[edge].curve, -0.25, 1.75);
        for c in model
            .loops
            .iter_mut()
            .flat_map(|wire| &mut wire.coedges)
            .filter(|c| c.edge == edge)
        {
            let pcurve = extend(&c.pcurve.reverse().unwrap(), -0.5, 1.5);
            *c = crate::Coedge::new(edge, c.reversed, pcurve)
                .with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: [0.125, 0.625],
                    pcurve_parameter: [0.75, 0.25],
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
        model.rebuild_topology_ids();
        let request = EdgeRadius {
            edge,
            radius_mm: 1.,
        };
        let proof = inspect_source_edge(&model, 0, request, 100_000, 0, 100_000).unwrap();
        assert!(proof.proven);
        assert_eq!(proof.upper, Some(0.));
        assert_eq!(proof.cells, 0);
        assert!(proof.sides.iter().all(|side| {
            side.exact
                .as_ref()
                .is_some_and(|proof| proof.outcome == cad_predicates::BezierIdentity::Equal)
        }));
        assert!(
            !inspect_source_edge(&model, 0, request, 100_000, 0, 0)
                .unwrap()
                .proven
        );
    }

    #[test]
    fn source_edge_proof_uses_active_world_and_independent_uv_domains() {
        assert_active_lifts(crate::cuboid([0.; 3], [8.; 3]).unwrap(), 0);
    }

    #[test]
    fn curved_active_source_binds_an_extruded_wall_and_planar_cap() {
        let arc = crate::Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![-1., 0.], vec![0., -2.], vec![1., 0.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let rest = crate::Curve::from_polyline(vec![
            vec![1., 0.],
            vec![1., 2.],
            vec![-1., 2.],
            vec![-1., 0.],
        ])
        .unwrap();
        let model = crate::prism::extrude_exact_profile(&[vec![arc, rest]], 0., 2.).unwrap();
        let edge = model
            .edges
            .iter()
            .position(|e| e.curve.degree == 2)
            .unwrap();
        assert_active_lifts(model, edge);
    }
}
