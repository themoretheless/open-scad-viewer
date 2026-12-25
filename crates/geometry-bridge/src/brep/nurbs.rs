use super::*;

mod trim_sheet;
pub use trim_sheet::*;

mod trim_measure;
pub use trim_measure::*;

mod trim_density;
pub use trim_density::*;


pub fn nurbs(model: &brep_core::Model, segments: usize) -> Result<Tessellation> {
    nurbs_with_freeform_note(model, segments, FreeformTessNote::SampledUncertified)
}

/// Display-only tessellation: structural validation instead of the full
/// sampled agreement, because the emitted mesh is an estimate and its boundary
/// incidence is verified before it is returned. A part that is too large for the
/// triangle budget at `segments` is shown with fewer.
pub fn nurbs_structural(model: &brep_core::Model, segments: usize) -> Result<Tessellation> {
    let mut coarser = segments;
    loop {
        match nurbs_with_schedule_structural(model, coarser, FreeformTessNote::SampledUncertified, true) {
            Err(error) if error.code == OVER_BUDGET && coarser > 3 => coarser = (coarser * 3 / 4).max(3),
            result => return result,
        }
    }
}

pub(super) fn nurbs_with_freeform_note(
    model: &brep_core::Model,
    segments: usize,
    freeform_note: FreeformTessNote,
) -> Result<Tessellation> {
    nurbs_with_schedule(model, segments, freeform_note, true)
}
pub(super) fn nurbs_with_schedule(
    model: &brep_core::Model,
    segments: usize,
    freeform_note: FreeformTessNote,
    reduce_linear_rulings: bool,
) -> Result<Tessellation> {
    model.validate()?;
    nurbs_with_schedule_validated(model, segments, freeform_note, reduce_linear_rulings)
}

/// Display tessellation for a caller that validated the model itself
/// ([`brep_core::Model::validate_structural`]): the emitted display mesh is an
/// estimate whose boundary incidence is still verified below, so the sampled
/// pcurve/surface agreement is not re-derived here.
pub(super) fn nurbs_with_schedule_structural(
    model: &brep_core::Model,
    segments: usize,
    freeform_note: FreeformTessNote,
    reduce_linear_rulings: bool,
) -> Result<Tessellation> {
    model.validate_structural()?;
    nurbs_with_schedule_validated(model, segments, freeform_note, reduce_linear_rulings)
}

fn nurbs_with_schedule_validated(
    model: &brep_core::Model,
    segments: usize,
    freeform_note: FreeformTessNote,
    reduce_linear_rulings: bool,
) -> Result<Tessellation> {
    if !(1..=32).contains(&segments) {
        return Err(input("B-rep tessellation segments must be 1..32"));
    }
    let registry = EdgeSamplingRegistry::new(model, segments, reduce_linear_rulings)?;
    emit(model, segments, freeform_note, reduce_linear_rulings, registry, false)
}

/// Bound only the shared edge polylines. Retain the sampled interior note.
pub fn nurbs_bounded_edges(
    model: &brep_core::Model, segments: usize, tolerance_mm: f64, max_cells: usize,
) -> Result<(Tessellation, brep_core::body_analysis::edge_chords::ChordPlan)> {
    if !(1..=32).contains(&segments) {
        return Err(input("B-rep tessellation segments must be 1..32"));
    }
    model.validate()?;
    let (registry, plan) = EdgeSamplingRegistry::bounded(model, segments, tolerance_mm, max_cells)?;
    let mesh = emit(model, segments, FreeformTessNote::SampledUncertified, true, registry, true)?;
    Ok((mesh, plan))
}

