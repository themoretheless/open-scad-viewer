//! Classify the regions of a bounded face cut by an open branch and an oval.
use super::*;

/// Material at a proved witness of one connected region of the bounded face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathRegionMaterial {
    pub region: MixedFaceRegion,
    pub uv: [f64; 2],
    pub inside: bool,
}

pub struct OrientedPathDaughter {
    pub region: MixedFaceRegion,
    pub outer: Vec<OrientedPathBoundaryUse>,
    pub holes: Vec<Vec<OrientedPathBoundaryUse>>,
}

/// All uses refer to the same source rim fragments, path edges and oval wire.
pub struct OrientedPathDaughters<'a> {
    pub contours: OrientedPathFaceContours<'a>,
    pub oval: ss::OriginalSsRootWire,
    pub faces: [OrientedPathDaughter; 3],
}

/// Discover the mixed section on two original bounded faces, subdivide the
/// first shell and return the opposing material for its three new face uses.
pub fn subdivide_face_with_ss_material(
    source: &crate::Model,
    shell: usize,
    face: usize,
    target: &crate::closed_solid::QualifiedClosedSolid,
    opposite_face: usize,
    build: ss::ClosedSSBuildLimits,
    directions: &[[f64; 3]],
    seed_limits: crate::closed_solid::BooleanFaceSeedLimits,
    tolerance_uv: f64,
    max_proposals: usize,
) -> Result<(
    crate::mixed_root_model::MixedBrep,
    [(usize, PathRegionMaterial); 3],
)> {
    let first = source
        .faces
        .get(face)
        .ok_or_else(|| invalid("Missing source face"))?;
    let second = target
        .model()
        .faces
        .get(opposite_face)
        .ok_or_else(|| invalid("Missing opposing face"))?;
    let pair = ss::FiberSources::new(&first.surface, &second.surface)?;
    let owner = ss::discover_regular_ss_components(&pair, build)?;
    let components = owner.proof();
    let ports = components
        .complete_simple_boundary_ports()
        .ok_or_else(|| unproven("Incomplete face boundary census"))?;
    if ports.len() != 2 {
        return Err(unproven("Expected two components in this arrangement"));
    }
    let open = ports
        .iter()
        .position(|p| p.len() == 2)
        .ok_or_else(|| unproven("Missing spanning component"))?;
    if !ports[1 - open].is_empty() {
        return Err(unproven("Expected one interior component"));
    }
    let path = components.oriented_open_path(open, Default::default())?;
    let contours = oriented_path_face_contours(source, face, &path, 0, Default::default())?;
    let labels = contours.classify_material_regions(
        components,
        target,
        directions,
        seed_limits,
        tolerance_uv,
        max_proposals,
    )?;
    let mixed = contours.subdivide_mixed_shell(
        shell,
        &owner,
        build.physical,
        Default::default(),
        Default::default(),
        labels[2].uv,
    )?;
    let ids = [face, source.faces.len(), source.faces.len() + 1];
    Ok((mixed, std::array::from_fn(|i| (ids[i], labels[i]))))
}

impl<'a> OrientedPathFaceContours<'a> {
    pub(crate) fn source_face(&self) -> usize {
        self.source_face
    }

