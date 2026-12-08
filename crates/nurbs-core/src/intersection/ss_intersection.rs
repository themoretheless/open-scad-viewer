//! Bounded surface/surface candidates with explicit qualified coverage scopes.
//!
//! Original-control hull separation, literal parameter identity and checked
//! rectilinear reductions carry explicit coverage proofs. Other reductions and
//! continuation return candidates, not a missed-branch or topology certificate.
//! Owned branch/trim graph authority remains a separate unproved obligation.
//! Uniform original-source Krawczyk fibers qualify local parameter graphs;
//! they do not themselves authorize complete surface/surface coverage.
use crate::numerics::guards::{Budget, require_finite_point};
use crate::intersection::{
    ContactClass, MAX_BOXES, MAX_SPANS, UnresolvedReason, admit_surface, coedge_trim, context,
    cross3, distance, dot3, enclosure_of, homogeneous_grid, next_down, next_up,
    norm3, point3, split_homogeneous, surface_spans,
};
use crate::{Result, check, surface::Surface};
use cad_predicates::ToleranceContext;
#[path = "ss_intersection/planar.rs"]
mod planar;
#[path = "ss_intersection/samples.rs"]
mod samples;
pub use planar::{ExactBranch, ExactEndpointLocation, OverlapRegion};
use planar::{PlanarIntersection, plane_plane_line, surface_plane_iso_components};
#[path = "ss_intersection/unresolved.rs"]
mod unresolved;
pub use samples::ContinuationSample;
pub use unresolved::{UnresolvedClassification, UnresolvedSurfaceIntersection};
#[path = "ss_intersection/continuation.rs"]
mod continuation;
use continuation::continue_branch;
pub use continuation::{ContinuedBranch, EndpointLocation};
#[path = "ss_intersection/arbitration.rs"]
mod arbitration;
pub use arbitration::{
    CertifiedSsiInterval, NearDegenerateSsiArbitration, NearDegenerateSsiLimits,
    arbitrate_near_degenerate_branches, arbitrate_near_degenerate_branches_with_limits,
};
#[path = "ss_intersection/branches.rs"]
mod branches;
pub use branches::Summary as SurfaceIntersectionSummary;
#[path = "ss_intersection/junctions.rs"]
mod junctions;
#[path = "ss_intersection/serialization.rs"]
#[cfg(feature = "codec")]
mod serialization;
#[cfg(feature = "codec")]
pub use serialization::{intersect_surface_surface, ss_resource_probe, verify_ss_coverage};
#[path = "ss_intersection/report.rs"]
mod report;
use report::mark_junctions;
pub use report::{
    CoverageProof, SurfaceSurfaceComponent, SurfaceSurfaceIntersection, TangencyBranch,
};

mod fiber;
mod fiber_coverage;
mod rectilinear;
pub use fiber::{
    FiberAxis, FiberContraction, FiberLimits, FiberOperator, FiberReport, FiberResult,
    FiberSources, FiberStatus, QualifiedFiber, QualifiedQuotientCoverage, QualifiedQuotientFiber,
    QuotientCoverageKind, QuotientCoverageNode, QuotientCoverageResult, QuotientDiscoveryLimits,
    QuotientDiscoveryReport, QuotientDiscoveryResult, QuotientFiberResult,
    cover_quotient_fiber_box, cover_quotient_fiber_surfaces, discover_quotient_fiber_surfaces,
};
pub use fiber_coverage::{
    exclude_shared_frame_graph_contact, shared_frame_graph_contact_corners,
    ClosedFiberBranchLimits, ClosedFiberCycleLimits, ClosedFiberRootPort, ClosedFiberTraceLimits,
    ClosedFiberTraceSegment, CoverageLimits, DiscoveredFiberTransition,
    DiscoveredMixedFiberComponents, FiberAtlasCoverageResult, FiberBridgeSpec,
    FiberComponentsResult, FiberCoverageKind, FiberCoverageNode, FiberCoverageReport,
    FiberCoverageResult, FiberCoverageStatus, FiberPointConnection, FiberSeparation,
    FiberTraceBuild, FiberTraceBuildLimits, FiberTransitionDiscoveryLimits,
    FiberTransitionDiscoveryResult, FiberTransitionResult, FiberWorldTraceLimits,
    FiberWorldTraceResult, MixedComponentDiscoveryLimits, MixedComponentDiscoveryResult,
    MixedCoverageKind, MixedCoverageNode, MixedFiberCoverageResult, MixedTransitionSearch,
    OrderedClosedFiberArc, OrderedClosedFiberCycle, OriginalClosedFiberBranch,
    OriginalClosedFiberTrim, QualifiedClosedFiberBranches, QualifiedClosedFiberTrace,
    QualifiedFiberAtlasCoverage, QualifiedFiberComponents, QualifiedFiberCoverage,
    QualifiedFiberTraceAtlas, QualifiedFiberTransition, QualifiedFiberWorldTrace,
    QualifiedMixedFiberCoverage, TransitionAttempt, TransitionOrientation,
    assemble_closed_fiber_branches, connect_mixed_fiber_cover, connect_mixed_fiber_cover_automatic,
    construct_closed_fiber_trace, construct_fiber_trace, cover_fiber_atlas_box,
    cover_fiber_atlas_surfaces, cover_fiber_box, cover_fiber_surfaces, cover_graph_fiber_surfaces,
    cover_mixed_fiber_box, cover_mixed_fiber_surfaces, discover_fiber_transition,
    order_closed_fiber_cycle, qualify_fiber_trace_atlas, qualify_fiber_transition,
    qualify_fiber_world_trace,
};
pub(crate) use rectilinear::rectangle_chart;
pub use rectilinear::rectangular_trace_proposal;

