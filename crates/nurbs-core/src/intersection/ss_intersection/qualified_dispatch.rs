//! Both paths issue independent original-source ownership. A failed exact
//! family attempt never grants topology to a marching/approximate candidate.
use super::*;
use std::sync::Arc;
mod closed_proposals;
mod isolated_contact;
mod periodic_plane;
mod mixed_branches;
pub use mixed_branches::{QualifiedOriginalStripArc, QualifiedSeparatedSsBranches};
pub use isolated_contact::{
    ExactIsolatedGraphContactSpec, IsolatedGraphContactSpec, QualifiedConvexGraphContact, QualifiedIsolatedGraphContact,
    discover_convex_graph_contact, qualify_convex_graph_contact,
    discover_isolated_graph_contact, qualify_exact_isolated_graph_contact,
    qualify_isolated_graph_contact,
};
pub use periodic_plane::{
    PeriodicPlaneSSKind, PeriodicSSBuildLimits, QualifiedPeriodicPlaneSS, qualify_periodic_plane_ss,
};

/// A line and a complete ellipse intersecting at two exact vertices.
#[derive(Clone, Debug)]
pub struct AxialConicSection {
    pub(crate) ends: [[num_rational::BigRational;4];2],
    pub(crate) crossings: [[num_rational::BigRational;4];2],
    pub(crate) coefficients: [num_rational::BigRational;6],
    pub(crate) native_map: [[num_rational::BigRational;2];4],
    pub(crate) axis: usize,
}
impl AxialConicSection {
    pub fn ends(&self)->&[[num_rational::BigRational;4];2]{&self.ends}
    pub fn crossings(&self)->&[[num_rational::BigRational;4];2]{&self.crossings}

    /// Both ellipse arcs run from the lower line crossing to the upper one.
    /// A projective pencil from the first crossing runs from its tangent to
    /// the secant through the other crossing, once on each side.
    pub fn ellipse_arc_station(&self, arc:usize,t:&num_rational::BigRational)
        ->crate::Result<[num_rational::BigRational;4]> {
        self.conic_station(self.ellipse_direction(arc,t)?)
    }

    fn ellipse_direction(&self, arc: usize, t: &num_rational::BigRational)
        -> crate::Result<[num_rational::BigRational; 2]> {
        use num_traits::{One,Zero};
        type R=num_rational::BigRational;
        crate::check(arc<2 && t>=&R::zero() && t<=&R::one(),"Invalid conic arc station")?;
        let unit=|k:usize| (&self.crossings[0][k]-&self.native_map[k][1])/&self.native_map[k][0];
        let x=unit(self.axis); let y=unit(1-self.axis);
        let [a,b,c,d,e,_]=&self.coefficients;
        let gx=a*&x+a*&x+b*&y+d;
        let gy=c*&y+c*&y+b*&x+e;
        let rest=R::one()-t;
        Ok([&gy*&rest,-gx*rest+if arc==0 {t.clone()}else{-t}])
    }

    /// Rational Bernstein hull on a closed subinterval of the projective pencil.
    pub fn ellipse_arc_bounds(&self, arc: usize, range: [num_rational::BigRational; 2])
        -> crate::Result<Option<[[num_rational::BigRational; 2]; 4]>> {
        use num_rational::BigRational as Q;
        use num_traits::{Signed, Zero};
        let [lo, hi] = range;
        crate::check(lo <= hi, "Reversed conic interval")?;
        let two = Q::from_integer(2.into());
        let mid = (&lo + &hi) / &two;
        let homogeneous = |t: &Q| -> crate::Result<[Q; 5]> {
            let [dx, dy] = self.ellipse_direction(arc, t)?;
            let [a,b,c,..] = &self.coefficients;
            let w = a*&dx*&dx + b*&dx*&dy + c*&dy*&dy;
            let uv = self.conic_station([dx,dy])?;
            Ok(std::array::from_fn(|k| if k == 4 { w.clone() } else { &uv[k]*&w }))
        };
        let first = homogeneous(&lo)?;
        let last = homogeneous(&hi)?;
        let middle = homogeneous(&mid)?;
        let pole: [Q; 5] = std::array::from_fn(|k| &two*&middle[k] - (&first[k]+&last[k])/&two);
        if pole[4].is_zero() || [pole[4].signum(),last[4].signum()].iter().any(|v| v != &first[4].signum()) {
            return Ok(None);
        }
        Ok(Some(std::array::from_fn(|k| {
            let mut values = [&first,&pole,&last].map(|p| &p[k]/&p[4]);
            values.sort();
            [values[0].clone(), values[2].clone()]
        })))
    }

