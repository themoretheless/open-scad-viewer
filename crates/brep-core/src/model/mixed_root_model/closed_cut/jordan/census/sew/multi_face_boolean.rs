use super::*;

pub(super) fn classify_uncut_faces(
    solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
    is_cut: impl Fn(usize) -> bool,
    tolerance_uv: f64,
    operation: crate::closed_solid::BooleanMaterialOp,
    role: crate::closed_solid::BooleanSourceSide,
    directions: &[[f64; 3]],
    material: CutMaterialLimits,
    max_carrier_cells: &mut usize,
) -> Result<Vec<brep_topology::FaceUse>> {
    use crate::closed_solid::{BooleanFaceDisposition, qualify_surface_material_box};

    let [source, opposing] = solids;
    let mut uncut = Vec::new();
    for (id, face) in source.model().faces.iter().enumerate() {
        if is_cut(id) {
            continue;
        }
        let domain = crate::face_domain::FaceDomain::new(
            source.model(),
            id,
            tolerance_uv,
        )?;
        let s = &face.surface;
        let cover = finite_face_cover(source.model(), id)?;
        let mut pending = vec![cover];
        let mut disposition = None;
        while let Some(mut cell) = pending.pop() {
            *max_carrier_cells = max_carrier_cells.checked_sub(1)
                .ok_or_else(|| unproved("Boolean carrier cover exhausted"))?;
            if domain.classify(cell, material.boolean.domain_cells)?.location == Location::Outside {
                continue;
            }
            let cell_disposition = qualify_surface_material_box(
                opposing, s, cell, directions, material.boolean.material,
            ).ok().map(|proof| operation.face_disposition(role, proof.inside()));
            if let Some(current) = cell_disposition {
                if disposition.is_some_and(|prior| prior != current) {
                    return Err(unproved("Uncut Boolean face has no proved uniform disposition"));
                }
                disposition = Some(current);
                continue;
            }
            let (axis, mid, _) = cell.iter().zip(cover).enumerate()
                .filter_map(|(axis, (&[lo, hi], [start, end]))| {
                    let mid = lo * 0.5 + hi * 0.5;
                    (lo < mid && mid < hi).then_some((axis, mid, (hi - lo) / (end - start)))
                })
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .ok_or_else(|| unproved("Boolean carrier material remains unresolved"))?;
            let mut right = cell;
            cell[axis][1] = mid;
            right[axis][0] = mid;
            pending.extend([right, cell]);
        }
        match disposition {
            Some(BooleanFaceDisposition::Discard) => (),
            Some(BooleanFaceDisposition::Keep | BooleanFaceDisposition::Reverse) => {
                let mut uses = source.model().shells.iter()
                    .flat_map(|shell| &shell.faces).filter(|use_| use_.face == id);
                let use_ = uses.next().filter(|_| uses.next().is_none())
                    .ok_or_else(|| unproved("Uncut Boolean face needs one source material use"))?;
                uncut.push(brep_topology::FaceUse {
                    face: id,
                    reversed: use_.reversed ^ (disposition == Some(BooleanFaceDisposition::Reverse)),
                });
            }
            None => return Err(unproved("Uncut Boolean face has no covered material domain")),
        }
    }
    Ok(uncut)
}

pub(super) fn boolean_containment_limits(
    tolerance_uv: f64,
    volume: RootBoundaryVolumeLimits,
) -> RootMaterialBoxLimits {
    RootMaterialBoxLimits {
        point: RootSolidPointLimits {
            tolerance_uv,
            arc_subdivisions: volume.arc_subdivisions,
            band_queries: volume.band_queries,
            winding_queries: volume.winding_queries,
            winding: volume.winding,
            geometry: volume.geometry,
            ..Default::default()
        },
        ..Default::default()
    }
}

impl QualifiedInteriorSsCensus {
    /// Search face pairs and publish only an independently admitted Boolean.
    /// A successful pair must account for all other faces on both operands.
    pub fn assemble_closed_ss_boolean_between(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        tolerance_mm: f64,
        limits: ClosedSsBooleanLimits,
    ) -> Result<(Arc<Self>, MixedBrep, [f64; 2])> {
        let (mut censuses, body, volume) = Self::search_closed_ss_boolean(
            solids, operation, directions, tolerance_mm, limits, false,
        )?;
        let census = censuses.pop().ok_or_else(|| unproved("Missing closed SS Boolean census"))?;
        Ok((census, body, volume))
    }

    /// Discover original-face SS cuts and try a joint material assembly when
    /// no individual pair accounts for the full Boolean.
    pub fn assemble_closed_ss_network_boolean_between(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        tolerance_mm: f64,
        limits: ClosedSsBooleanLimits,
    ) -> Result<(Vec<Arc<Self>>, MixedBrep, [f64; 2])> {
        Self::search_closed_ss_boolean(solids, operation, directions, tolerance_mm, limits, true)
    }