const TRANSVERSE_SINE: f64 = 1e-8;
const MAX_CONTINUATION: usize = 512;
const MAX_BRANCHES: usize = 256;

/// Homogeneous control hull of one subdivided surface rectangle together with
/// its outward dehomogenized ranges and hull diagonal. The hull is computed
/// once per grid and inherited by the two children that do not split it, so
/// the SS subdivision loop does not re-derive it on every visit.
/// One subdivided surface rectangle's homogeneous control grid, stored flat
/// row-major together with its outward dehomogenized hull bounds and diagonal.
/// The flat layout makes both axis splits a pair of contiguous writes and lets
/// the hull be inherited by the children that do not split this operand.
struct SsiGrid {
    points: Vec<[f64; 4]>,
    rows: usize,
    cols: usize,
    lo: [f64; 3],
    hi: [f64; 3],
    diagonal: f64,
}
impl SsiGrid {
    fn new(points: Vec<[f64; 4]>, rows: usize, cols: usize) -> Self {
        debug_assert_eq!(points.len(), rows * cols);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &points {
            for axis in 0..3 {
                let x = p[axis] / p[3];
                lo[axis] = lo[axis].min(next_down(x));
                hi[axis] = hi[axis].max(next_up(x));
            }
        }
        let diagonal = next_up(
            (0..3)
                .map(|axis| {
                    let w = hi[axis] - lo[axis];
                    w * w
                })
                .sum::<f64>()
                .sqrt(),
        );
        Self {
            points,
            rows,
            cols,
            lo,
            hi,
            diagonal,
        }
    }
    fn from_surface(surface: &Surface) -> Self {
        let rows = surface.control_points.len();
        let cols = surface.control_points[0].len();
        let mut points = Vec::with_capacity(rows * cols);
        for (row, weights) in surface.control_points.iter().zip(&surface.weights) {
            for (p, w) in row.iter().zip(weights) {
                points.push([p[0] * w, p[1] * w, p[2] * w, *w]);
            }
        }
        Self::new(points, rows, cols)
    }
    fn split_u(&self) -> (SsiGrid, SsiGrid) {
        let mut left = Vec::with_capacity(self.rows * self.cols);
        let mut right = Vec::with_capacity(self.rows * self.cols);
        for row in 0..self.rows {
            let start = row * self.cols;
            let (l, r) = split_homogeneous(&self.points[start..start + self.cols]);
            left.extend_from_slice(&l);
            right.extend_from_slice(&r);
        }
        (
            SsiGrid::new(left, self.rows, self.cols),
            SsiGrid::new(right, self.rows, self.cols),
        )
    }
    fn split_v(&self) -> (SsiGrid, SsiGrid) {
        let mut left = vec![[0.; 4]; self.rows * self.cols];
        let mut right = vec![[0.; 4]; self.rows * self.cols];
        let mut column = [[0.; 4]; 27];
        for col in 0..self.cols {
            for row in 0..self.rows {
                column[row] = self.points[row * self.cols + col];
            }
            let (l, r) = split_homogeneous(&column[..self.rows]);
            for row in 0..self.rows {
                left[row * self.cols + col] = l[row];
                right[row * self.cols + col] = r[row];
            }
        }
        (
            SsiGrid::new(left, self.rows, self.cols),
            SsiGrid::new(right, self.rows, self.cols),
        )
    }
}
fn hulls_excluded(a: &SsiGrid, b: &SsiGrid) -> bool {
    (0..3).any(|axis| a.hi[axis] < b.lo[axis] || b.hi[axis] < a.lo[axis])
}

type PlaneCarrier = ([f64; 3], f64, [f64; 3], [f64; 3]);
type SeedRefinement = ([f64; 2], [f64; 2], [f64; 3], ContactClass);
type SurfaceCellPending = (
    [f64; 4],
    [f64; 4],
    Option<std::sync::Arc<SsiGrid>>,
    Option<std::sync::Arc<SsiGrid>>,
    usize,
);