    /// The axial component is split at both singular vertices. Every edge
    /// station returns matching UV coordinates on both original carriers.
    pub fn line_arc_station(&self,arc:usize,t:&num_rational::BigRational)
        ->crate::Result<[num_rational::BigRational;4]> {
        use num_traits::{One,Zero};
        type R=num_rational::BigRational;
        crate::check(arc<3 && t>=&R::zero() && t<=&R::one(),"Invalid axial arc station")?;
        let vertices=[&self.ends[0],&self.crossings[0],&self.crossings[1],&self.ends[1]];
        Ok(std::array::from_fn(|k| &vertices[arc][k]+(&vertices[arc+1][k]-&vertices[arc][k])*t))
    }

    /// Side of the axial factor and position relative to the ellipse.
    /// These two comparisons identify the four connected complement regions.
    pub fn region_at(&self, uv:[num_rational::BigRational;2])
        ->crate::Result<(std::cmp::Ordering,std::cmp::Ordering)> {
        use num_traits::{One,Zero};
        type R=num_rational::BigRational;
        let unit=|k:usize,v:&R| (v-&self.native_map[k][1])/&self.native_map[k][0];
        let x=unit(self.axis,&uv[self.axis]);let y=unit(1-self.axis,&uv[1-self.axis]);
        crate::check([&x,&y].into_iter().all(|v|v>=&R::zero() && v<=&R::one()),"Point outside common chart")?;
        let line=unit(self.axis,&self.ends[0][self.axis]);
        let [a,b,c,d,e,f]=&self.coefficients;
        let conic=(a*&x*&x+b*&x*&y+c*&y*&y+d*&x+e*&y+f)*a;
        Ok((x.cmp(&line),conic.cmp(&R::zero())))
    }

    /// Strict signs on a closed source UV rectangle, independently for the
    /// axial and elliptic factors. A missing sign leaves that factor unresolved.
    pub fn rectangle_signs(&self, rect: [[f64; 2]; 2])
        -> crate::Result<[Option<std::cmp::Ordering>; 2]> {
        use num_rational::BigRational as Q;
        use num_traits::{One, Zero};
        use std::cmp::Ordering::Equal;
        let unit = |k: usize, value: &Q| (value - &self.native_map[k][1]) / &self.native_map[k][0];
        let range = |k: usize| -> crate::Result<[Q; 2]> {
            let [lo, hi] = rect[k];
            crate::check(lo.is_finite() && hi.is_finite() && lo <= hi, "Invalid conic rectangle")?;
            let mut ends = [lo, hi].map(|v| unit(k, &Q::from_float(v).unwrap()));
            ends.sort();
            Ok(ends)
        };
        let x = range(self.axis)?;
        let y = range(1 - self.axis)?;
        if [&x, &y].into_iter().any(|r| r[0] < Q::zero() || r[1] > Q::one()) {
            return Ok([None, None]);
        }
        let line = unit(self.axis, &self.ends[0][self.axis]);
        let side = x[0].cmp(&line);
        let axial = (side != Equal && side == x[1].cmp(&line)).then_some(side);
        let [a,b,c,d,e,f] = &self.coefficients;
        let two = Q::from_integer(2.into());
        let mut ellipse = None;
        // Tensor Bernstein coefficients of the biquadratic on this cell.
        for (i,j) in [(0,0),(0,1),(1,1)] {
            let u = (&x[i] + &x[j]) / &two;
            for (k,l) in [(0,0),(0,1),(1,1)] {
                let v = (&y[k] + &y[l]) / &two;
                let coefficient = (a*&x[i]*&x[j] + b*&u*&v + c*&y[k]*&y[l]
                    + d*&u + e*&v + f)*a;
                let sign = coefficient.cmp(&Q::zero());
                if sign == Equal || ellipse.is_some_and(|old| old != sign) {
                    return Ok([axial, None]);
                }
                ellipse = Some(sign);
            }
        }
        Ok([axial, ellipse])
    }

    /// Exact sign of the opposing height minus the source height in the common graph projection.
    pub fn gap_sign(&self, uv:[num_rational::BigRational;2])->crate::Result<std::cmp::Ordering>{
        use std::cmp::Ordering::{Equal,Less};
        use num_traits::Signed;
        let (line,oval)=self.region_at(uv)?;
        Ok(if line==Equal || oval==Equal {Equal}
            else if (line==Less)^self.coefficients[0].is_negative(){oval.reverse()}else{oval})
    }

    /// The second intersection with the line through the first crossing.
    /// Direction is in normalized common-projection coordinates, with the
    /// axial-factor coordinate first. Opposite directions select the same point.
    pub fn conic_station(&self, direction:[num_rational::BigRational;2])
        ->crate::Result<[num_rational::BigRational;4]> {
        use num_traits::Zero;
        let [dx,dy]=direction;
        let [a,b,c,d,e,_]=&self.coefficients;
        let unit=|k:usize| (&self.crossings[0][k]-&self.native_map[k][1])/&self.native_map[k][0];
        let x=unit(self.axis); let y=unit(1-self.axis);
        let denom=a*&dx*&dx+b*&dx*&dy+c*&dy*&dy;
        crate::check(!denom.is_zero(),"Conic station requires a nonzero direction")?;
        let step=-((a*&x+a*&x+b*&y+d)*&dx+(c*&y+c*&y+b*&x+e)*&dy)/denom;
        let u=x+&step*dx; let v=y+step*dy;
        Ok(std::array::from_fn(|k| &self.native_map[k][1]+&self.native_map[k][0]*if k%2==self.axis{&u}else{&v}))
    }
}
pub fn discover_axial_conic_section(source:&FiberSources)
    ->crate::Result<Option<AxialConicSection>> {
    fiber_coverage::AffineGraphExclusion::new(source)?.axial_conic_section()
}