    /// Store the daughter loops on the original carrier in an open patch.
    pub fn into_mixed_patch(
        self,
        owner: &ss::DiscoveredMixedFiberComponents,
        physical: ss::ClosedFiberBranchLimits,
        traversal: ss::ClosedFiberCycleLimits,
        binding: ss::OriginalSsCurveLimits,
        oval_witness: [f64; 2],
    ) -> Result<crate::mixed_root_model::MixedBrep> {
        let daughters =
            self.into_daughter_faces(owner, physical, traversal, binding, oval_witness)?;
        crate::mixed_root_model::store_path_patch(&daughters.contours, &daughters.faces, daughters.oval.edges(), None)
    }
    /// Install all three daughters and both uses of each rim fragment in the source shell.
    pub fn subdivide_mixed_shell(
        self,
        shell: usize,
        owner: &ss::DiscoveredMixedFiberComponents,
        physical: ss::ClosedFiberBranchLimits,
        traversal: ss::ClosedFiberCycleLimits,
        binding: ss::OriginalSsCurveLimits,
        oval_witness: [f64; 2],
    ) -> Result<crate::mixed_root_model::MixedBrep> {
        let daughters =
            self.into_daughter_faces(owner, physical, traversal, binding, oval_witness)?;
        crate::mixed_root_model::store_path_patch(&daughters.contours, &daughters.faces, daughters.oval.edges(), Some(shell))
    }
    /// Split a closed shell along its sole spanning component, retaining
    /// restricted rim curves and replacing the adjacent uses of each rim.
    pub fn subdivide_single_path_shell(
        &self, shell: usize, owner: &ss::DiscoveredMixedFiberComponents,
    ) -> Result<crate::mixed_root_model::MixedBrep> {
        let census = owner.proof();
        let ports = census.complete_simple_boundary_ports()
            .ok_or_else(|| unproven("Incomplete wall section census"))?;
        if ports.len() != 1 || ports[0].len() != 2
            || self.rim.ports[0].owner.component_in(census) != Some(0) {
            return Err(unproven("Wall subdivision requires one spanning path"));
        }
        let daughters: [_; 2] = std::array::from_fn(|i| OrientedPathDaughter {
            region: MixedFaceRegion::OuterWalk(i),
            outer: self.contours[i].clone(),
            holes: Vec::new(),
        });
        crate::mixed_root_model::store_path_patch(self, &daughters, &[], Some(shell))
    }
    pub fn rim(&self) -> &MixedRimPartition<'a, ss::OrientedOpenFiberPath> {
        &self.rim
    }
    pub fn path_edges(&self) -> &[ss::OriginalSsRootEdge] {
        &self.path_edges
    }
    pub fn contours(&self) -> &[Vec<OrientedPathBoundaryUse>; 2] {
        &self.contours
    }

    /// Place a connected interior component in a child by a UV segment to
    /// an uncut rim edge. The entire segment must miss every open-chart root.
    pub fn interior_component_walk(
        &self,
        owner: &ss::QualifiedFiberComponents,
        component: usize,
    ) -> Result<usize> {
        let path = self.rim.ports[0].owner;
        let open = path
            .component_in(owner)
            .ok_or_else(|| unproven("Open path belongs to another census"))?;
        let ports = owner
            .complete_simple_boundary_ports()
            .ok_or_else(|| unproven("Incomplete component boundary census"))?;
        if ports.get(component).is_none_or(|p| !p.is_empty()) || ports[open].len() != 2 {
            return Err(unproven(
                "Expected an interior component and a boundary-to-boundary path",
            ));
        }
        let barriers = self.open_chart_boxes(owner, open)?;
        for &id in &owner.components()[component] {
            let witness = self.chart_uv(owner, id)?;
            if let Some((walk, _, _)) = self.clear_rays(witness, &barriers).first() {
                return Ok(*walk);
            }
        }
        Err(unproven(
            "No certified UV segment from interior component to child rim",
        ))
    }

    /// Bind the selected interior wire to the child rim that contains it.
    pub fn interior_component_wire(
        &self,
        owner: &ss::DiscoveredMixedFiberComponents,
        component: usize,
        physical: ss::ClosedFiberBranchLimits,
        traversal: ss::ClosedFiberCycleLimits,
        binding: ss::OriginalSsCurveLimits,
    ) -> Result<(usize, ss::OriginalSsRootWire)> {
        let walk = self.interior_component_walk(owner.proof(), component)?;
        let wire =
            ss::interior_component_root_wire(owner, component, physical, traversal, binding)?;
        Ok((walk, wire))
    }

    pub(super) fn oval_agrees_with_rim(&self, winding: i32) -> Result<bool> {
        if winding.abs() != 1 {
            return Err(unproven("Expected unit winding for an embedded oval"));
        }
        let support = self.rim.ports[0].support;
        let sides = rectangular_rim_sides(
            self.rim.model,
            self.source_face,
            self.support_domain(support),
        )?;
        let bottom = sides[1][0].ok_or_else(|| unproven("Missing lower V rim"))?;
        let points = &self.rim.model.loops[self.rim.ports[0].wire].coedges[bottom]
            .pcurve
            .control_points;
        let rim_positive = points[0][0] < points[1][0];
        Ok((winding > 0) == rim_positive)
    }

    pub fn into_daughter_faces(
        self,
        owner: &ss::DiscoveredMixedFiberComponents,
        physical: ss::ClosedFiberBranchLimits,
        traversal: ss::ClosedFiberCycleLimits,
        binding: ss::OriginalSsCurveLimits,
        oval_witness: [f64; 2],
    ) -> Result<OrientedPathDaughters<'a>> {
        let census = owner.proof();
        if self.witness_region(census, oval_witness)? != MixedFaceRegion::InteriorCycle {
            return Err(unproven("Expected a witness inside the selected oval"));
        }
        let open = self.rim.ports[0]
            .owner
            .component_in(census)
            .ok_or_else(|| unproven("Missing source path in the component census"))?;
        let (parent, oval) =
            self.interior_component_wire(owner, 1 - open, physical, traversal, binding)?;
        let winding = ss::qualify_original_ss_winding(
            &oval,
            self.rim.ports[0].support,
            oval_witness,
            Default::default(),
        )?
        .winding();
        let agrees_with_rim = self.oval_agrees_with_rim(winding)?;
        let oval_uses = |reversed| {
            (0..oval.edges().len())
                .map(|i| OrientedPathBoundaryUse::Oval {
                    edge: if reversed {
                        oval.edges().len() - 1 - i
                    } else {
                        i
                    },
                    reversed,
                })
                .collect::<Vec<_>>()
        };
        let outer = |i: usize| OrientedPathDaughter {
            region: MixedFaceRegion::OuterWalk(i),
            outer: self.contours[i].clone(),
            holes: if i == parent {
                vec![oval_uses(agrees_with_rim)]
            } else {
                vec![]
            },
        };
        let faces = [
            outer(0),
            outer(1),
            OrientedPathDaughter {
                region: MixedFaceRegion::InteriorCycle,
                outer: oval_uses(!agrees_with_rim),
                holes: vec![],
            },
        ];
        Ok(OrientedPathDaughters {
            contours: self,
            oval,
            faces,
        })
    }

    /// Identify a witness region for a complete open-arc and single-oval
    /// arrangement. Transverse crossings of the oval toggle its interior.
    pub fn witness_region(
        &self,
        owner: &ss::QualifiedFiberComponents,
        uv: [f64; 2],
    ) -> Result<MixedFaceRegion> {
        let path = self.rim.ports[0].owner;
        let open = path
            .component_in(owner)
            .ok_or_else(|| unproven("Unrelated open path census"))?;
        if owner.components().len() != 2 {
            return Err(unproven("Expected one open and one closed component"));
        }
        let oval_walk = self.interior_component_walk(owner, 1 - open)?;
        let support = self.rim.ports[0].support;
        let domain = self.support_domain(support);
        if !(0..2).all(|k| domain[k][0] < uv[k] && uv[k] < domain[k][1]) {
            return Err(unproven("Expected a strict interior UV witness"));
        }
        let barriers = self.open_chart_boxes(owner, open)?;
        for (walk, axis, shore) in self.clear_rays(uv.map(|v| [v; 2]), &barriers) {
            let mut start = uv;
            start[axis] = shore;
            if let Some(n) = owner.simple_iso_segment_crossings(support, start, uv) {
                if n % 2 == 0 {
                    return Ok(MixedFaceRegion::OuterWalk(walk));
                }
                if walk == oval_walk {
                    return Ok(MixedFaceRegion::InteriorCycle);
                }
                return Err(unproven(
                    "Odd crossing count outside the oval's child region",
                ));
            }
        }
        Err(unproven(
            "No transverse witness ray with certified root count",
        ))
    }

    /// Pair the certified UV region with a material decision at the same
    /// source witness using independent ray parity against the complete solid.
    pub fn classify_material_witness(
        &self,
        owner: &ss::QualifiedFiberComponents,
        target: &crate::closed_solid::QualifiedClosedSolid,
        uv: [f64; 2],
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
        tolerance_uv: f64,
    ) -> Result<(MixedFaceRegion, bool)> {
        let region = self.witness_region(owner, uv)?;
        let rational = uv.map(|x| Q::from_float(x).expect("finite in-domain witness"));
        let inside = target
            .classify_face_witness(
                self.rim.model,
                self.source_face,
                &rational,
                directions,
                limits,
                tolerance_uv,
            )?
            .ok_or_else(|| unproven("Material witness outside source face"))?;
        Ok((region, inside))
    }

    /// Classify the complete three-region arrangement against the opposing
    /// solid when every other opposing face is separated by control bounds.
    pub fn classify_material_regions(
        &self,
        owner: &ss::QualifiedFiberComponents,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
        tolerance_uv: f64,
        max_proposals: usize,
    ) -> Result<[PathRegionMaterial; 3]> {
        if !(1..=1024).contains(&max_proposals) {
            return Err(invalid("Invalid region witness budget"));
        }
        let path = self.rim.ports[0].owner;
        let pair = path.ports()[0].source();
        let support = self.rim.ports[0].support;
        let surfaces = [pair.first(), pair.second()];
        let bounds = |surface: &nurbs_core::surface::Surface| {
            let mut box3 = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
            for point in surface.control_points.iter().flatten() {
                for k in 0..3 {
                    box3[k][0] = box3[k][0].min(point[k]);
                    box3[k][1] = box3[k][1].max(point[k]);
                }
            }
            box3
        };
        let source_box = bounds(surfaces[support]);
        let mut matched = 0;
        for (index, face) in target.model().faces.iter().enumerate() {
            if &face.surface == surfaces[1 - support] {
                rectangular_rim_sides(target.model(), index, self.support_domain(1 - support))?;
                matched += 1;
            } else {
                let b = bounds(&face.surface);
                if !(0..3).any(|k| b[k][1] < source_box[k][0] || source_box[k][1] < b[k][0]) {
                    return Err(unproven(
                        "Additional opposing face needs a separation proof",
                    ));
                }
            }
        }
        if matched != 1 {
            return Err(unproven("Expected a unique bounded opposing carrier"));
        }
        // The full original intersection census accounts for the remaining
        // carrier. Parity is constant on each connected open complement region.
        let native = self.support_domain(support);
        let mut labels = [None; 3];
        let mut proposals = 0;
        for level in 1..=10 {
            let steps = 1usize << level;
            for j in 1..steps {
                for i in 1..steps {
                    if i % 2 == 0 && j % 2 == 0 {
                        continue;
                    }
                    if proposals == max_proposals {
                        return Err(unproven("Region witness budget exhausted"));
                    }
                    proposals += 1;
                    let uv = std::array::from_fn(|k| {
                        native[k][0]
                            + (native[k][1] - native[k][0]) * [i, j][k] as f64 / steps as f64
                    });
                    let Ok(region) = self.witness_region(owner, uv) else {
                        continue;
                    };
                    let index = match region {
                        MixedFaceRegion::OuterWalk(w) => w,
                        MixedFaceRegion::InteriorCycle => 2,
                    };
                    if labels[index].is_some() {
                        continue;
                    }
                    let q = uv.map(|v| Q::from_float(v).expect("finite region witness"));
                    let Some(inside) = target.classify_face_witness(
                        self.rim.model,
                        self.source_face,
                        &q,
                        directions,
                        limits,
                        tolerance_uv,
                    )?
                    else {
                        continue;
                    };
                    labels[index] = Some(PathRegionMaterial { region, uv, inside });
                    if let [Some(a), Some(b), Some(c)] = labels {
                        return Ok([a, b, c]);
                    }
                }
            }
        }
        Err(unproven("Missing bounded-face material region witnesses"))
    }

    fn support_domain(&self, support: usize) -> [[f64; 2]; 2] {
        let source = self.rim.ports[0].owner.ports()[0].source();
        let s = [source.first(), source.second()][support];
        [
            [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
            [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
        ]
    }
    fn chart_uv(&self, owner: &ss::QualifiedFiberComponents, id: usize) -> Result<[[f64; 2]; 2]> {
        let k = 2 * self.rim.ports[0].support;
        let b = owner
            .chart_root_bounds(id)
            .ok_or_else(|| unproven("Missing original root bounds"))?;
        Ok([b[k], b[k + 1]])
    }
    fn open_chart_boxes(
        &self,
        owner: &ss::QualifiedFiberComponents,
        open: usize,
    ) -> Result<Vec<[[f64; 2]; 2]>> {
        let k = 1 - self.rim.ports[0].support;
        let source = self.rim.ports[0].owner.ports()[0].source();
        let opposite = [source.first(), source.second()][k];
        if !nurbs_core::surface_injectivity::certify_on_refined(
            opposite,
            self.support_domain(k),
            10000,
            2,
        )?
        .proven
        {
            return Err(unproven("Opposite support injection is unproved"));
        }
        owner.components()[open]
            .iter()
            .map(|&id| self.chart_uv(owner, id))
            .collect()
    }
    fn clear_rays(
        &self,
        witness: [[f64; 2]; 2],
        barriers: &[[[f64; 2]; 2]],
    ) -> Vec<(usize, usize, f64)> {
        let limits = self.support_domain(self.rim.ports[0].support);
        let wire = &self.rim.model.loops[self.rim.ports[0].wire];
        let mut rays = Vec::new();
        for axis in 0..2 {
            for end in 0..2 {
                let shore = limits[axis][end];
                let mut ray = witness;
                ray[axis][end] = shore;
                if barriers
                    .iter()
                    .any(|b| (0..2).all(|k| ray[k][0] <= b[k][1] && b[k][0] <= ray[k][1]))
                {
                    continue;
                }
                for (walk, fragments) in self.rim.walks.iter().enumerate() {
                    if fragments.iter().any(|part| {
                        self.rim.ports.iter().all(|p| p.coedge != part.coedge)
                            && wire.coedges[part.coedge]
                                .pcurve
                                .control_points
                                .iter()
                                .all(|p| p[axis] == shore)
                    }) {
                        rays.push((walk, axis, shore));
                    }
                }
            }
        }
        rays
    }
}