fn affine_plane(surface: &Surface) -> Result<Option<PlaneCarrier>> {
    // Any positive-weight coplanar chart is an affine plane carrier, not only deg 1×1.
    let o = point3(&surface.control_points[0][0])?;
    let mut u_dir = None;
    let mut v_dir = None;
    for row in &surface.control_points {
        for corner in row {
            let p = point3(corner)?;
            let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
            if norm3(d) <= 1e-15 {
                continue;
            }
            if u_dir.is_none() {
                u_dir = Some(d);
                continue;
            }
            let u = u_dir.unwrap();
            let c = cross3(u, d);
            if norm3(c) > 1e-12 {
                v_dir = Some(d);
                break;
            }
        }
        if v_dir.is_some() {
            break;
        }
    }
    let (Some(u_dir), Some(v_dir)) = (u_dir, v_dir) else {
        return Ok(None);
    };
    let n = cross3(u_dir, v_dir);
    let nn = norm3(n);
    if !nn.is_finite() || nn <= 0. {
        return Ok(None);
    }
    let normal = n.map(|x| x / nn);
    let offset = dot3(normal, o);
    for row in &surface.control_points {
        for corner in row {
            let p = point3(corner)?;
            if (dot3(normal, p) - offset).abs() > 1e-9 {
                return Ok(None);
            }
        }
    }
    Ok(Some((normal, offset, u_dir, v_dir)))
}

fn invert_uv(
    origin: [f64; 3],
    u_dir: [f64; 3],
    v_dir: [f64; 3],
    domain: [[f64; 2]; 2],
    point: [f64; 3],
) -> Result<[f64; 2]> {
    let d = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    let guu = dot3(u_dir, u_dir);
    let guv = dot3(u_dir, v_dir);
    let gvv = dot3(v_dir, v_dir);
    let det = guu * gvv - guv * guv;
    check(det.abs() > 0., "Degenerate planar frame")?;
    let ru = dot3(d, u_dir);
    let rv = dot3(d, v_dir);
    let su = (gvv * ru - guv * rv) / det;
    let sv = (-guv * ru + guu * rv) / det;
    Ok([
        domain[0][0] + su * (domain[0][1] - domain[0][0]),
        domain[1][0] + sv * (domain[1][1] - domain[1][0]),
    ])
}

fn surface_domain(surface: &Surface) -> [[f64; 2]; 2] {
    [
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.knots_u.len() - surface.degree_u - 1],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.knots_v.len() - surface.degree_v - 1],
        ],
    ]
}

fn ss_contact(
    first: &Surface,
    second: &Surface,
    uv: [f64; 2],
    st: [f64; 2],
    floor: f64,
) -> Result<ContactClass> {
    // A small normal cross product proves neither odd nor even material
    // behavior. Without signed side intervals this remains higher-order and
    // is reported unresolved by the terminal-cell admission below.
    Ok(
        crate::intersection::surface_contact_class::classify_surface_contact(
            first,
            uv,
            second,
            st,
            floor,
            TRANSVERSE_SINE,
            None,
        )?
        .class,
    )
}

