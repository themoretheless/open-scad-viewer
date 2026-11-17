//! Fresh contact-clock roots own one shared middle edge on both source faces.
use crate::{Model, TopoId, feature_ops::edge_partition as shared,
    fillet_contact::{Contact, convex_branch as branch}, region_replacement::EdgeRadius};
use nurbs_core::{Error, Result, interval_eval::{self, Interval as I}, surface::Surface};

#[derive(Clone, Copy)]
pub struct Limits {
    /// Branch cells, original root enclosures and shared subdivision use one ledger.
    pub refinement: shared::Limits,
    pub topology_visits: usize,
    pub branch_exact_work: u64,
    pub branch_uv_work: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { refinement: Default::default(), topology_visits: 100_000,
            branch_exact_work: 1_000_000, branch_uv_work: 100_000 }
    }
}
/// One source edge with its radius request, the authored fillet skin and the
/// two contacts that bound it on the adjacent faces of `shell`.
#[derive(Clone, Copy)]
pub struct EdgeContacts<'a> {
    pub source: &'a Model,
    pub shell: usize,
    pub request: EdgeRadius,
    pub skin: &'a Surface,
    pub contacts: [&'a Contact; 2],
}
fn refuse(s: &str) -> Error { Error::new("BREP_CONTACT_INTERVAL_UNPROVEN", s) }

