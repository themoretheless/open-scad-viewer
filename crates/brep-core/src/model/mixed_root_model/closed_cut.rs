//! Exact finite-face subdivision candidates. Whole original SS curves are
//! placed inside the retained source domain; existing holes are assigned using
//! winding of entire original endpoint enclosures, never rounded UV guesses.
use super::*;
use num_traits::ToPrimitive;
use crate::face_domain::PeriodicRectangleDomain;
use crate::root_model::{QualifiedRootPeriodicFace, RootBrep, RootFaceContour};
use nurbs_core::{
    interval_eval::{self, Interval},
    trim_domain::Location,
};
#[derive(Clone, Copy, Debug)]
pub struct ClosedCutLimits {
    pub tolerance_uv: f64,
    pub placement_queries: usize,
    pub placement_domain_cells: usize,
    /// Shared across every placement query and every edge subdivision.
    pub placement_geometry: ss::OriginalSsCurveLimits,
    /// Explicit allowance per seed/hole boundary obligation (at most 65).
    pub per_boundary_winding: ss::OriginalSsWindingLimits,
}
impl Default for ClosedCutLimits {
    fn default() -> Self {
        Self {
            tolerance_uv: 1e-9,
            placement_queries: 4096,
            placement_domain_cells: 1000000,
            placement_geometry: Default::default(),
            per_boundary_winding: Default::default(),
        }
    }
}
pub struct ClosedCutCandidate {
    source: crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: ss::OriginalSsRootWire,
    support: usize,
    seed: [f64; 2],
    orientation: i32,
    lifted: Option<Arc<RootBrep>>,
    periodic_chart: Option<Arc<PeriodicRectangleDomain>>,
    limits: ClosedCutLimits,
    model: MixedBrep,
    inside: usize,
    inherited_holes: Vec<usize>,
    placement_queries: usize,
    domain_cells: usize,
}
impl ClosedCutCandidate {
    pub(super) fn open_descendant_source(&self) -> (
        &crate::closed_solid::QualifiedClosedSolid, usize, &ss::OriginalSsRootWire, usize, f64,
    ) {
        (&self.source, self.face, &self.wire, self.support, self.limits.tolerance_uv)
    }

    pub fn model(&self) -> &MixedBrep {
        &self.model
    }
    pub fn source_face(&self) -> usize {
        self.face
    }
    pub fn inside_face(&self) -> usize {
        self.inside
    }
    pub fn inside_inherited_holes(&self) -> &[usize] {
        &self.inherited_holes
    }
    pub fn placement_work(&self) -> [usize; 2] {
        [self.placement_queries, self.domain_cells]
    }
    pub fn material_classified(&self) -> bool {
        false
    }
    pub fn geometry_admitted(&self) -> bool {
        false
    }
    pub fn reverify(&self) -> Result<()> {
        self.source.reverify()?;
        let f = split_closed_contour_candidate(
            &self.source,
            self.face,
            &self.wire,
            self.support,
            self.seed,
            self.limits,
        )?;
        if f.orientation != self.orientation
            || f.inside != self.inside
            || f.inherited_holes != self.inherited_holes
            || f.placement_work() != self.placement_work()
        {
            return Err(unproved(
                "Finite original face subdivision evidence changed",
            ));
        }
        Ok(())
    }
}
fn charge(remaining: &mut ss::OriginalSsCurveLimits, b: &ss::OriginalSsCurveBounds) -> Result<()> {
    let subtract = |a: usize, b: usize| {
        a.checked_sub(b)
            .ok_or_else(|| unproved("Shared finite-face root query work exhausted"))
    };
    remaining.native_rectangles = subtract(remaining.native_rectangles, b.native_rectangles)?;
    remaining.interval_operations = subtract(remaining.interval_operations, b.interval_operations)?;
    remaining.projection.max_work = subtract(remaining.projection.max_work, b.projection_work)?;
    remaining.world_rectangles = subtract(remaining.world_rectangles, b.world_rectangles)?;
    Ok(())
}
fn clock(value: &num_rational::BigRational, low: bool) -> Result<f64> {
    let f = value
        .to_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| unproved("Root cut clock overflow"))?;
    let q = num_rational::BigRational::from_float(f).unwrap();
    Ok(if low && q > *value {
        f.next_down()
    } else if !low && q < *value {
        f.next_up()
    } else {
        f
    })
}
fn append_loop(t: &mut MixedTopology, edges: &[usize], support: usize, reverse: bool) -> usize {
    let mut ids = edges.to_vec();
    if reverse {
        ids.reverse();
    }
    let id = t.loops.len();
    t.loops.push(brep_topology::Loop {
        coedges: ids
            .into_iter()
            .map(|edge| {
                brep_topology::Coedge::new(
                    edge,
                    reverse,
                    MixedPcurve::Root(crate::root_model::RootPcurve {
                        world_edge: edge,
                        support,
                        reversed: reverse,
                    }),
                )
            })
            .collect(),
    });
    id
}
fn cut_winding(
    wire: &ss::OriginalSsRootWire,
    support: usize,
    lifted: Option<&Arc<RootBrep>>,
    query: [[f64; 2]; 2],
    limits: ss::OriginalSsWindingLimits,
) -> Result<(i32, usize)> {
    if let Some(face) = lifted {
        let domain = Arc::new(QualifiedRootPeriodicFace::qualify(face.clone(), 0, limits)?);
        let proof = domain.classify_box(query)?;
        return Ok((proof.outer_winding(), proof.segments()));
    }
    let proof = wire.winding_box(support, query, limits)?;
    Ok((proof.winding(), proof.segments()))
}

