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
    norm3, point3, surface_spans,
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

#[path = "ss_intersection/ssi_grid.rs"]
mod ssi_grid;
#[path = "ss_intersection/ssi_helpers.rs"]
mod ssi_helpers;
#[cfg(test)]
#[path = "ss_intersection/ssi_guard_tests.rs"]
mod guard_tests;
use ssi_grid::{SsiGrid, hulls_excluded, into_grid};
use ssi_helpers::{
    affine_plane, initial_pending, invert_uv, near_seed, refine_seed, split_cell, surface_domain,
};

const TRANSVERSE_SINE: f64 = 1e-8;
const MAX_CONTINUATION: usize = 512;
const MAX_BRANCHES: usize = 256;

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

    let mut pending = initial_pending(first, second)?;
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
                    std::rc::Rc::new(SsiGrid::from_surface(&pa)),
                    std::rc::Rc::new(SsiGrid::from_surface(&pb)),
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
            let diag = next_up(ha.diagonal() + hb.diagonal());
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
        split_cell(&mut pending, uv, st, depth, ha, hb);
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



pub use fiber_coverage::{FiberDiscoveryLimits,FiberDiscoveryKind,FiberDiscoveryNode,FiberDiscoveryResult,QualifiedDiscoveredFiberAtlas,discover_fiber_box,discover_fiber_surfaces,DiscoveredComponentLimits,OriginalFiberPointConnection,QualifiedDiscoveredFiberComponents,DiscoveredFiberComponentsResult,connect_discovered_fiber_atlas};

pub use fiber_coverage::{PhysicalFiberBranchLimits, OriginalPhysicalFiberBranch, OriginalPhysicalFiberVertex, OriginalPhysicalFiberTrim, QualifiedPhysicalFiberBranches, assemble_physical_fiber_branches, PhysicalFiberTraceLimits, PhysicalFiberTraceArc, PhysicalFiberTracePort, PhysicalFiberTraceSegment, QualifiedPhysicalFiberTrace, construct_physical_fiber_trace};

mod quadratic_graph;
mod open_conic;
pub use open_conic::{OpenGraphConic, qualify_open_graph_conic};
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
pub use polynomial_order::{GraphOrderLimits, QualifiedGraphMaterialOrder, certify_polynomial_graph_order, prove_polynomial_graph_clearance, prove_polynomial_graph_boundary_side, prove_graph_projection_inside};
mod algebraic;
pub use algebraic::{SsThirdSurfaceBranchLimits,SsThirdSurfaceBranchEntry,QualifiedSsThirdSurfaceBranchCensus,SsThirdSurfaceExclusionKind,QualifiedSsThirdSurfaceExclusion,SsThirdSurfaceMembershipLimits,QualifiedSsThirdSurfacePoint,QualifiedSsThirdSurfaceCandidates,qualify_ss_third_surface_candidates,QualifiedPoleSsRootArc,qualify_pole_ss_root_arc,DeflatedSsFiberLimits,DeflatedSsFiberReport,QualifiedDeflatedSsFiber,DeflatedSsFiberResult,qualify_deflated_ss_fiber,QualifiedSsPoleStratum,QualifiedSsPoleSaturation,discover_ss_pole_strata,qualify_ss_pole_stratum,qualify_ss_pole_saturation,ExactSsDeflationProof,QualifiedSsDeflatedSystem,qualify_ss_deflated_system,ExactSsGroebnerLimits,QualifiedSsGroebnerBasis,qualify_ss_groebner_basis,ExactSsAlgebraLimits,ExactSsPolynomial,QualifiedOriginalSsIdeal,qualify_original_ss_ideal};
mod root_curve;
pub use root_curve::{SsRootEdgePartitionLimits, QualifiedOriginalSsEdgePartition, SsAlgebraicRootCensusLimits, QualifiedSsAlgebraicRootCensus, QualifiedOriginalSsJoint, QualifiedOriginalSsGraphWindow, OriginalSsRootEdge, OriginalSsRootWire, OriginalSsPortKind, QualifiedOriginalSsPort, bind_original_ss_port, bind_original_ss_third_port, bind_original_ss_third_port_with_phase, OriginalSsRootCurve, OriginalSsRootPoint, SsAlgebraicClockLimits, SsAlgebraicClockEnclosure, QualifiedSsAlgebraicClock, SsAlgebraicPointLimits, SsAlgebraicPointBounds, OriginalSsAlgebraicPoint, QualifiedSsAlgebraicPort, OriginalSsAlgebraicEdge, OriginalSsCurveLimits, OriginalSsCurveBounds, QualifiedOriginalSsKnotJoint, QualifiedOriginalSsWireJoint};
pub use root_curve::{OriginalSsWindingLimits,QualifiedOriginalSsWinding,qualify_original_ss_winding};
pub use algebraic::{QualifiedSsRootNode,QualifiedSsBlowupChart,QualifiedSsBlowupRootArc,qualify_ss_root_node,qualify_ss_blowup_chart,qualify_ss_blowup_root_arc};
pub use root_curve::{OriginalSsPathLimits,QualifiedOriginalSsPathParity,qualify_original_ss_path_parity};
pub use root_curve::{SsWireCrossingLimits,CertifiedWireCrossing,WireCrossingReport,WirePieces,CrossedWireOverlay,certify_wire_crossings};
pub use root_curve::{ArrangementArc,ArrangementCell,ArrangementNode,CrossedFaceArrangement,CrossedSectorAtlas,CrossingSectors,SectorEnd,SsCrossingSectorLimits};
pub use algebraic::{SsRankStrataLimits,ExactSsRankLocation,QualifiedSsRankStrata,qualify_ss_rank_strata};
pub(crate) use algebraic::original_polynomial_flux;