fn emit(
    model: &brep_core::Model,
    segments: usize,
    freeform_note: FreeformTessNote,
    reduce_linear_rulings: bool,
    mut registry: EdgeSamplingRegistry,
    bounded_edges: bool,
) -> Result<Tessellation> {
    let mut face_ids = Vec::new();
    let mut closed_triangles = Vec::new();
    let owners = BoundaryOwners::new(model);
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            let at_face = |stage: &str, error: nurbs_core::Error| {
                nurbs_core::Error::new(error.code, format!("Face {} {stage}: {}", use_.face, error.message))
            };
            let outer = registry.sample_wire(model, face, face.outer)
                .map_err(|error| at_face("boundary", error))?;
            let holes = face
                .holes
                .iter()
                .map(|&wire| registry.sample_wire(model, face, wire))
                .collect::<Result<Vec<_>>>()
                .map_err(|error| at_face("boundary", error))?;
            let fill = || {
                let authored = bounded_edges.then(|| {
                    std::iter::once(face.outer).chain(face.holes.iter().copied())
                        .map(|i| model.loops[i].coedges.len()).sum()
                });
                triangulate_boundary(&outer, &holes, authored, use_.face, &owners)
                    .map_err(|error| at_face("triangulation", error))
            };
            let built = if is_affine_plane(&face.surface, model.tolerance_mm) {
                fill()?
            } else if let Some(rectangular) = rectangular_face(model, face, segments, &registry)? {
                rectangular
            } else if let Some(quarter) = quarter_disk_face(model, face, segments, &registry)? {
                quarter
            } else {
                clamp_interior_to_trims(
                    model,
                    face,
                    refine_trimmed_face(face, fill()?, segments)
                        .map_err(|error| {
                            at_face("refinement", error)
                        })?,
                )?
            };
            registry.append(model, use_, built, &mut face_ids, reduce_linear_rulings)?;
            closed_triangles.resize(face_ids.len(), shell.closed);
        }
    }
    registry.verify_boundary_uses(model, &face_ids)?;
    let topology_face_ids = face_ids
        .iter()
        .map(|&face| model.1.faces[face].to_string())
        .collect();
    let freeform_faces = model
        .faces
        .iter()
        .any(|f| f.surface.degree_u > 1 || f.surface.degree_v > 1);
    let note = if freeform_faces {
        freeform_note
    } else {
        FreeformTessNote::None
    };
    let mut result = finish_indexed_mode(
        registry.mesh,
        face_ids,
        Some(topology_face_ids),
        !model.shells.is_empty() && model.shells.iter().all(|s| s.closed),
        note,
    )?;
    result.closed_triangles = Some(closed_triangles);
    if let Some(certificate) = &mut result.certificate {
        certificate.shell_count = model.shells.len();
    }
    Ok(result)
}