pub fn split_closed_contour_candidate(
    source: &crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &ss::OriginalSsRootWire,
    support: usize,
    inside_seed: [f64; 2],
    limits: ClosedCutLimits,
) -> Result<ClosedCutCandidate> {
    if !limits.tolerance_uv.is_finite()
        || limits.tolerance_uv <= 0.
        || support >= 2
        || !(1..=65536).contains(&limits.placement_queries)
        || !(1..=8000000).contains(&limits.placement_domain_cells)
    {
        return Err(unproved("Invalid finite-face cut placement work"));
    }
    let original = source.model();
    let surface = &original
        .faces
        .get(face)
        .ok_or_else(|| unproved("Cut source face is absent"))?
        .surface;
    if original.faces[face].holes.len() > 64 {
        return Err(unproved("Finite-face cut hole allowance exhausted"));
    }
    let mut native_domain = None;
    let support_axes = 2 * support..2 * support + 2;
    let needs_lift = wire.edges().iter().any(|edge| {
        [edge.start(), edge.end()].iter().any(|port| port.phase()[support_axes.clone()] != [0; 2])
    });
    let lifted = if needs_lift {
        Some(Arc::new(RootBrep::periodic_face_contours(
            surface.clone(),
            RootFaceContour { wire: wire.clone(), supports: vec![support; wire.edges().len()] },
            Vec::new(),
            original.tolerance_mm,
        )?))
    } else {
        None
    };
    let periodic_chart = if needs_lift {
        PeriodicRectangleDomain::new(original, face, limits.tolerance_uv)?.map(Arc::new)
    } else {
        None
    };
    let mut geometry = limits.placement_geometry;
    let mut queries = 0;
    let mut domain_cells = 0;
    let crossed_cut = |queries: usize, domain_cells: usize, geometry, original_refusal| {
        if ((surface.periodic_u || surface.periodic_v) && periodic_chart.is_none())
            || original.faces[face].holes.is_empty()
        {
            return Err(original_refusal);
        }
        let crossed = crossed_hole::assemble_crossed_holes(
            source, face, wire, support, inside_seed,
            RimEventLimits { geometry, ..Default::default() },
            ClosedCutLimits {
                placement_queries: limits.placement_queries - queries,
                placement_domain_cells: limits.placement_domain_cells - domain_cells,
                placement_geometry: geometry,
                ..limits
            },
        )?;
        let &[inside] = crossed.inside_faces() else {
            return Err(unproved("This contour candidate requires one inner face"));
        };
        Ok(ClosedCutCandidate {
            source: source.clone(),
            face,
            wire: wire.clone(),
            support,
            seed: inside_seed,
            orientation: crossed.orientation,
            lifted: lifted.clone(),
            periodic_chart: periodic_chart.clone(),
            limits,
            model: crossed.model,
            inside,
            inherited_holes: crossed.inherited_holes,
            placement_queries: queries + crossed.work[0],
            domain_cells: domain_cells + crossed.work[1],
        })
    };
    for edge in wire.edges() {
        let s = edge.curve().source();
        let s = if support == 0 { s.first() } else { s.second() };
        let valid_port = |port: &ss::QualifiedOriginalSsPort| -> Result<bool> {
            Ok(match port.kind() {
                ss::OriginalSsPortKind::CollapsedPole => false,
                ss::OriginalSsPortKind::OriginalSourceNode => port.preserves_singular_node_uv(support)?,
                _ => true,
            })
        };
        if s != surface || !valid_port(edge.start())? || !valid_port(edge.end())? {
            return Err(unproved(
                "Finite cut needs exact source projections and resolved UV endpoint joins",
            ));
        }
        let d = edge.parameter_bounds();
        let natural = edge.curve().parameter_domain();
        let range = [
            clock(&d[0], true)?.max(natural[0]),
            clock(&d[1], false)?.min(natural[1]),
        ];
        let mut stack = vec![(range, 0usize)];
        while let Some((range, depth)) = stack.pop() {
            if queries == limits.placement_queries || domain_cells == limits.placement_domain_cells
            {
                return Err(unproved(
                    "Complete finite-face contour placement work exhausted",
                ));
            }
            queries += 1;
            let b = edge.curve().enclose(range, geometry)?;
            charge(&mut geometry, &b)?;
            let uv = [b.uv[2 * support], b.uv[2 * support + 1]];
            let remaining_cells = limits.placement_domain_cells - domain_cells;
            let proof = match &periodic_chart {
                Some(chart) => chart.classify(uv, remaining_cells)?,
                None => None,
            };
            let (location, cells) = if let Some(proof) = proof {
                proof
            } else {
                let domain = match &mut native_domain {
                    Some(domain) => domain,
                    None => native_domain.insert(crate::face_domain::FaceDomain::new(
                        original, face, limits.tolerance_uv,
                    )?),
                };
                let classification = domain.classify(uv, remaining_cells.min(100000))?;
                (classification.location, classification.cells)
            };
            domain_cells += cells;
            if location == Location::Inside {
                continue;
            }
            if location == Location::Outside {
                return crossed_cut(queries, domain_cells, geometry, unproved(
                    "Original cut curve leaves the retained finite source face",
                ));
            }
            let middle = range[0] * 0.5 + range[1] * 0.5;
            if depth == 32 || !(range[0] < middle && middle < range[1]) {
                return crossed_cut(queries, domain_cells, geometry,
                    unproved("Original cut/rim relation remains unresolved"));
            }
            stack.push(([middle, range[1]], depth + 1));
            stack.push(([range[0], middle], depth + 1));
        }
    }
    let (orientation, _) = cut_winding(
        wire, support, lifted.as_ref(), inside_seed.map(|value| [value; 2]), limits.per_boundary_winding,
    )?;
    if orientation != 1 && orientation != -1 {
        return Err(unproved(
            "Cut orientation needs a unit original winding witness",
        ));
    }
    let mut inside_holes = Vec::new();
    let mut outside_holes = Vec::new();
    for &hole in &original.faces[face].holes {
        let c = &original.loops[hole].coedges[0];
        let p = &c.pcurve;
        let low = c
            .trim()
            .map(|t| t.pcurve_parameter[0])
            .unwrap_or(p.domain()[0]);
        let point = interval_eval::evaluate_interval(p, Interval::point(low))?;
        if point.len() != 2 {
            return Err(unproved(
                "Original hole endpoint has no spatial UV projection",
            ));
        }
        let (winding, _) = cut_winding(
            wire,
            support,
            lifted.as_ref(),
            [[point[0].lo, point[0].hi], [point[1].lo, point[1].hi]],
            limits.per_boundary_winding,
        )?;
        if winding == orientation {
            inside_holes.push(hole);
        } else if winding == 0 {
            outside_holes.push(hole);
        } else {
            return Err(unproved("Original hole/cut nesting is unresolved"));
        }
    }
    let mut t = MixedBrep::from_closed_solid(source)?.topology;
    let mut ids = Vec::new();
    for edge in wire.edges() {
        let mut vertices = [0; 2];
        for (i, port) in [edge.start(), edge.end()].into_iter().enumerate() {
            vertices[i] = if let Some(id) = t.vertices.iter().position(
                |v| matches!(&v.point,MixedVertex::Root(p) if p.same_selector(port.point())),
            ) {
                id
            } else {
                let id = t.vertices.len();
                t.vertices.push(brep_topology::Vertex {
                    point: MixedVertex::Root(port.point().clone()),
                });
                id
            };
        }
        let id = t.edges.len();
        t.edges.push(brep_topology::Edge {
            degenerate: false,
            vertices,
            curve: MixedEdge::Root(edge.clone()),
        });
        ids.push(id);
    }
    let hole = append_loop(&mut t, &ids, support, orientation > 0);
    let outer = append_loop(&mut t, &ids, support, orientation < 0);
    t.faces[face].holes = outside_holes;
    t.faces[face].holes.push(hole);
    let inside = t.faces.len();
    t.faces.push(brep_topology::Face {
        surface: surface.clone(),
        outer,
        holes: inside_holes.clone(),
    });
    for shell in &mut t.shells {
        if let Some(use_) = shell.faces.iter().find(|u| u.face == face).cloned() {
            shell.faces.push(brep_topology::FaceUse {
                face: inside,
                reversed: use_.reversed,
            });
        }
    }
    let model = MixedBrep::from_topology(t)?;
    Ok(ClosedCutCandidate {
        source: source.clone(),
        face,
        wire: wire.clone(),
        support,
        seed: inside_seed,
        orientation,
        lifted,
        periodic_chart,
        limits,
        model,
        inside,
        inherited_holes: inside_holes,
        placement_queries: queries,
        domain_cells,
    })
}