/// Immutable ownership of the actual refinement and freshly reconstructed roots.
/// No material is removed; transition construction/G2/radius remain separate.
pub struct ContactInterval {
    split: shared::Split,
    middle_edge: usize,
    endpoints: [usize; 2],
    skin: Surface,
    contacts: [Contact; 2],
    shell: usize,
    request: EdgeRadius,
    key: String,
    tolerance_uv: f64,
    limits: Limits,
    branch: branch::Report,
    bands: [[f64; 2]; 2],
    bounds: [[[f64; 2]; 3]; 2],
    errors: [f64; 2],
    cells: usize,
}
impl ContactInterval {
    pub(crate) fn shell(&self) -> usize { self.shell }
    pub fn model(&self) -> &Model { self.split.model() }
    /// Original complete contact curves, in original support-face order.
    pub fn contacts(&self) -> &[Contact; 2] { &self.contacts }
    pub fn middle_edge(&self) -> usize { self.middle_edge }
    pub fn endpoints(&self) -> [usize; 2] { self.endpoints }
    pub fn endpoint_identities(&self) -> [TopoId; 2] {
        self.endpoints().map(|v| self.model().1.vertices[v])
    }
    pub fn root_parameters(&self) -> [[f64; 2]; 2] { self.bands }
    pub fn root_position_bounds(&self) -> [[[f64; 2]; 3]; 2] { self.bounds }
    pub fn root_error_upper(&self) -> [f64; 2] { self.errors }
    pub fn branch(&self) -> &branch::Report { &self.branch }
    pub fn partition(&self) -> &shared::Split { &self.split }
    pub fn cells(&self) -> usize { self.cells }
    /// Stored mutable reports and rounded root midpoints are never authorities.
    pub fn reverify(&self) -> Result<()> {
        let actual = between_contacts(
            EdgeContacts {
                source: self.split.source(),
                shell: self.shell,
                request: self.request,
                skin: &self.skin,
                contacts: [&self.contacts[0], &self.contacts[1]],
            },
            &self.key,
            self.tolerance_uv,
            self.limits,
        )?;
        if actual.model() != self.model() || actual.bands != self.bands
            || actual.bounds != self.bounds || actual.errors != self.errors
            || actual.endpoints() != self.endpoints() || actual.middle_edge() != self.middle_edge() {
            return Err(refuse("Saved contact interval differs from fresh original reconstruction"));
        }
        Ok(())
    }
}
/// Recompute ownership from literal source/contact geometry, then refine both
/// original uses once at the two clock roots. Representatives are authoring
/// proposals only; every original-world and saved lift is requalified by Split,
/// and the actual common vertices are bounded against the entire root images.
/// An exact domain endpoint keeps its original vertex; an interior root
/// creates a shared split vertex. At least one interior root is required.
pub fn between_contacts(
    edge: EdgeContacts<'_>,
    key: &str,
    tolerance_uv: f64,
    limits: Limits,
) -> Result<ContactInterval> {
    let EdgeContacts {
        source,
        shell,
        request,
        skin,
        contacts,
    } = edge;
    if !(1..=100_000).contains(&limits.refinement.max_cells)
        || !tolerance_uv.is_finite() || tolerance_uv <= 0. {
        return Err(refuse("Need bounded shared work and a positive UV tolerance"));
    }
    let branch = branch::inspect(
        source,
        shell,
        request,
        skin,
        contacts,
        branch::BranchBudget {
            max_visits: limits.topology_visits,
            max_cells: limits.refinement.max_cells,
            max_exact: limits.branch_exact_work,
            max_uv_work: limits.branch_uv_work,
        },
    )?;
    if branch.decision == branch::Decision::Unresolved {
        return Err(refuse("Fresh contact branch ownership remains unresolved"));
    }
    let bands = branch.common_source_clock
        .ok_or_else(|| refuse("Fresh contact branch has no common source-clock interval"))?;
    let original = &source.edges[request.edge].curve;
    let domain = original.domain();
    // Only a singleton outward enclosure can prove equality with the domain end.
    let source_ends = std::array::from_fn::<_, 2, _>(|i| bands[i] == [domain[i]; 2]);
    if bands[0][1] >= bands[1][0]
        || (0..2).any(|i| !source_ends[i]
            && !(domain[0] < bands[i][0] && bands[i][1] < domain[1]))
        || source_ends == [true; 2] {
        return Err(refuse("Need separated roots with at least one strictly interior root"));
    }
    let mut cells = branch.cells;
    let mut bounds = [[[0.; 2]; 3]; 2];
    for i in 0..2 {
        let cost = original.control_points.len() - original.degree;
        if cost > limits.refinement.max_cells.saturating_sub(cells) {
            return Err(refuse("Original root enclosure budget exhausted"));
        }
        cells += cost;
        let b = interval_eval::evaluate_interval(original, I::new(bands[i][0], bands[i][1])?)?;
        bounds[i] = std::array::from_fn(|k| [b[k].lo, b[k].hi]);
    }
    let parameters: Vec<_> = bands.iter().zip(source_ends)
        .filter(|(_, original)| !original)
        .map(|(&band, _)| {
            let parameter = super::root_representative(band, domain);
            if parameter < band[0] || parameter > band[1] {
                return Err(refuse("No representative inside original root band"));
            }
            Ok(parameter)
        }).collect::<Result<_>>()?;
    let remaining = shared::Limits { max_cells: limits.refinement.max_cells.saturating_sub(cells),
        ..limits.refinement };
    if remaining.max_cells == 0 { return Err(refuse("No work remains for shared refinement")); }
    let split = shared::split_with_uv_tolerance(source, request.edge, &parameters, key,
        tolerance_uv, remaining)?;
    cells += split.evidence().cells;
    if split.edges().len() != parameters.len() + 1 || split.vertices().len() != parameters.len() {
        return Err(refuse("Shared split lost contact root roles"));
    }
    let middle_edge = split.edges()[usize::from(!source_ends[0])];
    let endpoints = [
        if source_ends[0] { source.edges[request.edge].vertices[0] } else { split.vertices()[0] },
        if source_ends[1] { source.edges[request.edge].vertices[1] } else { *split.vertices().last().unwrap() },
    ];
    if split.model().edges[middle_edge].vertices != endpoints {
        return Err(refuse("Middle edge lost common root endpoint roles"));
    }
    let tolerance = source.1.local_tolerances_mm.get(&source.1.edges[request.edge])
        .copied().unwrap_or(source.tolerance_mm).min(source.tolerance_mm);
    let mut errors = [0.; 2];
    for i in 0..2 {
        let saved = split.model().vertices[endpoints[i]].point;
        let mut squared = I::point(0.);
        for k in 0..3 {
            let delta = I::point(saved[k]).sub(I::new(bounds[i][k][0], bounds[i][k][1])?)?;
            squared = squared.add(delta.mul(delta)?)?;
        }
        errors[i] = squared.hi.max(0.).sqrt().next_up();
        if !errors[i].is_finite() || errors[i] > tolerance {
            return Err(refuse("Saved shared vertex is not bounded to the entire original contact root"));
        }
    }
    Ok(ContactInterval { split, middle_edge, endpoints, skin: skin.clone(), contacts: contacts.map(Clone::clone),
        shell, request, key: key.into(), tolerance_uv, limits, branch, bands, bounds, errors, cells })
}