/// Certified finite tessellation. Shared-edge registry incidence supplies
/// no-crack/orientation proof; curved deviation is selected from closed-form
/// sphere/cone/torus/cylinder bounds, or for general NURBS faces (variable
/// weights, lofts, curved sweeps) from per-cell bounds on the emitted mesh.
pub fn certified_nurbs(
    model: &brep_core::Model,
    chord_tolerance_mm: f64,
    max_triangles: usize,
) -> Result<CertifiedTessellation> {
    use brep_core::predicate_evidence::{compose_predicate_evidence, PredicateEvidence};
    if !(chord_tolerance_mm.is_finite() && chord_tolerance_mm > 0.)
        || !(12..=20_000).contains(&max_triangles)
    {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_OPTIONS_INVALID",
            "Chord tolerance must be positive and triangle budget 12..20000",
        ));
    }
    model.validate()?;
    let audit = brep_core::solid_audit::audit_solid(model)?;
    // A bound on the coarse regular grid suggests a subdivision count.
    // A refusal on one grid is local: a C0 knot may land exactly on a finer
    // grid line. Keep the first typed error only when all counts refuse.
    fn probe(
        model: &brep_core::Model,
        segments: usize,
        search: &mut crate::brep::certified_general::CertifiedSearchState,
        errors: &mut std::collections::BTreeMap<usize, nurbs_core::Error>,
        certified_any: &mut bool,
    ) -> Option<(f64, &'static str)> {
        match crate::brep::certified_general::certified_deviation_with_state(
            model,
            segments,
            search,
            true,
        ) {
            Ok(pair) => {
                *certified_any = true;
                Some(pair)
            }
            Err(error) => {
                errors.entry(segments).or_insert(error);
                None
            }
        }
    }
    let mut search = crate::brep::certified_general::CertifiedSearchState::default();
    let mut errors: std::collections::BTreeMap<usize, nurbs_core::Error> =
        std::collections::BTreeMap::new();
    let mut certified_any = false;
    let mut chosen: Option<(usize, f64, &'static str)> = None;
    let mut refused = false;
    if let Some((deviation, capability)) = probe(
        model,
        1,
        &mut search,
        &mut errors,
        &mut certified_any,
    ) {
        if deviation <= chord_tolerance_mm {
            chosen = Some((1, deviation, capability));
        } else {
            let scale = deviation / chord_tolerance_mm;
            let estimate = if scale.is_finite() && scale > 0. {
                ((scale.sqrt().ceil()) as usize).clamp(2, 32)
            } else {
                2
            };
            let mut candidate = estimate;
            let mut last_failing = 1usize;
            while chosen.is_none() && !refused {
                if candidate > 32 {
                    // The scaling predicts a count beyond the finite budget;
                    // the last count is still probed exactly.
                    if last_failing >= 32 {
                        break;
                    }
                    candidate = 32;
                }
                match probe(model, candidate, &mut search, &mut errors, &mut certified_any) {
                    None => refused = true,
                    Some((deviation, capability)) if deviation <= chord_tolerance_mm => {
                        chosen = Some((candidate, deviation, capability));
                        // The bound decreases with the count, so the minimal
                        // passing count is found by walking down while passing.
                        let mut lower = candidate;
                        while lower > 1 && !refused {
                            let previous = lower - 1;
                            match probe(
                                model,
                                previous,
                                &mut search,
                                &mut errors,
                                &mut certified_any,
                            ) {
                                None => refused = true,
                                Some((deviation, capability))
                                    if deviation <= chord_tolerance_mm =>
                                {
                                    lower = previous;
                                    chosen = Some((previous, deviation, capability));
                                }
                                Some(_) => break,
                            }
                        }
                    }
                    Some((deviation, _)) => {
                        last_failing = candidate;
                        let ratio = (deviation / chord_tolerance_mm).sqrt().ceil();
                        let jump = if ratio.is_finite() && ratio >= 1. {
                            ((candidate as f64) * ratio).ceil() as usize
                        } else {
                            candidate + 1
                        };
                        candidate = jump.max(candidate + 1);
                    }
                }
            }
        }
    } else {
        refused = true;
    }
    if refused {
        // The first count has already been classified. A successful bound
        // obtained before a refused lower count remains available.
        let last = chosen.map_or(32, |(n, _, _)| n - 1);
        for segments in 2..=last {
            if errors.contains_key(&segments) {
                continue;
            }
            if let Some((deviation, capability)) =
                probe(model, segments, &mut search, &mut errors, &mut certified_any)
                && deviation <= chord_tolerance_mm
            {
                chosen = Some((segments, deviation, capability));
                break;
            }
        }
    }
    let first_error = errors.into_iter().next().map(|(_, error)| error);
    let segments = match (chosen, certified_any, first_error) {
        (Some((segments, _, _)), _, _) => segments,
        (None, false, Some(error)) => return Err(error),
        _ => return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_BUDGET_EXHAUSTED",
            "Requested two-sided deviation needs more than 32 subdivisions per patch, or a shell is outside the certified finite matrix",
        )),
    };
    let (deviation, capability) = match chosen {
        Some((_, deviation, capability)) => (deviation, capability),
        None => certified_deviation(model, segments)?,
    };
    let tessellation =
        nurbs_with_schedule(model, segments, FreeformTessNote::SampledUncertified, false)?;
    if tessellation.built.mesh.indices.len() / 3 > max_triangles {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_BUDGET_EXHAUSTED",
            "Certified tessellation exceeded its triangle budget",
        ));
    }
    let certificate = tessellation.certificate.as_ref().ok_or_else(|| {
        nurbs_core::Error::new(
            "BREP_CERTIFIED_TESSELLATION_REFUSED",
            "Tessellation did not publish incidence coverage",
        )
    })?;
    let naming_complete = model.persistent_naming_complete()
        && model.1.faces.len() == model.faces.len()
        && model.1.edges.len() == model.edges.len();
    if !certificate.complete
        || !certificate.closed_shells
        || !tessellation.built.report.closed
        || !naming_complete
    {
        return Err(nurbs_core::Error::new(
            "BREP_CERTIFIED_TESSELLATION_REFUSED",
            "Coverage, audit, ChangeSet, or naming evidence is incomplete",
        ));
    }
    let context = model.tolerance_context()?;
    let evidence = compose_predicate_evidence(
        &context,
        [
            // The analytic sagitta is recorded separately as the two-sided
            // tessellation enclosure. Predicate evidence binds exact authored
            // edge correspondence to the model tolerance context.
            PredicateEvidence::positional(&context, 0., chord_tolerance_mm)?,
            PredicateEvidence::topology_preservation(
                &context,
                "shared-edge identity, orientation, and no T-junction coverage",
                true,
            )?,
        ],
    )?;
    Ok(CertifiedTessellation {
        capability,
        context: context.spec_identity(),
        surface_to_mesh_deviation_mm: deviation,
        mesh_to_surface_deviation_mm: deviation,
        audit,
        evidence,
        change_set: model.1.change_set.clone(),
        naming_complete,
        max_triangles,
        subdivisions_per_patch: segments,
        tessellation,
    })
}