mod classification;
pub use classification::{CutRectangleLimits, CutRectangleReport};
mod material;
pub use material::{QualifiedMixedContourRectangle, qualify_mixed_contour_boolean_rectangle, CutMaterialLimits, QualifiedCutMaterialRectangle};

mod jordan;
pub use jordan::{RetainedFaceMap, PairedRootSolidAdmission, QualifiedPairedRootSolid, QualifiedRootBoolean, SeparatedRootBoolean, QualifiedRootShellForest, RootRelationKind, RootRelationLimits, RootRelationWork, QualifiedRootRelation, RootDisjointBodyAssembly, RootShellSubtraction, RootCavityLimits, RootCavityCoverageWork, QualifiedRootCavitySolid, RootSurfaceMaterialLimits, QualifiedRootSurfaceMaterialBox, RootMaterialBoxLimits, RootMaterialBoxWork, QualifiedRootMaterialBox, RootSolidPointLimits, RootSolidPointReport, RootSolidRayReport, RootBoundaryVolumeLimits, RootBoundaryVolumeReport, PairedBooleanPatches, QualifiedPairedRootBoundary, QualifiedArrangementMaterialRectangle, CensusArrangementLimits, CensusFaceArrangement, CensusRectangleReport, QualifiedCensusMaterialRectangle, SingularFacePair, InteriorCensusAnchor, InteriorCensusLimits, QualifiedInteriorSsCensus, qualify_interior_ss_census, InteriorLoopLimits, QualifiedInteriorSsLoop, qualify_paired_interior_loop, qualify_loop_neighborhoods, ClosedSsBooleanLimits, ClosedSsCensusLimits};