/// True certifies two locally transverse branches of the intersection through
/// this first-carrier UV point, by a stationary zero with indefinite Hessian.
pub fn certify_graph_crossing_node(source:&FiberSources, uv:[f64;2])->crate::Result<bool>{
    fiber_coverage::AffineGraphExclusion::new(source)?.crossing_node(uv)
}

/// Prove an open strip and all interior branches on opposite sides of a
/// root-free cut of the original parameter domain.
pub fn discover_separated_ss_branches(source: &FiberSources, limits: ClosedSSBuildLimits)
    -> crate::Result<Option<QualifiedSeparatedSsBranches>> {
    mixed_branches::attempt(source, limits)
}

/// Separate finite allowances for discovery, complete mixed coverage, transition
/// census and physical embedding. A failed stage publishes no partial owner.
#[derive(Clone, Copy, Debug)]
pub struct ClosedSSBuildLimits {
    pub max_charts: usize,
    /// At most this many additional complete-coverage attempts, each with the coverage allowance.
    pub max_repairs: usize,
    pub seed_steps: usize,
    pub max_seeds: usize,
    pub proposal_rectangles: usize,
    pub coverage: CoverageLimits,
    pub components: MixedComponentDiscoveryLimits,
    pub physical: ClosedFiberBranchLimits,
}

impl Default for ClosedSSBuildLimits {
    fn default() -> Self {
        Self {
            max_charts: 64,
            max_repairs: 4,
            seed_steps: 16,
            max_seeds: 4096,
            proposal_rectangles: 100000,
            coverage: Default::default(),
            components: Default::default(),
            physical: Default::default(),
        }
    }
}

/// Proof of root-set coverage in one native parameter box. Adjacent parts
/// share their closed boundaries. Physical connectivity is a separate proof.
#[derive(Debug)]
pub enum SsCoveragePart {
    Node { domain: [[f64; 2]; 4], neighborhood: Arc<QualifiedSsNodeNeighborhood> },
    Excluded([[f64; 2]; 4]),
    AxialSegment { domain: [[f64; 2]; 4], source: FiberSources, endpoints: [[num_rational::BigRational; 4]; 2] },
    /// Inside this box the full root set is the diameter line and circle
    /// clipped to both affine XY charts, with equal projected coordinates.
    DiameterSection {
        domain: [[f64; 2]; 4], source: FiberSources, plane: usize,
        ends: [[num_rational::BigRational; 4]; 2],
    },
    /// The complete projected zero set on this span is the diameter and its
    /// circle clipped to both footprints. Neither world carrier need be planar.
    CurvedDiameterSection {
        domain: [[f64;2];4], ideal: Arc<QualifiedOriginalSsIdeal>,
        ends: [[num_rational::BigRational;4];2], graph: RationalSsArcGraph,
    },
    Regular(QualifiedMixedFiberCoverage),
}