fn refine_seed(
    first: &Surface,
    second: &Surface,
    uv: [f64; 2],
    st: [f64; 2],
    uv_box: [f64; 4],
    st_box: [f64; 4],
    floor: f64,
) -> Result<Option<SeedRefinement>> {
    let (mut u, mut v, mut s, mut t) = (uv[0], uv[1], st[0], st[1]);
    // Unified guard backing the fixed 16-step Newton polish (item 1065).
    let mut guard = Budget::with_iterations(16)?.guard("ssi_seed_newton");
    for _ in 0..16 {
        guard.tick()?;
        let ja = first.evaluate(u, v)?;
        let jb = second.evaluate(s, t)?;
        let Some((dua, dva)) = ja.first_derivatives() else {
            return Ok(None);
        };
        let Some((dub, dvb)) = jb.first_derivatives() else {
            return Ok(None);
        };
        let r = [
            ja.point[0] - jb.point[0],
            ja.point[1] - jb.point[1],
            ja.point[2] - jb.point[2],
        ];
        // Underdetermined 3×4 least-squares system. Choose the best-conditioned
        // independent triple instead of assuming (du,dv,ds) is independent;
        // that assumption fails even for two perpendicular planes.
        let cols = [dua, dva, dub.map(|x| -x), dvb.map(|x| -x)];
        let mut use_cols = [0_usize, 1, 2];
        let mut ata = [[0.; 3]; 3];
        let mut det = 0_f64;
        for omitted in 0..4 {
            let candidate: Vec<usize> = (0..4).filter(|index| *index != omitted).collect();
            let mut gram = [[0.; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                    gram[i][j] = dot3(cols[candidate[i]], cols[candidate[j]]);
                }
            }
            let candidate_det = gram[0][0] * (gram[1][1] * gram[2][2] - gram[1][2] * gram[2][1])
                - gram[0][1] * (gram[1][0] * gram[2][2] - gram[1][2] * gram[2][0])
                + gram[0][2] * (gram[1][0] * gram[2][1] - gram[1][1] * gram[2][0]);
            if candidate_det.abs() > det.abs() {
                det = candidate_det;
                ata = gram;
                use_cols = [candidate[0], candidate[1], candidate[2]];
            }
        }
        if !det.is_finite() || det.abs() <= 64. * f64::EPSILON {
            return Ok(None);
        }
        let atb: [f64; 3] = std::array::from_fn(|i| dot3(cols[use_cols[i]], r));
        let mut delta = [0.; 3];
        for col in 0..3 {
            let mut m = ata;
            for row in 0..3 {
                m[row][col] = atb[row];
            }
            let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
            delta[col] = d / det;
        }
        let mut step = [0.; 4];
        for i in 0..3 {
            step[use_cols[i]] = delta[i];
        }
        u -= step[0];
        v -= step[1];
        s -= step[2];
        t -= step[3];
        if !(uv_box[0] <= u
            && u <= uv_box[1]
            && uv_box[2] <= v
            && v <= uv_box[3]
            && st_box[0] <= s
            && s <= st_box[1]
            && st_box[2] <= t
            && t <= st_box[3])
        {
            return Ok(None);
        }
        if delta.iter().copied().fold(0_f64, f64::max) <= floor {
            break;
        }
    }
    let ja = first.evaluate(u, v)?;
    let jb = second.evaluate(s, t)?;
    let pa = point3(&ja.point)?;
    let pb = point3(&jb.point)?;
    let residual = distance(&pa, &pb);
    if residual > floor {
        return Ok(None);
    }
    let contact = ss_contact(first, second, [u, v], [s, t], floor)?;
    let point = std::array::from_fn(|i| (pa[i] + pb[i]) * 0.5);
    // Result control point must be finite before it enters a branch (1093).
    require_finite_point(&point, "ssi refined point")?;
    Ok(Some(([u, v], [s, t], point, contact)))
}

fn near_seed(existing: &[([f64; 2], [f64; 2])], uv: [f64; 2], st: [f64; 2], floor: f64) -> bool {
    existing.iter().any(|(a, b)| {
        (a[0] - uv[0]).abs() <= floor * 8.
            && (a[1] - uv[1]).abs() <= floor * 8.
            && (b[0] - st[0]).abs() <= floor * 8.
            && (b[1] - st[1]).abs() <= floor * 8.
    })
}