mod rim_events;
pub use rim_events::{RimEvent, RimEventLimits, RimEdgePartition, RimEdgeFragment, RimUseFragment, IsoRimSplit, discover_iso_rim_events, discover_open_ss_rim_events, split_ss_wire_at_open_ss_rims, split_ss_wire_at_iso_rims, partition_iso_rim_edges, split_iso_rims_and_ss_wire};

mod crossed_hole;
pub use crossed_hole::{CrossedHoleCut, split_contour_crossing_iso_hole};

/// A source-bound trim proof for a shell whose topology was transferred.
pub struct RefinedCutShell<'a> {
    cut: &'a ClosedCutCandidate,
    model: &'a MixedBrep,
    shell: usize,
    source_faces: Vec<usize>,
}

impl RefinedCutShell<'_> {
    pub fn shell(&self) -> usize {
        self.shell
    }
}

impl ClosedCutCandidate {
    fn original_shell_id(&self) -> Result<usize> {
        self.source.model().shells.iter()
            .position(|shell| shell.faces.iter().any(|use_| use_.face == self.face))
            .ok_or_else(|| unproved("Missing original shell for finite cut"))
    }

    /// Transport exact trim authority through a verified topology map.
    pub fn bind_refined_shell<'a>(
        &'a self,
        target: &'a MixedBrep,
        map: &MixedTopologyMap,
    ) -> Result<RefinedCutShell<'a>> {
        if !map.source_matches(self.model()) || !map.target_matches(target) {
            return Err(unproved("Refined shell map does not bind the required snapshots"));
        }
        let original_shell = self.original_shell_id()?;
        let shell = map.shell(original_shell).ok_or_else(|| unproved("Refined shell was removed"))?;
        let source_uses = &self.model().topology().shells[original_shell].faces;
        let target_shell = &target.topology().shells[shell];
        let reversed = map.shell_orientation_reversed(original_shell)
            .ok_or_else(|| unproved("Refined shell orientation lineage is missing"))?;
        if !target_shell.closed || target_shell.faces.len() != source_uses.len() {
            return Err(unproved("Refined shell topology is not a complete transfer"));
        }
        let mut source_faces = vec![None; source_uses.len()];
        for (index, source) in source_uses.iter().enumerate() {
            let [owner, slot] = map.face_use(original_shell, index)
                .ok_or_else(|| unproved("Refined shell face use was removed"))?;
            let use_ = target_shell.faces.get(slot)
                .ok_or_else(|| unproved("Refined shell face use is out of range"))?;
            if owner != shell || map.face(source.face) != Some(use_.face)
                || use_.reversed != (source.reversed ^ reversed)
                || source_faces[slot].replace(source.face).is_some()
            {
                return Err(unproved("Refined shell face use changed across transfer"));
            }
        }
        let source_faces = source_faces.into_iter().collect::<Option<_>>()
            .ok_or_else(|| unproved("Refined shell lost a source face"))?;
        Ok(RefinedCutShell { cut: self, model: target, shell, source_faces })
    }

    /// Bind the cut's trim proof to a shell reconstructed by retained-face
    /// sewing. A complete bijection and a uniform orientation are required.
    pub fn bind_resewn_shell<'a>(
        &'a self,
        target: &'a MixedBrep,
        map: &RetainedFaceMap,
    ) -> Result<RefinedCutShell<'a>> {
        if !map.source_matches(self.model()) || !map.target_matches(target) {
            return Err(unproved("Retained face map does not bind the required snapshots"));
        }
        let original_shell = self.original_shell_id()?;
        let source = &self.model().topology().shells[original_shell].faces;
        let mut origins = std::collections::BTreeMap::new();
        for use_ in source {
            let face = map.face(use_.face).ok_or_else(|| unproved("Sewing removed a refined face"))?;
            if origins.insert(face, use_).is_some() {
                return Err(unproved("Sewing merged distinct refined faces"));
            }
        }
        let (shell, sewn) = target.topology().shells.iter().enumerate().find(|(_, shell)| {
            shell.faces.iter().any(|use_| origins.contains_key(&use_.face))
        }).ok_or_else(|| unproved("Sewing removed the refined shell"))?;
        if !sewn.closed || sewn.faces.len() != source.len() {
            return Err(unproved("Sewing changed the complete refined boundary"));
        }
        let mut reversed = None;
        let source_faces = sewn.faces.iter().map(|use_| {
            let original = origins.remove(&use_.face)
                .ok_or_else(|| unproved("Sewn shell contains a foreign refined face"))?;
            let flip = original.reversed ^ use_.reversed;
            if reversed.replace(flip).is_some_and(|old| old != flip) {
                return Err(unproved("Sewing changed the relative refined face orientation"));
            }
            Ok(original.face)
        }).collect::<Result<Vec<_>>>()?;
        Ok(RefinedCutShell { cut: self, model: target, shell, source_faces })
    }

    fn own_refined_shell(&self) -> Result<RefinedCutShell<'_>> {
        let shell = self.original_shell_id()?;
        let source_faces = self.model.topology().shells[shell].faces.iter()
            .map(|use_| use_.face).collect();
        Ok(RefinedCutShell { cut: self, model: &self.model, shell, source_faces })
    }
}