/// Discover singular neighborhoods from the original knot spans and cover
/// their full native products. Parts in adjacent spans share knot boundaries.
pub fn discover_stratified_ss_coverage(
    source: &FiberSources, limits: ClosedSSBuildLimits, max_span_products: usize,
) -> crate::Result<Vec<SsCoveragePart>> {
    let a = source.first();
    let b = source.second();
    let knots = [&a.knots_u, &a.knots_v, &b.knots_u, &b.knots_v];
    let degree = [a.degree_u, a.degree_v, b.degree_u, b.degree_v];
    let count = [a.control_points.len(), a.control_points[0].len(), b.control_points.len(), b.control_points[0].len()];
    let axes: [Vec<usize>; 4] = std::array::from_fn(|k|
        (degree[k]..count[k]).filter(|&i| knots[k][i] < knots[k][i+1]).collect());
    let products = axes.iter().try_fold(1usize, |n, spans| n.checked_mul(spans.len()));
    crate::check(products.is_some_and(|n| n > 0 && n <= max_span_products),
        "Original SS knot products exceed discovery allowance")?;
    let mut parts = Vec::new();
    for index in 0..products.unwrap() {
        let mut position = index;
        let spans = std::array::from_fn(|k| {
            let span = axes[k][position % axes[k].len()];
            position /= axes[k].len();
            span
        });
        let domain = std::array::from_fn(|k| [knots[k][spans[k]], knots[k][spans[k]+1]]);
        if exclude_shared_frame_graph_contact(source, domain).unwrap_or(false) {
            parts.push(SsCoveragePart::Excluded(domain));
            continue;
        }
        let ideal = qualify_original_ss_ideal(source, spans, Default::default())?;
        let basis = qualify_ss_groebner_basis(&ideal, Default::default())?;
        let reduced = qualify_ss_deflated_system(&basis, Default::default())?;
        let strata = qualify_ss_rank_strata(&reduced, Default::default())?;
        let centers = strata.rational_singular_points(Default::default())?
            .ok_or_else(|| crate::input("Singular SS centers remain unresolved on original span"))?;
        // On curved carriers a signed distance to a horizontal plane has
        // no intrinsic meaning. A common projected height difference does.
        if let [p,q]=centers.as_slice()
            && [a,b].iter().all(|s|s.control_points.iter().flatten().any(|v| v[2]!=s.control_points[0][0][2]))
            && ideal.height_gap_is_diameter_line_times_circle([0,1],[p,q],Default::default())?
            && let Some(graph)=strata.rational_arc_graph(Default::default())?
            && graph.edges.iter().filter(|(_,c)|c.len()==2).count()==3
            && graph.edges.iter().filter(|(_,c)|c.len()==3).count()==4
            && graph.edges.len()==7
            && graph.edges.iter().all(|(_,controls)|controls.iter().all(|h|
                h[4]>num_rational::BigRational::from_integer(0.into())
                && h[..4].iter().all(|v|v>=&num_rational::BigRational::from_integer(0.into()) && v<=&h[4]))) {
            parts.push(SsCoveragePart::CurvedDiameterSection{
                domain, ideal: Arc::new(ideal), ends:[p.clone(),q.clone()], graph,
            });
            continue;
        }
        let mut neighborhoods = Vec::with_capacity(centers.len());
        for center in centers {
            let node = qualify_ss_root_node(&reduced, center, Default::default())?;
            let radius = num_rational::BigRational::new(1.into(), 64.into());
            let neighborhood = node.qualify_neighborhood(radius, Default::default(), Default::default(), Default::default())?
                .ok_or_else(|| crate::input("Singular SS neighborhood remains unresolved"))?;
            neighborhoods.push(Arc::new(neighborhood));
        }
        parts.extend(cover_stratified_ss_box(source, domain, &neighborhoods, limits)?);
    }
    Ok(parts)
}

/// Use singular neighborhoods first, then discover and certify regular
/// fibers in each remaining slab. Each slab gets its own discovery limits.
pub fn cover_stratified_ss_box(
    source: &FiberSources, domain: [[f64; 2]; 4], nodes: &[Arc<QualifiedSsNodeNeighborhood>],
    limits: ClosedSSBuildLimits,
) -> crate::Result<Vec<SsCoveragePart>> {
    let natural = closed_proposals::natural_product(source);
    crate::check((0..4).all(|k| natural[k][0] <= domain[k][0] && domain[k][0] < domain[k][1]
        && domain[k][1] <= natural[k][1]), "Invalid stratified SS domain")?;
    crate::check((1..=fiber_coverage::MAX_MIXED_FIBERS).contains(&limits.max_charts)
        && limits.max_repairs <= 128 && nodes.len() <= limits.coverage.max_cells, "Invalid stratified census limits")?;
    let mut remaining = vec![domain];
    let mut parts = Vec::new();
    for node in nodes {
        let mut next = Vec::new();
        for cell in remaining {
            if let Some((owned, slabs)) = node.partition_native_box(source, cell)? {
                parts.push(SsCoveragePart::Node { domain: owned, neighborhood: Arc::clone(node) });
                next.extend(slabs);
            } else {
                next.push(cell);
            }
            crate::check(next.len() + parts.len() <= limits.coverage.max_cells,
                "Stratified SS partition exceeds cell allowance")?;
        }
        remaining = next;
    }
    let affine = fiber_coverage::AffineGraphExclusion::new(source).ok();
    for slab in remaining {
        if exclude_shared_frame_graph_contact(source, slab).unwrap_or(false) {
            parts.push(SsCoveragePart::Excluded(slab));
            continue;
        }
        if let Some(graph) = &affine {
            if let Some(endpoints) = graph.axial_segment(slab)? {
                parts.push(SsCoveragePart::AxialSegment { domain: slab, source: source.clone(), endpoints });
                continue;
            }
        }
        match discover_regular_coverage(source, slab, Some(slab), limits, false) {
            Ok((coverage, _, _, _)) => parts.push(SsCoveragePart::Regular(coverage)),
            Err(error) => {
                let [first, second] = nodes else { return Err(error); };
                let ideal = first.node().source().original().original();
                let ends = [first.node().center(), second.node().center()];
                let surfaces = [source.first(), source.second()];
                let plane = (0..2).find(|&i| {
                    let s = surfaces[i];
                    let z = s.control_points[0][0][2];
                    s.control_points.iter().flatten().all(|p| p[2] == z)
                });
                let Some(plane) = plane else { return Err(error); };
                if surfaces.iter().any(|s| s.control_points.len() != s.degree_u + 1
                    || s.control_points[0].len() != s.degree_v + 1
                    || crate::surface_injectivity::exact_affine_xy::frame_on(s, [0,1]).is_err()) {
                    return Err(error);
                }
                let height = num_rational::BigRational::from_float(surfaces[plane].control_points[0][0][2]).unwrap();
                if !ideal.height_is_diameter_line_times_circle(1-plane, [0,1], &height, ends, Default::default())? {
                    return Err(error);
                }
                parts.push(SsCoveragePart::DiameterSection {
                    domain: slab, source: source.clone(), plane, ends: ends.map(Clone::clone),
                });
            }
        }
    }
    Ok(parts)
}