/// Certified general NURBS surface/surface intersection.
pub fn intersect_surface_surface_report(
    first: &Surface,
    second: &Surface,
    tolerance: Option<ToleranceContext>,
) -> Result<SurfaceSurfaceIntersection> {
    admit_surface(first)?;
    admit_surface(second)?;
    let tolerance = context(tolerance);
    let floor = tolerance.parametric_bounds().floor.max(1e-12);
    let dist_floor = tolerance.spatial_bounds().absolute_mm.max(1e-9);
    let mut components = Vec::new();
    let mut unresolved = Vec::new();
    let mut boxes_visited = 0_usize;
    let mut bernstein_excluded = 0_usize;
    let mut krawczyk_isolated = 0_usize;
    let mut used_seeds: Vec<([f64; 2], [f64; 2])> = Vec::new();

    // These proofs use original authored controls, not rounded subdivision
    // grids, fitted carriers or tolerance-based proximity.
    if let Some((components, proof)) =
        rectilinear::reduce(first, second).or_else(|| rectilinear::graph_plane(first, second))
    {
        if proof == CoverageProof::Unproven {
            let a = surface_domain(first);
            let b = surface_domain(second);
            unresolved.push(UnresolvedSurfaceIntersection {
                parameter_box: Some([
                    a[0][0], a[0][1], a[1][0], a[1][1], b[0][0], b[0][1], b[1][0], b[1][1],
                ]),
                reason: UnresolvedReason::ConditioningBoundary,
                classification: Some(UnresolvedClassification::UnprovenReduction),
            });
        }
        return Ok(SurfaceSurfaceIntersection {
            coverage_proof: proof,
            topology_proven: false,
            components,
            unresolved,
            boxes_visited: 1,
            bernstein_excluded: usize::from(proof == CoverageProof::ControlHullDisjoint),
            krawczyk_isolated: 0,
            tolerance,
        });
    }

    // Even when candidate processing consumes every numerical work cell, its
    // residual tests do not prove global coverage. Retain that full obligation.
    let a = surface_domain(first);
    let b = surface_domain(second);
    unresolved.push(UnresolvedSurfaceIntersection {
        parameter_box: Some([
            a[0][0], a[0][1], a[1][0], a[1][1], b[0][0], b[0][1], b[1][0], b[1][1],
        ]),
        reason: UnresolvedReason::ConditioningBoundary,
        classification: Some(UnresolvedClassification::UnprovenReduction),
    });

    // Legacy planar/iso reductions are candidates until their original-domain
    // coverage and parameter maps are independently proved.

    if let Some(planar) = plane_plane_line(first, second, dist_floor)? {
        match planar {
            PlanarIntersection::Empty => {}
            PlanarIntersection::Overlap(_) => {}
            PlanarIntersection::Curve(branch) => {
                components.push(SurfaceSurfaceComponent::Exact(branch))
            }
        }
        return Ok(SurfaceSurfaceIntersection {
            coverage_proof: CoverageProof::Unproven,
            topology_proven: false,
            components,
            unresolved,
            boxes_visited: boxes_visited.max(1),
            bernstein_excluded,
            krawczyk_isolated,
            tolerance,
        });
    }
    // Exact iso reduction for a freeform chart against an affine plane carrier.
    if let Some((n, o, _, _)) = affine_plane(second)?
        && let Some(iso) = surface_plane_iso_components(first, n, o, second, dist_floor)?
    {
        return Ok(SurfaceSurfaceIntersection {
            coverage_proof: CoverageProof::Unproven,
            topology_proven: false,
            components: iso
                .into_iter()
                .map(SurfaceSurfaceComponent::Exact)
                .collect(),
            unresolved,
            boxes_visited: boxes_visited.max(1),
            bernstein_excluded,
            krawczyk_isolated,
            tolerance,
        });
    }
    if let Some((n, o, _, _)) = affine_plane(first)?
        && let Some(mut iso) = surface_plane_iso_components(second, n, o, first, dist_floor)?
    {
        for component in &mut iso {
            component.swap_supports();
        }
        return Ok(SurfaceSurfaceIntersection {
            coverage_proof: CoverageProof::Unproven,
            topology_proven: false,
            components: iso
                .into_iter()
                .map(SurfaceSurfaceComponent::Exact)
                .collect(),
            unresolved,
            boxes_visited: boxes_visited.max(1),
            bernstein_excluded,
            krawczyk_isolated,
            tolerance,
        });
    }

    let cells_a = surface_spans(first)?;
    let cells_b = surface_spans(second)?;
    check(
        cells_a.len().saturating_mul(cells_b.len()) <= MAX_SPANS,
        "Surface span-pair resource exceeded",
    )?;

    let mut pending: std::collections::VecDeque<SurfaceCellPending> = cells_a
        .into_iter()
        .flat_map(|a| {
            cells_b
                .iter()
                .copied()
                .map(move |b| (a, b, None, None, 0_usize))
        })
        .collect();

    // Unified guard as runaway insurance (item 1065): total pops are bounded
    // by initial cells plus two children per counted box, so the guard only
    // fires if the bookkeeping above is ever broken. MAX_BOXES itself keeps
    // its existing unresolved-entry semantics.
    let mut guard =
        Budget::new(MAX_SPANS + 2 * MAX_BOXES + 1, 37, u64::MAX)?.guard("ssi_subdivision");
    while let Some((uv, st, ha, hb, depth)) = pending.pop_front() {
        guard.tick()?;
        guard.check()?;
        if boxes_visited >= MAX_BOXES {
            unresolved.push(UnresolvedSurfaceIntersection {
                parameter_box: Some([uv[0], uv[1], uv[2], uv[3], st[0], st[1], st[2], st[3]]),
                reason: UnresolvedReason::ResourceBoundary,
                classification: None,
            });
            continue;
        }
        boxes_visited += 1;
        let (ha, hb) = match (ha, hb) {
            (Some(ha), Some(hb)) => (ha, hb),
            _ => {
                let pa = first.trim(uv)?;
                let pb = second.trim(st)?;
                (
                    std::sync::Arc::new(SsiGrid::from_surface(&pa)),
                    std::sync::Arc::new(SsiGrid::from_surface(&pb)),
                )
            }
        };
        if hulls_excluded(&ha, &hb) {
            bernstein_excluded += 1;
            continue;
        }
        let width = (uv[1] - uv[0])
            .max(uv[3] - uv[2])
            .max(st[1] - st[0])
            .max(st[3] - st[2]);
        if width <= floor || depth >= 36 {
            let seed_uv = [(uv[0] + uv[1]) * 0.5, (uv[2] + uv[3]) * 0.5];
            let seed_st = [(st[0] + st[1]) * 0.5, (st[2] + st[3]) * 0.5];
            let pa = point3(&first.evaluate(seed_uv[0], seed_uv[1])?.point)?;
            let pb = point3(&second.evaluate(seed_st[0], seed_st[1])?.point)?;
            let residual = distance(&pa, &pb);
            let diag = next_up(ha.diagonal + hb.diagonal);
            if residual - diag > dist_floor {
                continue;
            }
            match refine_seed(first, second, seed_uv, seed_st, uv, st, dist_floor)? {
                Some((ruv, rst, point, contact)) => {
                    if contact == ContactClass::PoleOrSingular {
                        unresolved.push(UnresolvedSurfaceIntersection {
                            parameter_box: Some([
                                uv[0], uv[1], uv[2], uv[3], st[0], st[1], st[2], st[3],
                            ]),
                            reason: UnresolvedReason::ConditioningBoundary,
                            classification: Some(UnresolvedClassification::PoleOrSingular),
                        });
                        continue;
                    }
                    if contact != ContactClass::Transverse
                        && !matches!(
                            contact,
                            ContactClass::EvenTangency | ContactClass::OddTangency
                        )
                    {
                        unresolved.push(UnresolvedSurfaceIntersection {
                            parameter_box: Some([
                                uv[0], uv[1], uv[2], uv[3], st[0], st[1], st[2], st[3],
                            ]),
                            reason: UnresolvedReason::ConditioningBoundary,
                            classification: Some(
                                UnresolvedClassification::NearMissOrIllConditioned,
                            ),
                        });
                        continue;
                    }
                    if near_seed(&used_seeds, ruv, rst, floor) {
                        continue;
                    }
                    used_seeds.push((ruv, rst));
                    krawczyk_isolated += 1;
                    if matches!(
                        contact,
                        ContactClass::EvenTangency | ContactClass::OddTangency
                    ) {
                        components.push(SurfaceSurfaceComponent::Tangency(TangencyBranch {
                            contact,
                            sample: ContinuationSample {
                                point,
                                uv_first: ruv,
                                uv_second: rst,
                                parameter: 0.,
                                seam_wrap: None,
                            },
                            geometry_enclosure: enclosure_of(point, dist_floor),
                            coedge_trim: coedge_trim(
                                [ruv[0], ruv[0]],
                                [rst[0], rst[0]],
                                [[0, 0], [0, 0]],
                            ),
                            junction: false,
                        }));
                    } else {
                        let branch =
                            continue_branch(first, second, ruv, rst, point, contact, dist_floor)?;
                        components.push(SurfaceSurfaceComponent::Continued(branch));
                    }
                }
                None => {
                    if residual <= dist_floor {
                        unresolved.push(UnresolvedSurfaceIntersection {
                            parameter_box: Some([
                                uv[0], uv[1], uv[2], uv[3], st[0], st[1], st[2], st[3],
                            ]),
                            reason: UnresolvedReason::ConditioningBoundary,
                            classification: None,
                        });
                    } else {
                        unresolved.push(UnresolvedSurfaceIntersection {
                            parameter_box: Some([
                                uv[0], uv[1], uv[2], uv[3], st[0], st[1], st[2], st[3],
                            ]),
                            reason: UnresolvedReason::ConditioningBoundary,
                            classification: Some(
                                UnresolvedClassification::NearMissOrIllConditioned,
                            ),
                        });
                    }
                }
            }
            continue;
        }
        // Split the largest of the four axes.
        let widths = [uv[1] - uv[0], uv[3] - uv[2], st[1] - st[0], st[3] - st[2]];
        let axis = widths
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap_or(0);
        match axis {
            0 => {
                let mid = (uv[0] + uv[1]) * 0.5;
                let (l, r) = ha.split_u();
                let other = std::sync::Arc::clone(&hb);
                pending.push_back((
                    [uv[0], mid, uv[2], uv[3]],
                    st,
                    Some(std::sync::Arc::new(l)),
                    Some(other),
                    depth + 1,
                ));
                pending.push_back((
                    [mid, uv[1], uv[2], uv[3]],
                    st,
                    Some(std::sync::Arc::new(r)),
                    Some(hb),
                    depth + 1,
                ));
            }
            1 => {
                let mid = (uv[2] + uv[3]) * 0.5;
                let (l, r) = ha.split_v();
                let other = std::sync::Arc::clone(&hb);
                pending.push_back((
                    [uv[0], uv[1], uv[2], mid],
                    st,
                    Some(std::sync::Arc::new(l)),
                    Some(other),
                    depth + 1,
                ));
                pending.push_back((
                    [uv[0], uv[1], mid, uv[3]],
                    st,
                    Some(std::sync::Arc::new(r)),
                    Some(hb),
                    depth + 1,
                ));
            }
            2 => {
                let mid = (st[0] + st[1]) * 0.5;
                let (l, r) = hb.split_u();
                let other = std::sync::Arc::clone(&ha);
                pending.push_back((
                    uv,
                    [st[0], mid, st[2], st[3]],
                    Some(other),
                    Some(std::sync::Arc::new(l)),
                    depth + 1,
                ));
                pending.push_back((
                    uv,
                    [mid, st[1], st[2], st[3]],
                    Some(ha),
                    Some(std::sync::Arc::new(r)),
                    depth + 1,
                ));
            }
            _ => {
                let mid = (st[2] + st[3]) * 0.5;
                let (l, r) = hb.split_v();
                let other = std::sync::Arc::clone(&ha);
                pending.push_back((
                    uv,
                    [st[0], st[1], st[2], mid],
                    Some(other),
                    Some(std::sync::Arc::new(l)),
                    depth + 1,
                ));
                pending.push_back((
                    uv,
                    [st[0], st[1], mid, st[3]],
                    Some(ha),
                    Some(std::sync::Arc::new(r)),
                    depth + 1,
                ));
            }
        }
    }

    if components.len() > MAX_BRANCHES {
        unresolved.push(UnresolvedSurfaceIntersection {
            parameter_box: None,
            reason: UnresolvedReason::ResourceBoundary,
            classification: Some(UnresolvedClassification::BranchBudget),
        });
        components.truncate(MAX_BRANCHES);
    }
    mark_junctions(&mut components, floor);
    Ok(SurfaceSurfaceIntersection {
        coverage_proof: CoverageProof::Unproven,
        topology_proven: false,
        components,
        unresolved,
        boxes_visited: boxes_visited,
        bernstein_excluded,
        krawczyk_isolated,
        tolerance,
    })
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use crate::numerics::guards::Budget;

    fn plane(z: f64) -> Surface {
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            weights: vec![vec![1.; 2]; 2],
            control_points: vec![
                vec![vec![0., 0., z], vec![0., 1., z]],
                vec![vec![1., 0., z], vec![1., 1., z]],
            ],
            periodic_u: false,
            periodic_v: false,
        }
    }

    #[test]
    fn nan_control_point_is_rejected_at_the_boundary() {
        let a = plane(0.);
        let mut b = plane(0.5);
        b.control_points[0][0][2] = f64::NAN;
        let err = intersect_surface_surface_report(&a, &b, None)
            .err()
            .expect("invalid intersection input must fail");
        assert_eq!(err.code, crate::INVALID_INPUT, "{err:?}");
    }

    #[test]
    fn crossing_planes_resolve_with_guards_active() {
        // Plane z=0 against the tilted plane z=x-0.5: one exact branch.
        let a = plane(0.);
        let mut b = plane(0.);
        for row in &mut b.control_points {
            for p in row {
                p[2] = p[0] - 0.5;
                p[0] = 0.5;
            }
        }
        let r = intersect_surface_surface_report(&a, &b, None).unwrap();
        assert!(!r.components.is_empty());
    }

    #[test]
    fn marching_guard_matches_continuation_cap() {
        let mut guard = Budget::with_iterations(MAX_CONTINUATION)
            .unwrap()
            .guard("ssi_marching");
        for _ in 0..MAX_CONTINUATION {
            guard.tick().unwrap();
        }
        let err = guard.tick().unwrap_err();
        assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
        assert!(err.contains("ssi_marching"));
    }
}

