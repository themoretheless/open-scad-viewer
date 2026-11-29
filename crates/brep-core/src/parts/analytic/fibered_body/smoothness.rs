use super::*;

fn profile_join(a: &Curve, b: &Curve, order: usize, max: u64) -> Result<(bool, u64)> {
    use cad_predicates::*;
    let values = a
        .control_points
        .iter()
        .zip(&a.weights)
        .rev()
        .chain(b.control_points.iter().zip(&b.weights))
        .flat_map(|(p, w)| [p[0], p[1], p[2], *w])
        .map(|v| AuthoredScalar::Binary64Bits(v.to_bits()))
        .collect();
    let source = SourceArena::authored("original-open-fiber-profile-jets", 1, values)
        .map_err(|e| Error::new("BREP_FIBER_INVALID", e.to_string()))?;
    let n = a.control_points.len();
    let controls = (0..n + b.control_points.len())
        .map(|i| std::array::from_fn(|k| source.leaf(i * 4 + k).unwrap()))
        .collect::<Vec<_>>();
    let tolerance = ToleranceContext::default_valid();
    let mut context = PredicateContext::new(
        &source,
        &tolerance,
        Limits {
            max_work: max.min(MAX_WORK),
            ..Default::default()
        },
        None,
    );
    let p = rational_bezier_geometric_endpoint_identity(
        &mut context,
        &controls[..n],
        &controls[n..],
        order,
    )
    .map_err(|e| Error::new("BREP_FIBER_INVALID", e.to_string()))?;
    Ok((p.outcome == BezierIdentity::Equal, p.work_used))
}
fn motion_join(
    a: &RationalPiece,
    b: &RationalPiece,
    order: usize,
    max: u64,
) -> Result<(bool, u64)> {
    use cad_predicates::*;
    let values = a
        .controls
        .iter()
        .zip(&a.weights)
        .chain(b.controls.iter().zip(&b.weights))
        .flat_map(|(p, w)| p.iter().flatten().copied().chain(std::iter::once(*w)))
        .map(|v| AuthoredScalar::Binary64Bits(v.to_bits()))
        .collect();
    let source = SourceArena::authored("original-open-fiber-motion-jets", 1, values)
        .map_err(|e| Error::new("BREP_FIBER_INVALID", e.to_string()))?;
    let controls = (0..a.controls.len() + b.controls.len())
        .map(|i| std::array::from_fn(|k| source.leaf(i * 13 + k).unwrap()))
        .collect::<Vec<_>>();
    let tolerance = ToleranceContext::default_valid();
    let mut context = PredicateContext::new(
        &source,
        &tolerance,
        Limits {
            max_work: max.min(MAX_WORK),
            ..Default::default()
        },
        None,
    );
    let p = binary_affine_pose_endpoint_jets(
        &mut context,
        &controls[..a.controls.len()],
        &controls[a.controls.len()..],
        order,
    )
    .map_err(|e| Error::new("BREP_FIBER_INVALID", e.to_string()))?;
    Ok((p.outcome == BezierIdentity::Equal, p.work_used))
}
/// The original fibered sweep: profile loops, the material cap with its trims,
/// and the motion origin and pieces.
pub(super) fn inspect_jets(
    source: FiberedSource<'_>,
    model: &Model,
    caps: [usize; 2],
    proposal: fibered_volume::Proposal,
    l: FiberedBodyLimits,
    r: &mut FiberedBodyReport,
) -> Result<Option<&'static str>> {
    let FiberedSource {
        profiles, motion, ..
    } = source;
    let spans = profiles.iter().map(Vec::len).sum::<usize>();
    let direction = r.audits.volume.as_ref().unwrap().height_direction.unwrap();
    for pair in motion.windows(2) {
        let (ok, work) = motion_join(
            &pair[0],
            &pair[1],
            l.order,
            l.smoothness_work - r.work.smoothness_work,
        )?;
        r.work.smoothness_work += work;
        r.work.inspected_motion_joins += 1;
        if !ok {
            return Ok(Some("original-multipiece-motion-jets-unproved"));
        }
    }
    if r.audits
        .volume
        .as_ref()
        .unwrap()
        .endpoint_height_flat_orders
        .unwrap()
        .iter()
        .any(|k| *k < l.order)
    {
        return Ok(Some("original-cap-normal-jets-unproved"));
    }
    for wire in profiles {
        for i in 0..wire.len() {
            let (ok, work) = profile_join(
                &wire[i],
                &wire[(i + 1) % wire.len()],
                l.order,
                l.smoothness_work - r.work.smoothness_work,
            )?;
            r.work.smoothness_work += work;
            r.work.inspected_profile_joins += 1;
            if !ok {
                return Ok(Some("original-profile-geometric-jets-unproved"));
            }
        }
    }
    let face_reverse = |face| {
        model.shells[0]
            .faces
            .iter()
            .find(|u| u.face == face)
            .unwrap()
            .reversed
    };
    for (end, cap) in caps.into_iter().enumerate() {
        let expected_sign = if end == 0 { -direction } else { direction };
        let Some(raw) = normal_sign(
            &model.faces[cap].surface,
            domains(&model.faces[cap].surface),
            None,
            proposal.world_rows[2],
            r,
            l.normal_cells,
        )?
        else {
            return Ok(Some("complete-cap-normal-unproved"));
        };
        if raw * (if face_reverse(cap) { -1 } else { 1 }) != expected_sign {
            return Ok(Some("complete-cap-normal-orientation-unproved"));
        }
        let start = if end == 0 {
            0
        } else {
            spans * (motion.len() - 1)
        };
        for face in start..start + spans {
            let s = &model.faces[face].surface;
            let mut domain = domains(s);
            domain[1] = [end as f64; 2];
            let Some(raw) = normal_sign(
                s,
                domain,
                Some(end),
                proposal.world_rows[2],
                r,
                l.normal_cells,
            )?
            else {
                return Ok(Some("complete-cap-wall-normal-unproved"));
            };
            if raw * (if face_reverse(face) { -1 } else { 1 }) != expected_sign {
                return Ok(Some("complete-cap-wall-oriented-regularity-unproved"));
            }
        }
    }
    Ok(None)
}