    fn search_closed_ss_boolean(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        tolerance_mm: f64,
        limits: ClosedSsBooleanLimits,
        allow_network: bool,
    ) -> Result<(Vec<Arc<Self>>, MixedBrep, [f64; 2])> {
        let mut first_failure = None;
        let mut network_failure = None;
        let mut censuses = Vec::new();
        for [a, b] in overlapping_face_pairs(solids, limits.max_pair_attempts)? {
            let attempt = match Self::discover_closed_branches(
                [(solids[0], a), (solids[1], b)], limits.census,
            ) {
                Ok(census) => {
                    let census = Arc::new(census);
                    match census.assemble_automatic_paired_boolean(
                        operation, directions, tolerance_mm, limits.material,
                        limits.arrangement, limits.volume, limits.max_carrier_cells,
                        limits.cells_per_support,
                    ) {
                        Ok((body, volume)) => return Ok((vec![census], body, volume)),
                        Err(error) => {
                            if allow_network {
                                censuses.push(census);
                                if censuses.len() > 1 {
                                    match Self::assemble_multi_face_boolean(
                                        solids, &censuses, operation, directions, tolerance_mm, limits,
                                    ) {
                                        Ok((body, volume)) => return Ok((censuses, body, volume)),
                                        Err(error) => network_failure = Some(error),
                                    }
                                }
                            }
                            error
                        }
                    }
                }
                Err(error) => error,
            };
            first_failure.get_or_insert_with(|| {
                unproved(&format!("Closed SS Boolean face pair [{a}, {b}]: {}", attempt.message))
            });
        }
        Err(network_failure.or(first_failure)
            .unwrap_or_else(|| unproved("No overlapping face pair qualified for closed SS Boolean")))
    }

    /// Assemble the boundary of a Boolean from a network of certified closed
    /// cuts. Unmatched cut-face pairs must be separated.
    pub fn sew_multi_face_boolean(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        censuses: &[Arc<Self>],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        tolerance_mm: f64,
        limits: ClosedSsBooleanLimits,
    ) -> Result<MixedBrep> {
        if operation == crate::closed_solid::BooleanMaterialOp::Xor {
            return Err(unproved("Use material body assembly for multi-face XOR"));
        }
        let [(a, first), (b, second)] =
            Self::select_multi_face_boolean(solids, censuses, operation, directions, limits)?;
        patch_shells::sew_selected_shells(
            [(a.topology(), first), (b.topology(), second)], tolerance_mm,
        )
    }

    fn select_multi_face_boolean(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        censuses: &[Arc<Self>],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        limits: ClosedSsBooleanLimits,
    ) -> Result<[(MixedBrep, Vec<brep_topology::FaceUse>); 2]> {
        use crate::closed_solid::BooleanSourceSide;
        if censuses.is_empty() || !(1..=16384).contains(&limits.cells_per_support)
            || !(1..=16384).contains(&limits.max_carrier_cells)
        {
            return Err(unproved("Multi-face Boolean requires cuts and bounded material search"));
        }
        let mut groups = [std::collections::BTreeMap::new(), std::collections::BTreeMap::new()];
        let mut matched = std::collections::BTreeSet::new();
        for census in censuses {
            let parents = [census.parent(0)?, census.parent(1)?];
            let pair = parents.map(|cut| cut.face);
            if !matched.insert(pair) {
                return Err(unproved("Duplicate complete census for one face pair"));
            }
            for (side, cut) in parents.into_iter().enumerate() {
                if !std::ptr::eq(cut.source.model(), solids[side].model()) {
                    return Err(unproved("Multi-face Boolean cut operands do not match"));
                }
                groups[side].entry(cut.face).or_insert_with(Vec::new)
                    .extend(census.loops.iter().map(|component| (&component.cuts[side], side)));
            }
        }
        // Cut-face pairs that were never censused together must stay apart. Loops of
        // matched pairs sharing one face are subdivided jointly below, and a crossing
        // pair of them receives the arrangement regions of their shared vertices.
        let faces = groups.each_ref().map(|group| group.keys().copied().collect::<Vec<_>>());
        let tolerance_uv = censuses.iter().flat_map(|census| &census.loops[0].cuts)
            .map(|cut| cut.limits.tolerance_uv).fold(f64::INFINITY, f64::min);
        let bounds = std::array::from_fn::<Vec<_>, 2, _>(|side| {
            faces[side].iter().map(|&face| {
                finite_face_world_bounds(solids[side].model(), face)
            }).collect()
        });
        let mut budget = limits.max_carrier_cells;
        let mut domain_budget = limits.material.boolean.domain_cells;
        for (i, first) in bounds[0].iter().enumerate() {
            for (j, second) in bounds[1].iter().enumerate() {
                let indices = [faces[0][i], faces[1][j]];
                if matched.contains(&indices) || bounds_separated(first, second) {
                    continue;
                }
                let models = solids.map(|solid| solid.model());
                let [a, b] = std::array::from_fn::<_, 2, _>(|side| {
                    &models[side].faces[indices[side]].surface
                });
                use nurbs_core::surface_contact_search as contact;
                if budget == 0 {
                    return Err(unproved("Cut-face separation work exhausted"));
                }
                let report = if [a, b].iter().any(|s| s.periodic_u || s.periodic_v) {
                    let covers = [
                        finite_face_cover(models[0], indices[0])?,
                        finite_face_cover(models[1], indices[1])?,
                    ];
                    contact::search_chart_rectangles(a, b, covers, budget)?
                } else {
                    if domain_budget == 0 {
                        return Err(unproved("Cut-face trim separation work exhausted"));
                    }
                    let first = crate::face_domain::FaceDomain::new(
                        models[0], indices[0], tolerance_uv,
                    )?;
                    let second = crate::face_domain::FaceDomain::new(
                        models[1], indices[1], tolerance_uv,
                    )?;
                    contact::search_trimmed_with_control_hulls(
                        a, b, [&first.region, &second.region], budget, domain_budget,
                    )?
                };
                if !report.absence_proven {
                    return Err(unproved(&format!(
                        "Unmatched cut-face pair {indices:?} has no complete separation proof"
                    )));
                }
                budget -= report.cells;
                domain_budget -= report.domain_cells;
            }
        }
        let [(a, a_layouts), (b, b_layouts)] = [
            Self::build_network_face_layout(solids[0], &groups[0], limits.arrangement[0])?,
            Self::build_network_face_layout(solids[1], &groups[1], limits.arrangement[1])?,
        ];
        let mut selected = [Vec::new(), Vec::new()];
        for (side, (role, layouts)) in [
            (BooleanSourceSide::First, a_layouts),
            (BooleanSourceSide::Second, b_layouts),
        ].into_iter().enumerate() {
            selected[side] = classify_uncut_faces(
                [solids[side], solids[1 - side]], |face| groups[side].contains_key(&face),
                tolerance_uv, operation, role, directions, limits.material, &mut budget,
            )?;
            for ((&face, cuts), regions) in groups[side].iter().zip(layouts) {
                selected[side].extend(arrangement::discover_network_face_material(
                    crate::closed_solid::BooleanFace { solids, operation, side: role, face },
                    side, cuts, &regions, directions, limits.material, limits.cells_per_support,
                )?);
            }
        }
        let [first, second] = selected;
        Ok([(a, first), (b, second)])
    }

