//! Signed divergence flux over the actual oriented face uses of sewn shells.
use super::*;
use crate::face_cut::TargetProjection;
use crate::face_domain::FaceDomain;
use nurbs_core::ss_intersection as ss;
use nurbs_core::{interval_eval::Interval as I, surface_flux, trim_domain::Location};

#[path = "flux_cells.rs"]
mod flux_cells;
#[path = "target_arc_cover.rs"]
mod target_arc_cover;
pub(crate) use target_arc_cover::ArcCover;
use flux_cells::Sampling;

pub struct BoundaryFlux {
    pub signed_bounds: [f64; 2],
    pub interior_cells: usize,
    pub unresolved_cells: usize,
}

/// Best common enclosure of all completed grids on the requested axis.
pub struct BoundaryFluxRefinement {
    pub signed_bounds: [f64; 2],
    pub divisions: usize,
    pub tolerance_met: bool,
}

impl PartitionMaterial<'_> {
    /// Refine until the outward-rounded full interval width is within the
    /// requested absolute volume tolerance, or the last allowed grid is used.
    pub fn refine_sewn_boundary_flux(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
        axis: usize,
        origin: f64,
        absolute_width: f64,
        max_divisions: usize,
    ) -> Result<BoundaryFluxRefinement> {
        if !absolute_width.is_finite() || absolute_width <= 0. || !(1..=64).contains(&max_divisions)
        {
            return Err(unresolved("Invalid sewn flux refinement limits"));
        }
        if !origin.is_finite() {
            return Err(unresolved("Invalid sewn flux origin"));
        }
        let target = self.cut.operands()[1].model();
        let height = surface_flux::FluxHeight::from_bilinear(
            &target.faces[self.cut.layout().face].surface,
            axis,
        );
        let mut divisions = 4.min(max_divisions);
        let mut bounds = [f64::NEG_INFINITY, f64::INFINITY];
        loop {
            // Both fields have divergence one. Intersect certified enclosures
            // on the same closed shell and keep the constant-field fallback.
            let fixed = surface_flux::FluxHeight::constant(origin);
            let mut tolerance_met = false;
            for field in std::iter::once(fixed).chain(height) {
                let grid =
                    self.flux_with_height(op, side, axis, field, Sampling::Uniform(divisions))?;
                bounds[0] = bounds[0].max(grid.signed_bounds[0]);
                bounds[1] = bounds[1].min(grid.signed_bounds[1]);
                if bounds[0] > bounds[1] {
                    return Err(unresolved("Inconsistent sewn flux enclosures"));
                }
                if I::point(bounds[1]).sub(I::point(bounds[0]))?.hi <= absolute_width {
                    tolerance_met = true;
                    break;
                }
            }
            if tolerance_met || divisions == max_divisions {
                return Ok(BoundaryFluxRefinement {
                    signed_bounds: bounds,
                    divisions,
                    tolerance_met,
                });
            }
            divisions = (2 * divisions).min(max_divisions);
        }
    }

    /// Bounds include any possible coverage on cells touching an unresolved
    /// trim. They do not imply a requested accuracy or positive volume.
    pub fn sewn_boundary_flux(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
        axis: usize,
        origin: f64,
        divisions: usize,
    ) -> Result<BoundaryFlux> {
        if !origin.is_finite() {
            return Err(unresolved("Invalid sewn flux origin"));
        }
        self.flux_with_height(
            op,
            side,
            axis,
            surface_flux::FluxHeight::constant(origin),
            Sampling::Uniform(divisions),
        )
    }

    /// Allocate a bounded number of rectangle evaluations to each sewn face.
    /// The widest pending enclosure is split first.
    pub fn adaptive_sewn_boundary_flux(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
        axis: usize,
        origin: f64,
        evaluations_per_face: usize,
    ) -> Result<BoundaryFlux> {
        if !origin.is_finite() || axis >= 3 || !(1..=65536).contains(&evaluations_per_face) {
            return Err(unresolved("Invalid adaptive sewn flux limits"));
        }
        let target = self.cut.operands()[1].model();
        let height = surface_flux::FluxHeight::from_bilinear(
            &target.faces[self.cut.layout().face].surface,
            axis,
        )
        .unwrap_or_else(|| surface_flux::FluxHeight::constant(origin));
        self.flux_with_height(
            op,
            side,
            axis,
            height,
            Sampling::Adaptive(evaluations_per_face),
        )
    }

    fn flux_with_height(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
        axis: usize,
        height: surface_flux::FluxHeight,
        sampling: Sampling,
    ) -> Result<BoundaryFlux> {
        if axis >= 3 || matches!(sampling, Sampling::Uniform(n) if !(1..=64).contains(&n)) {
            return Err(unresolved("Invalid sewn boundary flux parameters"));
        }
        let mut sum = I::point(0.);
        let mut interior_cells = 0;
        let mut unresolved_cells = 0;
        let [source_extent, target_extent] = self.cut.operands().map(|solid| {
            let mut extent = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
            for face in &solid.model().faces {
                let bounds = control_bounds(&face.surface)?;
                for k in 0..3 {
                    extent[k][0] = extent[k][0].min(bounds[k][0]);
                    extent[k][1] = extent[k][1].max(bounds[k][1]);
                }
            }
            Ok::<_, Error>(extent)
        });
        let (source_extent, target_extent) = (source_extent?, target_extent?);
        for (i, part) in self.oriented_shells(op, side)?.into_iter().enumerate() {
            let (selection_op, selection_side) = match op {
                BooleanMaterialOp::Xor => (
                    BooleanMaterialOp::Difference,
                    if i == 0 {
                        BooleanSourceSide::First
                    } else {
                        BooleanSourceSide::Second
                    },
                ),
                _ => (op, side),
            };
            // sew_selection stores selected source faces first, then target faces.
            let [source, target] = self.selected(selection_op, selection_side);
            let inside_extents: Vec<_> = source
                .iter()
                .map(|u| self.source_inside[u.face].then_some(target_extent))
                .chain(
                    target
                        .iter()
                        .map(|u| self.target_inside[u.face].then_some(source_extent)),
                )
                .collect();
            let t = &part.topology;
            for shell in &t.shells {
                for u in &shell.faces {
                    let f = &t.faces[u.face];
                    let region = source
                        .get(u.face)
                        .and_then(|original| self.conic_regions.get(&original.face));
                    let layout = self.cut.layout();
                    let target_daughter = u
                        .face
                        .checked_sub(source.len())
                        .map(|i| target[i].face)
                        .filter(|&id| id < layout.topology.faces.len());
                    let mut footprints = Vec::new();
                    if let Some(id) = target_daughter {
                        let daughter = &layout.topology.faces[id];
                        // The exterior carries one hole per separated section. A bounded
                        // daughter's outer walk belongs to exactly one section.
                        let wires = (id != 0)
                            .then_some(daughter.outer)
                            .into_iter()
                            .chain(daughter.holes.iter().copied());
                        for wire in wires {
                            let c = layout.topology.loops[wire]
                                .coedges
                                .first()
                                .ok_or_else(|| unresolved("Empty target section walk"))?;
                            let crate::face_cut::TargetEdge::Section { shell, .. } =
                                &layout.topology.edges[c.edge].curve
                            else {
                                return Err(unresolved("Missing target section owner"));
                            };
                            let placed = layout
                                .sections
                                .iter()
                                .find(|p| p.source_shell == *shell)
                                .ok_or_else(|| unresolved("Missing target section footprint"))?;
                            let outer = id != 0 && wire == daughter.outer;
                            let contour =
                                self.target_root_contour(&layout.topology.loops[wire], &f.surface)?;
                            let cover = target_arc_cover::ArcCover::build(
                                self,
                                &layout.topology.loops[wire],
                                &f.surface,
                            )?;
                            footprints.push((&placed.uv_bounds, outer, contour, cover));
                        }
                    }
                    let domain = if target_daughter.is_some() {
                        let owner = self.cut.operands()[1];
                        Some(FaceDomain::new(
                            owner.model(),
                            layout.face,
                            owner.admission_policy().tolerance_uv,
                        )?)
                    } else if let Some(region) = region {
                        let owner = self.cut.operands()[0];
                        Some(FaceDomain::new(
                            owner.model(),
                            region.parent,
                            owner.admission_policy().tolerance_uv,
                        )?)
                    } else {
                        self.sewn_flux_domain(t, f)?
                    };
                    let s = &f.surface;
                    let mut source_covers = Vec::new();
                    if domain.is_none()
                        && let Some(original) = source.get(u.face)
                    {
                        let daughter = &self.source.faces[original.face];
                        for wire in
                            std::iter::once(daughter.outer).chain(daughter.holes.iter().copied())
                        {
                            let cover = target_arc_cover::ArcCover::source(self, wire, s)?;
                            source_covers.push((wire == daughter.outer, cover));
                        }
                    }
                    let graph = surface_flux::GraphDensity::with_height(s, axis, height);
                    let chart = crate::boolean_robustness::surface_uv_domains(s);
                    let evaluate = |rect: [[f64; 2]; 2]| -> Result<(Location, I)> {
                        let mut location = match &domain {
                            None => Location::Unresolved,
                            Some(d) if d.contains_closed_rectangle(rect) => Location::Inside,
                            Some(d) => d.classify(rect, 256)?.location,
                        };
                        if !source_covers.is_empty() {
                            let query = rect.map(|r| r.map(|v| Q::from_float(v).unwrap()));
                            location = Location::Inside;
                            for (outer, cover) in &source_covers {
                                match cover.as_ref().and_then(|c| c.inside(&query)) {
                                    Some(hit) if hit != *outer => {
                                        location = Location::Outside;
                                        break;
                                    }
                                    None => location = Location::Unresolved,
                                    _ => (),
                                }
                            }
                        }
                        if target_daughter.is_some() {
                            let query = rect.map(|r| r.map(|v| Q::from_float(v).unwrap()));
                            for (bounds, outer, contour, cover) in &footprints {
                                if location == Location::Outside {
                                    break;
                                }
                                let separated = (0..2).any(|k| {
                                    ![s.periodic_u, s.periodic_v][k]
                                        && (query[k][1] < bounds[k][0]
                                            || bounds[k][1] < query[k][0])
                                });
                                let inside = if separated {
                                    Some(false)
                                } else if let Some(hit) =
                                    cover.as_ref().and_then(|c| c.inside(&query))
                                {
                                    Some(hit)
                                } else if s.periodic_u || s.periodic_v {
                                    None
                                } else {
                                    contour.as_ref().and_then(|wire| {
                                        let limits = ss::OriginalSsWindingLimits {
                                            max_segments: 32,
                                            ..Default::default()
                                        };
                                        wire.mixed_winding_box(
                                            &vec![1; wire.edges().len()],
                                            rect,
                                            limits,
                                        )
                                        .ok()
                                        .and_then(
                                            |proof| match proof.winding() {
                                                0 => Some(false),
                                                1 | -1 => Some(true),
                                                _ => None,
                                            },
                                        )
                                    })
                                };
                                match inside {
                                    Some(hit) if hit != *outer => location = Location::Outside,
                                    None => location = Location::Unresolved,
                                    _ => (),
                                }
                            }
                        }
                        if let Some(region) = region {
                            let signs = region.section.rectangle_signs(rect)?;
                            let expected = [region.signs.0, region.signs.1];
                            if (0..2).any(|i| signs[i].is_some_and(|s| s != expected[i])) {
                                location = Location::Outside;
                            } else if signs.contains(&None) && location != Location::Outside {
                                location = Location::Unresolved;
                            }
                        }
                        if location == Location::Outside {
                            return Ok((Location::Outside, I::point(0.)));
                        }
                        // A retained daughter labelled inside the opposite solid
                        // cannot occupy cells strictly outside its closed extent.
                        if location != Location::Inside
                            && let Some(extent) = inside_extents[u.face]
                        {
                            let image = nurbs_core::surface_distance::rectangle_bounds(s, rect)?;
                            if (0..3)
                                .any(|k| image[k][1] < extent[k][0] || extent[k][1] < image[k][0])
                            {
                                return Ok((Location::Outside, I::point(0.)));
                            }
                        }
                        let bound = if let Some(g) = &graph {
                            let (full, clipped) = g.bound_trimmed(rect)?;
                            if location == Location::Inside {
                                full.integral
                            } else {
                                clipped
                            }
                        } else {
                            let full =
                                surface_flux::bound_with_height(s, rect, axis, height, 4096)?
                                    .bound
                                    .ok_or_else(|| unresolved("Sewn flux interval unavailable"))?;
                            if location == Location::Inside {
                                full.integral
                            } else {
                                let width = |p: [f64; 2]| I::point(p[1]).sub(I::point(p[0]));
                                let area = width(rect[0])?.mul(width(rect[1])?)?;
                                let q = area.mul(I::new(
                                    full.density[0].min(0.),
                                    full.density[1].max(0.),
                                )?)?;
                                [q.lo, q.hi]
                            }
                        };
                        Ok((location, I::new(bound[0], bound[1])?))
                    };
                    sampling.visit(chart, evaluate, |(location, q)| {
                        match location {
                            Location::Inside => interior_cells += 1,
                            Location::Outside => return Ok(()),
                            _ => unresolved_cells += 1,
                        }
                        sum = if u.reversed { sum.sub(q)? } else { sum.add(q)? };
                        Ok(())
                    })?;
                }
            }
        }
        Ok(BoundaryFlux {
            signed_bounds: [sum.lo, sum.hi],
            interior_cells,
            unresolved_cells,
        })
    }

    fn target_root_contour(
        &self,
        wire: &Loop<TargetProjection>,
        surface: &crate::Surface,
    ) -> Result<Option<ss::OriginalSsRootWire>> {
        let mut edges = Vec::new();
        for c in &wire.coedges {
            let Some(chain) = self.source_chain(c.edge)? else {
                return Ok(None);
            };
            for i in 0..chain.len() {
                let n = chain[if c.reversed { chain.len() - 1 - i } else { i }];
                let Regular(MixedEdge::Root(root)) = &self.source.edges[n].curve else {
                    return Ok(None);
                };
                if root.curve().source().second() != surface {
                    return Ok(None);
                }
                edges.push(if c.reversed {
                    ss::OriginalSsRootEdge::new(root.end().clone(), root.start().clone())?
                } else {
                    root.clone()
                });
            }
        }
        Ok(ss::OriginalSsRootWire::new(edges).ok())
    }

    fn sewn_flux_domain(
        &self,
        t: &SewnTopology,
        face: &Face<crate::Surface>,
    ) -> Result<Option<FaceDomain>> {
        let s = &face.surface;
        let mut loops = Vec::new();
        for w in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let mut curves = Vec::new();
            for c in &t.loops[w].coedges {
                let SewnProjection::Original { wire, coedge } = c.pcurve else {
                    return Ok(None);
                };
                let curve = match wire {
                    OperandIndex::Source(id) => match &self.source.loops[id].coedges[coedge].pcurve
                    {
                        Regular(MixedPcurve::Rational(curve)) => curve,
                        _ => return Ok(None),
                    },
                    OperandIndex::Target(id) => {
                        match &self.target().loops[id].coedges[coedge].pcurve {
                            TargetProjection::Rim(curve) => curve,
                            _ => return Ok(None),
                        }
                    }
                };
                let mut rational = Coedge::new(c.edge, c.reversed, curve.clone());
                if let Some(trim) = c.trim() {
                    rational = if c.edge_interval().is_some() {
                        rational.with_edge_interval(trim)?
                    } else {
                        rational.with_trim(trim)?
                    };
                }
                curves.extend(crate::face_domain::active_coedge_pcurves(s, &rational)?);
            }
            loops.push(curves);
        }
        if s.periodic_u || s.periodic_v {
            loops = crate::face_domain::project_periodic_pcurves(s, &loops)?;
        }
        Ok(Some(FaceDomain::from_pcurves(
            s,
            &loops,
            self.cut.operands()[0].admission_policy().tolerance_uv,
        )?))
    }
}