pub use fiber_coverage::{FiberDiscoveryLimits,FiberDiscoveryKind,FiberDiscoveryNode,FiberDiscoveryResult,QualifiedDiscoveredFiberAtlas,discover_fiber_box,discover_fiber_surfaces,DiscoveredComponentLimits,OriginalFiberPointConnection,QualifiedDiscoveredFiberComponents,DiscoveredFiberComponentsResult,connect_discovered_fiber_atlas};

pub use fiber_coverage::{PhysicalFiberBranchLimits, OriginalPhysicalFiberBranch, OriginalPhysicalFiberVertex, OriginalPhysicalFiberTrim, QualifiedPhysicalFiberBranches, assemble_physical_fiber_branches, PhysicalFiberTraceLimits, PhysicalFiberTraceArc, PhysicalFiberTracePort, PhysicalFiberTraceSegment, QualifiedPhysicalFiberTrace, construct_physical_fiber_trace};

mod quadratic_graph;
pub use quadratic_graph::{QuadraticGraphSSLimits, QuadraticGraphSSKind, OriginalGraphSSPoint, OriginalGraphSSVertex, OriginalGraphSSEdgeGeometry, OriginalGraphSSEdge, OriginalGraphSSBranch, OriginalGraphSSTrim, OriginalGraphSSStation, OriginalGraphSSRange, QualifiedQuadraticGraphSS, qualify_quadratic_graph_ss};