    /// Assemble and validate material bodies from a certified multi-face cut network.
    pub fn assemble_multi_face_boolean(
        solids: [&crate::closed_solid::QualifiedClosedSolid; 2],
        censuses: &[Arc<Self>],
        operation: crate::closed_solid::BooleanMaterialOp,
        directions: &[[f64; 3]],
        tolerance_mm: f64,
        limits: ClosedSsBooleanLimits,
    ) -> Result<(MixedBrep, [f64; 2])> {
        let tolerance_uv = censuses.iter().flat_map(|census| &census.loops[0].cuts)
            .map(|cut| cut.limits.tolerance_uv)
            .fold(f64::INFINITY, f64::min);
        let containment = boolean_containment_limits(tolerance_uv, limits.volume);
        if operation != crate::closed_solid::BooleanMaterialOp::Xor {
            let boundary = Self::sew_multi_face_boolean(
                solids, censuses, operation, directions, tolerance_mm, limits,
            )?;
            return patch_shells::admit_disjoint_boolean_shells(
                boundary, directions, containment, limits.volume,
            );
        }

        let layouts = Self::select_multi_face_boolean(solids, censuses, operation, directions, limits)?;
        let mut halves = std::array::from_fn::<_, 2, _>(|_| [Vec::new(), Vec::new()]);
        for (side, (layout, selected)) in layouts.iter().enumerate() {
            let mut normals = vec![None; layout.topology().faces.len()];
            for use_ in layout.topology().shells.iter().flat_map(|shell| &shell.faces) {
                normals[use_.face] = Some(use_.reversed);
            }
            for face in selected {
                let original = normals[face.face]
                    .ok_or_else(|| unproved("XOR face has no original material orientation"))?;
                halves[side ^ usize::from(face.reversed != original)][side].push(face.clone());
            }
        }
        let [a, b] = layouts.each_ref().map(|(layout, _)| layout.topology());
        let volume = RootBoundaryVolumeLimits {
            absolute_error: limits.volume.absolute_error / 2.1,
            ..limits.volume
        };
        let admit = |[first, second]: [Vec<brep_topology::FaceUse>; 2]| {
            let boundary = patch_shells::sew_selected_shells(
                [(a, first), (b, second)], tolerance_mm,
            )?;
            patch_shells::admit_disjoint_boolean_shells(boundary, directions, containment, volume)
        };
        let [first, second] = halves;
        patch_shells::combine_boolean_differences(admit(first)?, admit(second)?, limits.volume)
    }
}
