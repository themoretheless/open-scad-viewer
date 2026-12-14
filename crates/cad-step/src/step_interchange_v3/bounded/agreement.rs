//! A redundant ADVANCED_FACE can use different entities, curve clocks,
//! segment origins and edge senses. Compare every parameter interval of
//! every oriented loop. Do not infer agreement from shared endpoints.
use super::*;
use nurbs_core::curve_partition_agreement::mapped;

struct Part<'a> {
    curve: &'a Curve,
    range: [f64; 2],
}
fn oriented<'a>(
    curves: impl Iterator<Item = &'a Curve>,
    reverse: bool,
    work: &mut usize,
) -> Result<Vec<Part<'a>>> {
    let mut pieces = Vec::new();
    for c in curves {
        if c.degree == 1 && c.control_points.len() > 2 {
            for w in c.knots.windows(2).filter(|k| k[0] < k[1]) {
                pieces.push(Part {
                    curve: c,
                    range: [w[0], w[1]],
                });
            }
        } else {
            pieces.push(Part {
                curve: c,
                range: c.domain(),
            });
        }
        if pieces.len() > MAX_SEGMENTS {
            return Err(refuse("Excessive STEP loop partition"));
        }
    }
    debit(work, pieces.len())?;
    if reverse {
        pieces.reverse();
        for p in &mut pieces {
            p.range.swap(0, 1)
        }
    }
    Ok(pieces)
}

fn matches_loop(expect: &Ring, actual: &Loop, reverse: bool, work: &mut usize) -> Result<bool> {
    let left = oriented(expect.segments.iter().map(|p| &p.uv), false, work)?;
    let right = oriented(actual.coedges.iter().map(|c| &c.pcurve), reverse, work)?;
    if left.is_empty() || left.len() != right.len() {
        return Ok(false);
    }
    let anchor = left[0].curve.evaluate(left[0].range[0])?.point;
    for shift in 0..right.len() {
        debit(work, 1)?;
        let candidate = &right[shift];
        let p = candidate.curve.evaluate(candidate.range[0])?.point;
        if (anchor[0] - p[0]).hypot(anchor[1] - p[1]) > EPS_UV {
            continue;
        }
        let mut ok = true;
        for (i, a) in left.iter().enumerate() {
            let b = &right[(i + shift) % right.len()];
            if a.range == b.range && a.curve == b.curve {
                continue;
            }
            let report = mapped::verify(
                a.curve,
                b.curve,
                a.range,
                b.range,
                EPS_UV,
                (*work).min(100000),
            )?;
            debit(work, report.cells)?;
            if !report.accepted {
                ok = false;
                break;
            }
        }
        if ok {
            return Ok(true);
        }
    }
    Ok(false)
}

impl DirectBuilder<'_> {
    pub(in crate::step_interchange_v3) fn check_boundary(
        &mut self,
        spec: &Spec,
        s: &Surface,
        outer: Option<usize>,
        holes: &[usize],
        same: bool,
    ) -> Result<()> {
        if !spec.typed {
            // Compatibility with the original subset: a flat list of
            // world-curve references, with no implicit surface semantics.
            if spec.boundaries != self.curve_bounded_used {
                return Err(refuse(
                    "CURVE_BOUNDED_SURFACE boundaries disagree with ADVANCED_FACE edge curves",
                ));
            }
            return Ok(());
        }
        let domain = self.bounded_domain(spec, s)?;
        let outer = outer.ok_or_else(|| refuse("STEP bounded face lacks an outer loop"))?;
        let work = &mut self.remaining_trim_work;
        if domain.holes.len() != holes.len()
            || !matches_loop(&domain.outer, &self.loops[outer], !same, work)?
        {
            return Err(refuse(
                "STEP boundary and ADVANCED_FACE outer domain disagree",
            ));
        }
        let mut rest = holes.to_vec();
        for hole in &domain.holes {
            let mut selected = None;
            for (i, &index) in rest.iter().enumerate() {
                if matches_loop(hole, &self.loops[index], !same, work)?
                    && selected.replace(i).is_some()
                {
                    return Err(refuse("Ambiguous STEP boundary hole"));
                }
            }
            rest.swap_remove(
                selected.ok_or_else(|| refuse("STEP boundary hole and face loop disagree"))?,
            );
        }
        Ok(())
    }
}
