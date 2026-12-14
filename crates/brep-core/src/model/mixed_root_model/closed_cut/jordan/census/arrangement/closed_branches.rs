use super::*;

/// Regions of one finite face cut by the complete closed branch census.
pub struct ClosedBranchArrangement {
    pub model: MixedBrep,
    /// Original census indices for the retained branches in region order.
    pub branches: Vec<usize>,
    /// Exterior first, followed by the immediate interior of each retained branch.
    pub region_faces: Vec<usize>,
    pub parents: Vec<Option<usize>>,
}

/// Subdivide a single solid face when the opposing support is a surface.
/// Branches must be wholly interior or certified outside the bounded face.
pub fn split_closed_branch_arrangement(
    source: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    owner: &ss::QualifiedClosedFiberBranches,
    support: usize,
    limits: InteriorLoopLimits,
    cycle_limits: ss::ClosedFiberCycleLimits,
) -> Result<ClosedBranchArrangement> {
    if support >= 2
        || owner.branches().is_empty()
        || owner.branches().len() > 64
        || !owner.owner().proof().coverage().covers_entire_surfaces()
    {
        return Err(unproved(
            "Single-face arrangement needs complete closed branch coverage",
        ));
    }
    let original = source.model();
    let surface = &original
        .faces
        .get(face)
        .ok_or_else(|| unproved("Missing branch support face"))?
        .surface;
    let placement = limits.cuts[support];
    let domain = crate::face_domain::FaceDomain::new(original, face, placement.tolerance_uv)?;
    let mut remaining = placement.placement_domain_cells;
    let mut cuts = Vec::new();
    let mut branches = Vec::new();
    for index in 0..owner.branches().len() {
        let cycle = ss::order_closed_fiber_cycle(owner, index, cycle_limits)?;
        let wire = cycle.to_root_wire(limits.geometry)?;
        let pair = wire.edges()[0].curve().source();
        if surface
            != if support == 0 {
                pair.first()
            } else {
                pair.second()
            }
        {
            return Err(unproved(
                "Branch does not belong to the original support face",
            ));
        }
        let mut outside = true;
        for edge in wire.edges() {
            if remaining == 0 {
                return Err(unproved("Finite branch exclusion work exhausted"));
            }
            let uv = edge.enclose(limits.geometry)?.uv;
            let result = domain.classify(
                [uv[2 * support], uv[2 * support + 1]],
                remaining.min(100000),
            )?;
            remaining -= result.cells;
            if result.location != Location::Outside {
                outside = false;
                break;
            }
        }
        if outside {
            continue;
        }
        let seed = find_cycle_cut_seed(
            original,
            face,
            &wire,
            support,
            placement,
            placement.placement_queries,
        )?;
        cuts.push(split_closed_contour_candidate(
            source, face, &wire, support, seed, placement,
        )?);
        branches.push(index);
    }
    let mut topology = MixedBrep::from_closed_solid(source)?.topology;
    let cuts: Vec<_> = cuts.iter().map(|cut| (cut, support)).collect();
    let arrangement = CensusArrangementLimits {
        geometry: limits.geometry,
        winding: placement.per_boundary_winding,
        sectors: Default::default(),
        crossings: Default::default(),
    };
    let regions = append_face_contours(&mut topology, face, &cuts, arrangement)?;
    if regions.crossed {
        return Err(unproved("Closed branch census needs non-crossing contours"));
    }
    Ok(ClosedBranchArrangement {
        model: MixedBrep::from_topology(topology)?,
        branches,
        region_faces: regions.faces,
        parents: regions.parents,
    })
}