mod qualified_dispatch;
pub use qualified_dispatch::{
    PeriodicSSBuildLimits,PeriodicPlaneSSKind,QualifiedPeriodicPlaneSS,qualify_periodic_plane_ss,
    QualifiedConvexGraphContact, discover_convex_graph_contact, qualify_convex_graph_contact,
    ClosedSSBuildLimits, ExactIsolatedGraphContactSpec, IsolatedGraphContactSpec, QualifiedIsolatedGraphContact,
    QualifiedSSBuildLimits, QualifiedSurfaceIntersection, construct_qualified_closed_ss_branches,
    construct_qualified_closed_ss_branches_in_box,
    construct_qualified_ss_branches, qualify_exact_isolated_graph_contact, qualify_isolated_graph_contact, discover_isolated_graph_contact,
};

pub use quadratic_graph::{GraphCurveTolerances, GraphCurveBuildLimits, GraphCurveVertex, GraphEdgeCurves, QualifiedGraphCurves, construct_graph_curves};

pub use quadratic_graph::{GraphRootEdgeClock, GraphRootLocation, GraphRootBinding, QualifiedGraphBoundaryBindings, bind_graph_boundary_roots, GraphBoundaryRoot, GraphBoundaryRootLimits, QualifiedGraphBoundaryRoots, qualify_graph_boundary_roots};
pub use quadratic_graph::{QualifiedGraphSupport,qualify_graph_support};
pub use quadratic_graph::{QualifiedPolynomialSurface,qualify_polynomial_surface};
mod polynomial_order;
pub use polynomial_order::{GraphOrderLimits, QualifiedGraphMaterialOrder, certify_polynomial_graph_order, prove_polynomial_graph_boundary_side, prove_graph_projection_inside};
mod algebraic;
pub use algebraic::{SsThirdSurfaceBranchLimits,SsThirdSurfaceBranchEntry,QualifiedSsThirdSurfaceBranchCensus,SsThirdSurfaceExclusionKind,QualifiedSsThirdSurfaceExclusion,SsThirdSurfaceMembershipLimits,QualifiedSsThirdSurfacePoint,QualifiedSsThirdSurfaceCandidates,qualify_ss_third_surface_candidates,QualifiedPoleSsRootArc,qualify_pole_ss_root_arc,DeflatedSsFiberLimits,DeflatedSsFiberReport,QualifiedDeflatedSsFiber,DeflatedSsFiberResult,qualify_deflated_ss_fiber,QualifiedSsPoleStratum,QualifiedSsPoleSaturation,discover_ss_pole_strata,qualify_ss_pole_stratum,qualify_ss_pole_saturation,ExactSsDeflationProof,QualifiedSsDeflatedSystem,qualify_ss_deflated_system,ExactSsGroebnerLimits,QualifiedSsGroebnerBasis,qualify_ss_groebner_basis,ExactSsAlgebraLimits,ExactSsPolynomial,QualifiedOriginalSsIdeal,qualify_original_ss_ideal};
mod root_curve;
pub use root_curve::{SsRootEdgePartitionLimits, QualifiedOriginalSsEdgePartition, SsAlgebraicRootCensusLimits, QualifiedSsAlgebraicRootCensus, QualifiedOriginalSsJoint, QualifiedOriginalSsGraphWindow, OriginalSsRootEdge, OriginalSsRootWire, OriginalSsPortKind, QualifiedOriginalSsPort, bind_original_ss_port, bind_original_ss_third_port, bind_original_ss_third_port_with_phase, OriginalSsRootCurve, OriginalSsRootPoint, SsAlgebraicClockLimits, SsAlgebraicClockEnclosure, QualifiedSsAlgebraicClock, SsAlgebraicPointLimits, SsAlgebraicPointBounds, OriginalSsAlgebraicPoint, QualifiedSsAlgebraicPort, OriginalSsAlgebraicEdge, OriginalSsCurveLimits, OriginalSsCurveBounds, QualifiedOriginalSsKnotJoint, QualifiedOriginalSsWireJoint};
pub use root_curve::{OriginalSsWindingLimits,QualifiedOriginalSsWinding,qualify_original_ss_winding};
pub use algebraic::{QualifiedSsRootNode,QualifiedSsBlowupChart,QualifiedSsBlowupRootArc,qualify_ss_root_node,qualify_ss_blowup_chart,qualify_ss_blowup_root_arc};
pub use root_curve::{OriginalSsPathLimits,QualifiedOriginalSsPathParity,qualify_original_ss_path_parity};
pub use algebraic::{SsRankStrataLimits,ExactSsRankLocation,QualifiedSsRankStrata,qualify_ss_rank_strata};
pub(crate) use algebraic::original_polynomial_flux;