/// Construct embedded closed intersections directly from the original carriers.
/// Different charts may use different free coordinates; no global parameter,
/// fitted pcurve or polynomial/rational representation of the branch is needed.
/// This certifies the natural surface product, not arbitrary face trims or a
/// retained Boolean region. Singular roots and product-boundary contact refuse.
pub fn construct_qualified_closed_ss_branches(
    source: &FiberSources,
    limits: ClosedSSBuildLimits,
) -> crate::Result<QualifiedClosedFiberBranches> {
    construct_closed_branches(source, None, limits, false)
}

/// Prove every closed component in a specified native UV product. A root
/// touching its boundary refuses. Roots outside the product are out of scope.
pub fn construct_qualified_closed_ss_branches_in_box(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    limits: ClosedSSBuildLimits,
) -> crate::Result<QualifiedClosedFiberBranches> {
    construct_closed_branches(source, Some(domain), limits, false)
}

fn construct_closed_branches(
    source: &FiberSources,
    domain: Option<[[f64; 2]; 4]>,
    limits: ClosedSSBuildLimits,
    stagger_second: bool,
) -> crate::Result<QualifiedClosedFiberBranches> {
    let components = discover_regular_components(source, domain, limits, stagger_second)?;
    if domain.is_some() {
        fiber_coverage::assemble_closed_fiber_branches_in_box(Arc::new(components), limits.physical)
    } else {
        assemble_closed_fiber_branches(Arc::new(components), limits.physical)
    }
}

/// Complete connected components of the original parameter root set, including
/// components that reach a boundary of the native surface product.
pub fn discover_regular_ss_components(
    source: &FiberSources, limits: ClosedSSBuildLimits,
) -> crate::Result<DiscoveredMixedFiberComponents> {
    discover_regular_components(source, None, limits, false)
}