/// Certified freeform tessellation finite cell: equal-weight clamped Bezier
/// shells with Bernstein second-difference deviation (capability /1).
pub fn certified_freeform_nurbs(
    model: &brep_core::Model,
    chord_tolerance_mm: f64,
    max_triangles: usize,
) -> Result<CertifiedTessellation> {
    use brep_core::predicate_evidence::{compose_predicate_evidence, PredicateEvidence};
    if !(chord_tolerance_mm.is_finite() && chord_tolerance_mm > 0.)
        || !(12..=20_000).contains(&max_triangles)
    {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_OPTIONS_INVALID",
            "Chord tolerance must be positive and triangle budget 12..20000",
        ));
    }
    model.validate()?;
    let audit = brep_core::solid_audit::audit_solid(model)?;
    // The coarsest count is a hard admission check; its bound is reused when it
    // already meets the tolerance, and the chosen count's bound is not
    // re-derived after the search (the analysis is deterministic).
    let first = brep_core::analysis::certified_freeform_tessellation_deviation(model, 1)?;
    let mut chosen = (first <= chord_tolerance_mm).then_some((1, first));
    for segments in 2..=32 {
        if chosen.is_some() {
            break;
        }
        if let Ok(deviation) =
            brep_core::analysis::certified_freeform_tessellation_deviation(model, segments)
            && deviation <= chord_tolerance_mm
        {
            chosen = Some((segments, deviation));
        }
    }
    let (segments, deviation) = chosen.ok_or_else(|| {
        nurbs_core::Error::new(
            "BREP_TESSELLATION_BUDGET_EXHAUSTED",
            "Requested freeform Bernstein deviation needs more than 32 subdivisions per patch",
        )
    })?;
    let tessellation =
        nurbs_with_freeform_note(model, segments, FreeformTessNote::BernsteinCertified)?;
    if tessellation.built.mesh.indices.len() / 3 > max_triangles {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_BUDGET_EXHAUSTED",
            "Certified freeform tessellation exceeded its triangle budget",
        ));
    }
    let certificate = tessellation.certificate.as_ref().ok_or_else(|| {
        nurbs_core::Error::new(
            "BREP_CERTIFIED_TESSELLATION_REFUSED",
            "Tessellation did not publish incidence coverage",
        )
    })?;
    let naming_complete = model.persistent_naming_complete()
        && model.1.faces.len() == model.faces.len()
        && model.1.edges.len() == model.edges.len();
    if !certificate.complete
        || !certificate.closed_shells
        || !tessellation.built.report.closed
        || !naming_complete
    {
        return Err(nurbs_core::Error::new(
            "BREP_CERTIFIED_TESSELLATION_REFUSED",
            "Coverage, audit, ChangeSet, or naming evidence is incomplete",
        ));
    }
    let context = model.tolerance_context()?;
    let evidence = compose_predicate_evidence(
        &context,
        [
            PredicateEvidence::positional(&context, 0., chord_tolerance_mm)?,
            PredicateEvidence::topology_preservation(
                &context,
                "shared-edge identity, orientation, and Bernstein freeform deviation",
                true,
            )?,
        ],
    )?;
    Ok(CertifiedTessellation {
        capability: FREEFORM_TESSELLATION_CAPABILITY,
        context: context.spec_identity(),
        surface_to_mesh_deviation_mm: deviation,
        mesh_to_surface_deviation_mm: deviation,
        audit,
        evidence,
        change_set: model.1.change_set.clone(),
        naming_complete,
        max_triangles,
        subdivisions_per_patch: segments,
        tessellation,
    })
}
mod rectangular_grid;
pub(super) use rectangular_grid::rectangular_face;

