//! Cancellable Boolean of retained solids, reduced in batches.
use super::*;

/// Operation of a cooperative mesh Boolean job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BooleanJobOp {
    Union,
    Difference,
    Intersection,
}
impl BooleanJobOp {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Union => "union",
            Self::Difference => "difference",
            Self::Intersection => "intersection",
        }
    }
}
/// Pairwise steps of the n-ary fold, known before the job runs (progress total).
fn boolean_plan(meshes: &[&Mesh], op: BooleanJobOp) -> (Vec<Vec<usize>>, usize) {
    match op {
        BooleanJobOp::Union => {
            let groups = boolean::union_groups(meshes);
            let steps = groups.iter().map(|g| g.len().saturating_sub(1)).sum();
            (groups, steps)
        }
        BooleanJobOp::Difference => match meshes.split_first() {
            Some((base, cutters)) => {
                let batches = boolean::difference_batches(base, cutters, DIFFERENCE_BATCH).unwrap_or_default();
                let steps = batches.len();
                (batches, steps)
            }
            None => (vec![], 0),
        },
        BooleanJobOp::Intersection => (vec![], meshes.len().saturating_sub(1)),
    }
}
/// Cooperative n-ary Boolean over retained solids. Replays exactly the fold
/// plan of [`combine_solids`] (bound groups for union, separated cutter
/// batches for difference, a pairwise chain for intersection) and yields to
/// the host after every pairwise operation, checking `token` there. The job
/// owns its operand shapes. Completion stores the result and returns its id.
pub(crate) fn boolean_job(
    ids: &[u32],
    op: BooleanJobOp,
    token: nurbs_numerics::progress::CancellationToken,
    progress: Rc<crate::kernel_jobs::JobProgress>,
) -> Result<impl std::future::Future<Output = Result<Value>> + 'static> {
    let shapes: Vec<Rc<Shape>> = ids.iter().map(|&id| get(id)).collect::<Result<_>>()?;
    for s in &shapes {
        solid(s)?;
    }
    Ok(async move {
        let meshes: Vec<&Mesh> = shapes.iter().map(|s| solid(s)).collect::<Result<_>>()?;
        let (plan, total) = boolean_plan(&meshes, op);
        progress.set(0, total as u64);
        let mut done = 0_u64;
        let mut checkpoint = || -> Result<()> {
            done += 1;
            progress.set(done, total as u64);
            token.check("mesh boolean").map_err(|c| input(&c.to_string()))
        };
        let pairwise = |a: &Mesh, b: &Mesh| boolean(a, b, op.name());
        let result = match (op, meshes.split_first()) {
            (_, None) => solid::empty(),
            (BooleanJobOp::Union, _) => {
                let mut parts = Vec::new();
                for group in plan {
                    let mut folded: Option<Mesh> = None;
                    for i in group {
                        folded = Some(match folded {
                            None => meshes[i].clone(),
                            Some(m) => {
                                let m = pairwise(&m, meshes[i])?;
                                checkpoint()?;
                                crate::mesh_render::yield_once().await;
                                m
                            }
                        });
                    }
                    if let Some(m) = folded {
                        parts.push(m);
                    }
                }
                match parts.len() {
                    0 => solid::empty(),
                    1 => parts.pop().expect("one part"),
                    _ => solid::join(&parts)?,
                }
            }
            (BooleanJobOp::Difference, Some((base, cutters))) => {
                if boolean::bounds(base).is_none() {
                    solid::empty()
                } else {
                    let mut result = (*base).clone();
                    for members in plan {
                        let cutter = if members.len() == 1 {
                            cutters[members[0]].clone()
                        } else {
                            let parts: Vec<Mesh> = members.iter().map(|&j| cutters[j].clone()).collect();
                            solid::join(&parts)?
                        };
                        result = pairwise(&result, &cutter)?;
                        checkpoint()?;
                        crate::mesh_render::yield_once().await;
                        if result.indices.is_empty() {
                            break;
                        }
                    }
                    result
                }
            }
            (BooleanJobOp::Intersection, Some((first, rest))) => {
                let mut m = (*first).clone();
                for b in rest {
                    m = pairwise(&m, b)?;
                    checkpoint()?;
                    crate::mesh_render::yield_once().await;
                }
                m
            }
        };
        put_solid(result)
    })
}
