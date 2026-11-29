use super::*;

pub(super) fn prove_patch_interiors(
    model: &Model,
    patch_faces: &[usize],
    limits: ContactQualificationLimits,
    work: &mut Work,
) -> Result<()> {
    for &f in patch_faces {
        let proof = nurbs_core::surface_linear_monotonicity::inspect_candidate(
            &model.faces[f].surface,
            limits.cells - work.cells,
        )?;
        work.cells += proof.cells;
        if !proof.certified {
            return Err(refused("Saved patch injectivity remains unproven"));
        }
        if work.cells >= limits.cells {
            return Err(refused("Patch set interior work exhausted"));
        }
    }
    Ok(())
}

pub(super) fn audit_trims(
    model: &Model,
    tolerance_uv: f64,
    limits: ContactQualificationLimits,
    work: &mut Work,
) -> Result<()> {
    let allowance = (limits.cells - work.cells) / 2;
    if allowance == 0 {
        return Err(refused("No trim audit work remains"));
    }
    let trims = crate::face_domain::audit_trim_regions(
        model,
        tolerance_uv,
        TRIM_AUDIT_SAMPLES,
        allowance,
        allowance,
    )?;
    work.cells += trims.cells + trims.domain_cells;
    if !trims.all_valid || work.cells >= limits.cells {
        return Err(refused("Final patch set trim audit remains unproven"));
    }
    Ok(())
}

pub(super) fn prove_closure(
    model: &Model,
    limits: ContactQualificationLimits,
    work: &mut Work,
) -> Result<crate::watertight::QualifiedReport> {
    let closure = crate::watertight::inspect_with_exact(
        model,
        limits.cells - work.cells,
        limits.exact_work - work.exact,
    )?;
    work.cells += closure.closure.agreement.cells;
    work.exact += closure.exact.work;
    if closure.closure.status != crate::watertight::Closure::WithinTolerance
        || work.cells >= limits.cells
    {
        return Err(refused("Final patch set closure remains unproven"));
    }
    Ok(closure)
}

pub(super) fn prove_seams(
    source: &Model,
    model: &Model,
    seam_edges: &[usize],
    limits: ContactQualificationLimits,
    graph_work: Option<usize>,
    work: &mut Work,
) -> Result<(crate::sweep_smoothness::geometric::Report, usize)> {
    let tolerances = crate::sweep_smoothness::geometric::Tolerances {
        position: source.tolerance_mm,
        normal: G2_NORMAL_TOLERANCE,
        curvature: SEAM_CURVATURE_TOLERANCE,
    };
    let (seams, seam_coefficient_work) = if let Some(max) = graph_work {
        let proof = crate::sweep_smoothness::geometric::inspect_edges_with_graph_work(
            model,
            seam_edges,
            tolerances,
            limits.cells - work.cells,
            limits.exact_work - work.exact,
            max,
        )?;
        (proof.report, proof.coefficient_work)
    } else {
        (
            crate::sweep_smoothness::geometric::inspect_edges_with_exact(
                model,
                seam_edges,
                tolerances,
                limits.cells - work.cells,
                limits.exact_work - work.exact,
            )?,
            0,
        )
    };
    work.cells += seams.cells;
    work.exact += seams.exact_work;
    if !seams.complete || !seams.within_tolerance {
        let failures = seam_failures(&seams);
        let (cells, exact) = (work.cells, work.exact);
        return Err(refused(&format!(
            "Final patch set G2 interfaces remain unproven: cells={cells}/{} exact={exact}/{} coefficients={seam_coefficient_work}/{:?}; {failures}",
            limits.cells, limits.exact_work, graph_work
        )));
    }
    Ok((seams, seam_coefficient_work))
}

fn seam_failures(seams: &crate::sweep_smoothness::geometric::Report) -> String {
    seams
        .seams
        .iter()
        .filter(|s| {
            s.inspection
                .as_ref()
                .is_none_or(|r| r.decision != nurbs_core::surface_join::Decision::WithinTolerance)
        })
        .take(QUOTED_SEAM_FAILURES)
        .map(|s| {
            format!(
                "edge={} faces={:?} decision={:?} positions={:?} bounds={:?}",
                s.edge,
                s.faces,
                s.inspection.as_ref().map(|r| r.decision),
                s.positions.as_ref().map(|p| p.proven),
                s.inspection.as_ref().map(|r| r
                    .branches
                    .each_ref()
                    .map(|b| (b.normal_upper, b.tensor_upper)))
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn prove_curvature(
    model: &Model,
    tolerance_uv: f64,
    limits: ContactQualificationLimits,
    work: &mut Work,
) -> Result<Vec<face_curvature::Report>> {
    let mut fields = Vec::new();
    for face in 0..model.faces.len() {
        if !c2_basis(&model.faces[face].surface) {
            return Err(refused(
                "Saved face curvature across internal knots remains unproven",
            ));
        }
        if work.cells >= limits.cells
            || work.domain >= limits.domain_cells
            || work.shape >= limits.shape_cells
        {
            return Err(refused("Patch set curvature work exhausted"));
        }
        let field = face_curvature::inspect(
            model,
            face,
            MAX_FACE_CURVATURE,
            tolerance_uv,
            face_curvature::Limits {
                cells: (limits.cells - work.cells).min(MAX_FIELD_CELLS),
                domain_cells: limits.domain_cells - work.domain,
                shape_cells: limits.shape_cells - work.shape,
            },
            &[],
        )?;
        work.cells += field.cells;
        work.domain += field.domain_cells;
        work.shape += field.shape_cells;
        if field.decision != face_curvature::Decision::Within
            || field
                .absolute_curvature_upper
                .is_none_or(|x| !x.is_finite() || x > MAX_FACE_CURVATURE)
        {
            return Err(refused(
                "Saved patch set curvature <=10/mm remains unproven",
            ));
        }
        fields.push(field);
    }
    Ok(fields)
}