pub(super) fn quarter_disk_face(
    model: &brep_core::Model,
    face: &brep_core::Face,
    segments: usize,
    registry: &EdgeSamplingRegistry,
) -> Result<Option<FaceMesh>> {
    let coedges = &model.loops[face.outer].coedges;
    if !face.holes.is_empty() || coedges.len() != 3 {
        return Ok(None);
    }
    let a = &coedges[0].pcurve;
    let arc = &coedges[1].pcurve;
    let b = &coedges[2].pcurve;
    let bezier = |c: &Curve| {
        let [low, high] = c.domain();
        c.knots[..=c.degree].iter().all(|k| *k == low)
            && c.knots[c.control_points.len()..].iter().all(|k| *k == high)
    };
    let straight = |c: &Curve, points: &[Vec<f64>]| {
        bezier(c) && c.degree == 1 && c.control_points == points && c.weights[0] == c.weights[1]
    };
    let quarter = straight(a, &[vec![0., 0.], vec![1., 0.]])
        && straight(b, &[vec![0., 1.], vec![0., 0.]])
        && bezier(arc)
        && arc.degree == 2
        && arc.control_points == vec![vec![1., 0.], vec![1., 1.], vec![0., 1.]]
        // The sphere's exact binary rational traversal has a different
        // parameter speed from the symmetric quarter arc. Both trace the
        // same quarter circle; evaluate the authored curve below so the
        // interior grid retains its shared edge sample schedule.
        && (arc.weights == vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.]
            || arc.weights == vec![1., 1., 2.]);
    if !quarter {
        return Ok(None);
    }
    if coedges.iter().any(|c| registry.divisions(c) != segments || registry.nonuniform(c)) {
        return Err(input("Quarter-disk edge schedules disagree"));
    }
    let mut out = FaceMesh {
        uv: vec![[0., 0.]],
        shared: vec![Some(registry.position(&coedges[0], 0)?)],
        triangles: vec![],
    };
    let [low, high] = arc.domain();
    let arc = nurbs_core::curve::CurveSampler::new(arc)?;
    for row in 1..=segments {
        for column in 0..=segments {
            let p = arc.point2(low + (high - low) * column as f64 / segments as f64)?;
            let radius = row as f64 / segments as f64;
            out.uv.push([p[0] * radius, p[1] * radius]);
            out.shared.push(if row == segments {
                Some(registry.position(&coedges[1], column)?)
            } else if column == 0 {
                Some(registry.position(&coedges[0], row)?)
            } else if column == segments {
                Some(registry.position(&coedges[2], segments - row)?)
            } else {
                None
            });
        }
    }
    for j in 0..segments {
        out.triangles.push([0, 1 + j, 2 + j]);
    }
    for row in 1..segments {
        for j in 0..segments {
            let a = 1 + (row - 1) * (segments + 1) + j;
            let b = a + 1;
            let d = a + segments + 1;
            let c = d + 1;
            out.triangles.extend([[a, d, c], [a, c, b]]);
        }
    }
    Ok(Some(out))
}

/// Display levels for the viewer LOD selector: one tessellation per requested
/// subdivision count, each paired with its certified two-sided deviation.
/// Counts must be strictly increasing within 1..=32. A model outside the
/// certified analytic families and the general full-chart NURBS cell is a
/// typed refusal; a model whose bounds do not
/// strictly decrease (all-planar bodies have zero deviation at every count)
/// returns `None`, because one level already displays it exactly.
pub fn certified_display_levels(
    model: &brep_core::Model,
    segments: &[usize],
) -> Result<Option<Vec<(usize, f64, Tessellation)>>> {
    if !(2..=3).contains(&segments.len())
        || segments.windows(2).any(|pair| pair[0] >= pair[1])
        || segments.iter().any(|count| !(1..=32).contains(count))
    {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_OPTIONS_INVALID",
            "Display levels need two or three strictly increasing subdivision counts in 1..32",
        ));
    }
    model.validate()?;
    let bounds = segments
        .iter()
        .map(|&count| certified_deviation(model, count).map(|(bound, _)| bound))
        .collect::<Result<Vec<_>>>()?;
    if bounds.windows(2).any(|pair| pair[0] <= pair[1]) {
        return Ok(None);
    }
    segments
        .iter()
        .zip(bounds)
        .map(|(&count, bound)| {
            Ok((
                count,
                bound,
                nurbs_with_schedule(model, count, FreeformTessNote::SampledUncertified, false)?,
            ))
        })
        .collect::<Result<Vec<_>>>()
        .map(Some)
}
