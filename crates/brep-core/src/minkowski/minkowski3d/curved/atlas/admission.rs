//! Preserve the old successful proof recipe. A failed proof can retry with
//! whole-chart image identities, never with relaxed embedding predicates.
use super::*;
pub(super) fn checked(m: &Model, depth: u8) -> Result<(Certificate, Vec<Patch>)> {
    match checked_charts_recipe(m, depth, false) {
        Ok(c) => Ok(c),
        Err(original) => {
            // A proof-only basis may omit geometrically redundant knot lines.
            // The checked parameterized surface and every trim remain the
            // same, and the receipt stays bound to the actual input model.
            if (original.message.contains("nonlinear knot-line pullback")
                || original.message.contains("rational atlas chart cell budget exceeded"))
                && let Some((reduced, work)) = without_redundant_knots(m)?
            {
                match checked_charts_with_work(&reduced, depth, false, Work(work))
                    .or_else(|first| checked_charts_with_work(&reduced, depth, true, Work(work)).map_err(|_| first))
                {
                    Ok((mut certificate, patches)) => {
                        certificate.source = source_id(&Source::Brep(m.clone()))?;
                        return Ok((certificate, patches));
                    }
                    Err(reduced_error) => {
                        return checked_charts_recipe(m, depth, true).map_err(|_| {
                            fail(&format!(
                                "original atlas: {}; exact knot reduction: {}",
                                original.message, reduced_error.message,
                            ))
                        });
                    }
                }
            }
            checked_charts_recipe(m, depth, true).map_err(|_| original)
        }
    }
}

fn without_redundant_knots(m: &Model) -> Result<Option<(Model, usize)>> {
    let mut candidate = m.clone();
    let mut work = Work::default();
    // Distinct regions can carry the same source tensor surface. Reuse
    // a reduction only for an identical full authored definition.
    let mut reductions: Vec<(&crate::Surface, Option<crate::Surface>)> = Vec::new();
    let mut changed = false;
    for (source, face) in m.faces.iter().zip(&mut candidate.faces) {
        let surface = &source.surface;
        if let Some((_, reduced)) = reductions.iter().find(|(original, _)| *original == surface) {
            if let Some(reduced) = reduced {
                face.surface = reduced.clone();
            }
            continue;
        }
        let allowance = ((Work::LIMIT - work.0) as u64).min(cad_predicates::MAX_WORK);
        if allowance == 0 {
            continue;
        }
        let (reduced, removed, used) =
            nurbs_core::editing::exact_surface_knot_removal::simplify_clamped_axes(surface, allowance)?;
        work.charge(used as usize)?;
        if removed > 0 {
            face.surface = reduced.clone();
            reductions.push((surface, Some(reduced)));
            changed = true;
        } else {
            reductions.push((surface, None));
        }
    }
    Ok(changed.then_some((candidate, work.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn stationary_box() -> Model {
        let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        for face in &mut m.faces {
            let old = face.surface.control_points.clone();
            face.surface.degree_u = 3;
            face.surface.degree_v = 3;
            face.surface.knots_u = vec![0., 0., 0., 0., 1., 1., 1., 1.];
            face.surface.knots_v = face.surface.knots_u.clone();
            let r = [0, 0, 1, 1];
            face.surface.control_points = (0..4)
                .map(|i| (0..4).map(|j| old[r[i]][r[j]].clone()).collect())
                .collect();
            face.surface.weights = vec![vec![1.; 4]; 4];
        }
        for edge in &mut m.edges {
            let a = edge.curve.control_points[0].clone();
            let b = edge.curve.control_points.last().unwrap().clone();
            edge.curve.degree = 3;
            edge.curve.knots = vec![0., 0., 0., 0., 1., 1., 1., 1.];
            edge.curve.control_points = vec![a.clone(), a, b.clone(), b];
            edge.curve.weights = vec![1.; 4];
        }
        m.rebuild_topology_ids();
        m.validate().unwrap();
        m
    }
    #[test]
    fn repeated_carrier_reuses_one_exact_reduction_without_touching_trims() {
        use nurbs_core::{surface::Axis, surface_edit::insert};
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let original = model.faces[0].surface.clone();
        model.faces[0].surface = insert(&original, Axis::U, 0.25, 1).unwrap();
        let (single, single_work) = without_redundant_knots(&model).unwrap().unwrap();
        let mut repeated = model.faces[0].clone();
        repeated.outer = model.faces[1].outer;
        model.faces.push(repeated);
        let (reduced, repeated_work) = without_redundant_knots(&model).unwrap().unwrap();
        assert_eq!(single.faces[0].surface, original);
        assert_eq!(reduced.faces.last().unwrap().surface, original);
        assert_eq!(reduced.faces.last().unwrap().outer, model.faces[1].outer);
        assert_eq!(reduced.loops, model.loops);
        assert_eq!(single_work, repeated_work);
    }

    #[test]
    fn a_previously_unproved_stationary_brep_gets_a_complete_new_source_proof() {
        let m = stationary_box();
        assert!(checked_charts_recipe(&m, 0, false).is_err());
        let (c, _) = checked(&m, 0).unwrap();
        assert_eq!(c.triangles.len(), 12);
        super::super::super::verify_source_atlas(&m, &c).unwrap();
        let mut bad = m;
        let s = &bad.faces[0].surface;
        let axis = (0..3)
            .find(|k| {
                s.control_points
                    .iter()
                    .flatten()
                    .all(|p| p[*k] == s.control_points[0][0][*k])
            })
            .unwrap();
        let inward = if s.control_points[0][0][axis] == 0. {
            100.
        } else {
            -100.
        };
        bad.faces[0].surface.control_points[1][1][axis] += inward;
        bad.rebuild_topology_ids();
        assert!(checked(&bad, 0).is_err());
    }
}