fn discover_regular_components(
    source: &FiberSources, domain: Option<[[f64; 2]; 4]>, limits: ClosedSSBuildLimits,
    stagger_second: bool,
) -> crate::Result<DiscoveredMixedFiberComponents> {
    crate::check(
        (1..=fiber_coverage::MAX_MIXED_FIBERS).contains(&limits.max_charts) && limits.max_repairs <= 128,
        "Need bounded closed proposal chart count",
    )?;
    for s in [source.first(), source.second()] {
        crate::check(
            s.control_points.iter().flatten().all(|p| p.len() == 3),
            "Closed physical branches require spatial carriers",
        )?;
    }
    let conditioned = FiberSources::with_exact_graph_shear(source.first(), source.second()).ok();
    let source = conditioned.as_ref().unwrap_or(source);
    let natural = closed_proposals::natural_product(source);
    let window = domain.unwrap_or(natural);
    crate::check((0..4).all(|axis| {
        let [lo, hi] = window[axis];
        lo.is_finite() && hi.is_finite()
            && natural[axis][0] <= lo && lo < hi && hi <= natural[axis][1]
    }), "Invalid closed intersection proposal domain")?;
    // Periodic traces currently rely on the overlap produced by the
    // natural-coordinate proposal scale. The census remains windowed.
    let proposal_domain = if [source.first(), source.second()]
        .into_iter()
        .any(|surface| surface.periodic_u || surface.periodic_v)
    {
        natural
    } else {
        window
    };
    let (coverage, mut charts, mut used, round) = discover_regular_coverage(source, proposal_domain, domain, limits, stagger_second)?;
    let connection = connect_mixed_fiber_cover_automatic(&coverage, limits.components)?;
    let reason = connection.reason();
    let rectangles = connection.rectangles();
    let searches = connection.searches().len();
    let unresolved = connection.unresolved_pair().map(|pair| {
        let details = connection.searches().iter().rev().find(|search| search.charts == pair)
            .map(|search| {
                let attempt = search.attempts.last().map_or("no bridge attempt", |a| a.reason.as_str());
                format!("{}; {attempt}", search.reason)
            }).unwrap_or_else(|| "pair search unavailable".into());
        let [first, second] = pair.map(|id| {
            let chart = &coverage.fibers()[id];
            (chart.free_axis(), chart.domain())
        });
        format!(", charts {pair:?} {first:?} {second:?}: {details}")
    }).unwrap_or_default();
    let mut components = connection.into_components().ok_or_else(|| crate::input(&format!(
        "Closed intersection transition census remains unproved: {reason}, {searches} pair searches, {rectangles} rectangles{unresolved}",
    )))?;
    // A point bridge proves connectivity but has no open clock interval for
    // an oriented traversal. An original chart centered there may overlap
    // both sides. Rebuild coverage and connectivity before adopting it.
    if !components.proof().point_connections().is_empty()
        && charts.len() < limits.max_charts && round < limits.max_repairs
    {
        let mut extra = Vec::new();
        for connection in components.proof().point_connections() {
            if used == limits.proposal_rectangles || charts.len() + extra.len() == limits.max_charts {
                break;
            }
            let point = connection.point();
            let Some(image) = point.report().root_image else { continue };
            let free = point.free_axis().index();
            let cell = std::array::from_fn(|axis| {
                if axis == free { point.domain()[axis] }
                else { image[axis - usize::from(axis > free)] }
            });
            let (new, work) = closed_proposals::repair(
                source, proposal_domain, cell, limits.proposal_rectangles - used,
                limits.max_charts - charts.len() - extra.len(),
            )?;
            used += work;
            extra.extend(restrict_closed_charts(source, new, domain, &mut used, limits.proposal_rectangles)?);
        }
        if !extra.is_empty() {
            charts.extend(extra);
            let rebuilt = if let Some(domain) = domain {
                fiber_coverage::cover_graph_fiber_box(&charts, domain, limits.coverage)?
            } else {
                cover_graph_fiber_surfaces(&charts, limits.coverage)?
            };
            if let Some(rebuilt) = rebuilt.and_then(|attempt| attempt.into_coverage()) {
                if let Some(candidate) = connect_mixed_fiber_cover_automatic(&rebuilt, limits.components)?
                    .into_components()
                {
                    if candidate.proof().components().len() == components.proof().components().len() {
                        components = candidate;
                    }
                }
            }
        }
    }
    Ok(components)
}
fn discover_regular_coverage(
    source: &FiberSources, proposal_domain: [[f64; 2]; 4], domain: Option<[[f64; 2]; 4]>,
    limits: ClosedSSBuildLimits,
    stagger_second: bool,
) -> crate::Result<(QualifiedMixedFiberCoverage, Vec<QualifiedFiber>, usize, usize)> {
    let natural = closed_proposals::natural_product(source);
    let (mut charts, mut used) = closed_proposals::construct(source, proposal_domain, limits, stagger_second)?;
    charts = restrict_closed_charts(
        source,
        charts,
        domain,
        &mut used,
        limits.proposal_rectangles,
    )?;
    closed_proposals::prune(&mut charts, 0);
    let mut round = 0;
    let mut unchanged_report = None;
    let mut station_index = 1usize;
    let coverage = loop {
        let report = if let Some(report) = unchanged_report.take() {
            report
        } else {
            let attempted = if let Some(domain) = domain {
                match fiber_coverage::cover_graph_fiber_box(&charts, domain, limits.coverage)? {
                    Some(reduced) => reduced,
                    None => cover_mixed_fiber_box(&charts, domain, limits.coverage)?,
                }
            } else {
                match cover_graph_fiber_surfaces(&charts, limits.coverage)? {
                    Some(reduced) => reduced,
                    None => cover_mixed_fiber_surfaces(&charts, limits.coverage)?,
                }
            };
            let report = attempted.report().clone();
            if let Some(coverage) = attempted.into_coverage() {
                break coverage;
            }
            report
        };
        let diagnostic = format!(
            "Closed intersection mixed root coverage remains unproved: {} charts, {:?}; proposal work {used}/{}, repair round {round}/{}",
            charts.len(),
            report,
            limits.proposal_rectangles,
            limits.max_repairs
        );
        if round == limits.max_repairs
            || charts.len() == limits.max_charts
            || used == limits.proposal_rectangles
        {
            return Err(crate::input(&diagnostic));
        }
        let Some(cell) = report.unresolved_box else {
            return Err(crate::input(&diagnostic));
        };
        // Visit distinct interior stations if the midpoint proposal was pruned.
        // Only a fresh source certificate and the complete census can admit it.
        let station = (station_index.reverse_bits() as f64) * 2f64.powi(-(usize::BITS as i32));
        let (extra, work) = closed_proposals::repair_from_station(
            source,
            proposal_domain,
            cell,
            limits.proposal_rectangles - used,
            limits.max_charts - charts.len(),
            station,
        )?;
        used += work;
        let extra =
            restrict_closed_charts(source, extra, domain, &mut used, limits.proposal_rectangles)?;
        if extra.is_empty() {
            // Measure separation in normalized parameter coordinates so affine
            // reparameterization does not change the nearest-chart ranking.
            let nearest = charts.iter().enumerate().map(|(index, fiber)| {
                let bounds = fiber.domain();
                let gap = (0..4).map(|k| {
                    let distance = (cell[k][0] - bounds[k][1])
                        .max(bounds[k][0] - cell[k][1]).max(0.);
                    distance / (natural[k][1] - natural[k][0])
                }).fold(0., f64::max);
                (index, gap, bounds)
            }).min_by(|a, b| a.1.total_cmp(&b.1));
            return Err(crate::input(&format!(
                "{diagnostic}; no repair chart after {work} additional rectangles; nearest (index, normalized gap, bounds): {nearest:?}"
            )));
        }
        let original = charts.len();
        charts.extend(extra);
        let surviving = closed_proposals::prune(&mut charts, original);
        let unchanged = surviving == original && charts.len() == original;
        // Compaction only removes charts after proving coverage by surviving
        // charts. Their finite UV bounds therefore stay inside the window.
        if charts.len() >= limits.max_charts.saturating_sub(8).max(1) {
            closed_proposals::compact(&mut charts, &mut used, limits.proposal_rectangles)?;
        }
        if unchanged && charts.len() == original {
            // The next coverage attempt has exactly the same inputs.
            unchanged_report = Some(report);
            station_index = station_index.saturating_add(1);
        } else {
            station_index = 1;
        }
        round += 1;
    };
    Ok((coverage, charts, used, round))
}

fn restrict_closed_charts(
    source: &FiberSources,
    charts: Vec<QualifiedFiber>,
    domain: Option<[[f64; 2]; 4]>,
    used: &mut usize,
    budget: usize,
) -> crate::Result<Vec<QualifiedFiber>> {
    if let Some(domain) = domain {
        let mut restricted = Vec::new();
        for chart in charts {
            let overlap = std::array::from_fn(|axis| {
                let range = chart.domain()[axis];
                [range[0].max(domain[axis][0]), range[1].min(domain[axis][1])]
            });
            if overlap.iter().any(|bounds| bounds[0] >= bounds[1]) {
                continue;
            }
            if overlap == chart.domain() {
                restricted.push(chart);
                continue;
            }
            let remaining = budget.saturating_sub(*used);
            if remaining == 0 {
                return Err(crate::input(
                    "Closed chart restriction exhausted proposal work",
                ));
            }
            // Contract dependent coordinates within the clipped
            // domain while retaining the complete clipped free interval.
            let certified = source.certify_contracted(
                overlap, chart.free_axis(), remaining.min(100000),
            )?;
            *used += certified.rectangles();
            if let Some(chart) = certified.into_fiber() {
                restricted.push(chart);
            }
        }
        Ok(restricted)
    } else {
        Ok(charts)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct QualifiedSSBuildLimits {
    pub periodic: PeriodicSSBuildLimits,
    /// Independent closed-chart discovery, complete census and physical proof.
    pub closed: ClosedSSBuildLimits,
    /// Independent bounded exact-identity attempt, including its refusals.
    pub quadratic: QuadraticGraphSSLimits,
    pub discovery: FiberDiscoveryLimits,
    pub components: DiscoveredComponentLimits,
    pub physical: PhysicalFiberBranchLimits,
}
#[derive(Clone, Debug)]
pub struct QualifiedRuledSections {
    source: FiberSources,
    sections: Vec<Vec<PairedRuledSection>>,
    max_cells: usize,
}
pub fn qualify_ruled_sections(source: &FiberSources, max_cells: usize) -> crate::Result<Option<QualifiedRuledSections>> {
    Ok(complete_ruled_bisector_sections([source.first(),source.second()], max_cells)?
        .map(|sections| QualifiedRuledSections { source: source.clone(), sections, max_cells }))
}
impl QualifiedRuledSections {
    pub fn sections(&self) -> &[Vec<PairedRuledSection>] { &self.sections }
    pub fn source(&self) -> &FiberSources { &self.source }
    pub fn reverify(&self) -> crate::Result<()> {
        let sections = complete_ruled_bisector_sections(
            [self.source.first(), self.source.second()], self.max_cells,
        )?;
        crate::check(sections.as_ref() == Some(&self.sections), "Ruled SS coverage recheck failed")
    }
}
#[derive(Clone, Debug)]
pub enum QualifiedSurfaceIntersection {
    RuledSections(QualifiedRuledSections),
    PeriodicPlaneSection(QualifiedPeriodicPlaneSS),
    ClosedOrDegenerateGraph(QualifiedQuadraticGraphSS),
    RegularOpenArcs(QualifiedPhysicalFiberBranches),
    RegularClosedLoops(QualifiedClosedFiberBranches),
    SeparatedOpenAndClosed(QualifiedSeparatedSsBranches),
    IsolatedGraphContact(QualifiedIsolatedGraphContact),
    ConvexGraphContact(QualifiedConvexGraphContact),
}
impl QualifiedSurfaceIntersection {
    pub fn reverify(&self) -> crate::Result<()> {
        match self {
            Self::RuledSections(o) => o.reverify(),
            Self::PeriodicPlaneSection(o) => o.reverify(),
            Self::ClosedOrDegenerateGraph(o) => o.reverify(),
            Self::RegularOpenArcs(o) => o.reverify(),
            Self::RegularClosedLoops(o) => o.reverify(),
            Self::SeparatedOpenAndClosed(o) => o.reverify(),
            Self::IsolatedGraphContact(o) => o.reverify(),
            Self::ConvexGraphContact(o) => o.reverify(),
        }
    }
    pub fn covers_entire_surfaces(&self) -> bool {
        match self {
            Self::RuledSections(_) | Self::SeparatedOpenAndClosed(_) => true,
            Self::PeriodicPlaneSection(o) => o.covers_entire_surfaces(),
            Self::ClosedOrDegenerateGraph(o) => o.covers_entire_surfaces(),
            Self::RegularOpenArcs(o) => o.covers_entire_surfaces(),
            Self::RegularClosedLoops(o) => o.owner().proof().coverage().covers_entire_surfaces(),
            Self::IsolatedGraphContact(o) => o.covers_entire_surfaces(),
            Self::ConvexGraphContact(_) => true,
        }
    }
}
pub fn construct_qualified_ss_branches(
    source: &FiberSources,
    limits: QualifiedSSBuildLimits,
) -> crate::Result<QualifiedSurfaceIntersection> {
    // Validate scalar work controls even if another path succeeds first.
    crate::check(
        (1..=4096).contains(&limits.quadratic.max_operations),
        "Invalid exact graph attempt allowance",
    )?;
    let contact = discover_isolated_graph_contact(source)?;
    // A proved even-power gap of degree >2 between identical affine XY
    // graphs excludes a pair of quadratic height graphs. Select that exact
    // family directly; no quadratic attempt has exhausted a work allowance.
    if contact
        .as_ref()
        .is_some_and(|o| o.exact_specification().powers.iter().any(|p| *p > 2))
    {
        return Ok(QualifiedSurfaceIntersection::IsolatedGraphContact(
            contact.unwrap(),
        ));
    }
    match qualify_quadratic_graph_ss(source, limits.quadratic) {
        Ok(owner) => return Ok(QualifiedSurfaceIntersection::ClosedOrDegenerateGraph(owner)),
        Err(error) if error.code == crate::RESOURCE_LIMIT => return Err(error),
        Err(_) => {}
    }
    if let Some(owner) = periodic_plane::attempt(source, limits.periodic)? {
        return Ok(QualifiedSurfaceIntersection::PeriodicPlaneSection(owner));
    }
    let surfaces = [source.first(), source.second()];
    if surfaces.iter().all(|s| s.periodic_u != s.periodic_v) {
        let max_cells = limits.periodic.max_cells.min(limits.periodic.max_pairs);
        if let Some(owner) = qualify_ruled_sections(source, max_cells)? {
            return Ok(QualifiedSurfaceIntersection::RuledSections(owner));
        }
    }
    if let Some(contact) = contact {
        return Ok(QualifiedSurfaceIntersection::IsolatedGraphContact(contact));
    }
    if let Some(contact) = discover_convex_graph_contact(source, 256)? {
        return Ok(QualifiedSurfaceIntersection::ConvexGraphContact(contact));
    }
    // A regular open atlas may refuse because a component has no boundary.
    // Its explicit resource error remains final; no larger fallback masks it.
    match construct_regular_open(source, limits) {
        Ok(owner) => return Ok(QualifiedSurfaceIntersection::RegularOpenArcs(owner)),
        Err(error) if error.code == crate::RESOURCE_LIMIT => return Err(error),
        Err(_) => {}
    }
    match construct_qualified_closed_ss_branches(source, limits.closed) {
        Ok(owner) => Ok(QualifiedSurfaceIntersection::RegularClosedLoops(owner)),
        Err(error) if error.code == crate::RESOURCE_LIMIT => Err(error),
        Err(error) => match mixed_branches::attempt(source, limits.closed)? {
            Some(owner) => Ok(QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner)),
            None => Err(error),
        },
    }
}
fn construct_regular_open(
    source: &FiberSources,
    limits: QualifiedSSBuildLimits,
) -> crate::Result<QualifiedPhysicalFiberBranches> {
    // Unsupported exact identities may use a separately bounded fresh proof.
    // Exhaustion was returned above, never masked by a larger fallback budget.
    // Only COMPLETE original-root coverage and physical embedding may succeed.
    let atlas = discover_fiber_surfaces(source, limits.discovery)?
        .into_atlas()
        .ok_or_else(|| {
            crate::input("No complete original-root atlas for this unsupported exact graph family")
        })?;
    let components = connect_discovered_fiber_atlas(Arc::new(atlas), limits.components)?
        .into_components()
        .ok_or_else(|| crate::input("Original root component census remains unproved"))?;
    assemble_physical_fiber_branches(Arc::new(components), limits.physical)
}
