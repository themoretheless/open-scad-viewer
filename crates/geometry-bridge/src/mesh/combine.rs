//! One operation over any number of stored shapes: in one call, or as a job in steps.
use super::*;
use crate::mesh_render::yield_once;
use polygon_core::solid::boolean::{Operation, Plan, apart, boolean_tagged_in_steps};

/// Operation of a cooperative job over stored shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobOp {
    Boolean(Operation),
    Minkowski,
    Hull,
}

fn name(operation: Operation) -> &'static str {
    match operation {
        Operation::Union => "union",
        Operation::Difference => "difference",
        Operation::Intersection => "intersection",
    }
}

/// One pairwise Boolean with the product policy: the join of two faces, the exact
/// planar arrangement, then the general Boolean. The first two are shortcuts, not the
/// operation itself: what they refuse or leave without a valid surface, the third owns.
pub(super) async fn pairwise(a: &Mesh, b: &Mesh, operation: Operation) -> Result<Mesh> {
    let mut quick = None;
    if operation == Operation::Union {
        quick = solid::join_touching(a, b)?;
    }
    if quick.is_none() {
        quick = solid::prism_boolean(a, b, name(operation)).ok().flatten();
    }
    if let Some(Ok(m)) = quick.map(apart) {
        return Ok(m);
    }
    let tags = [a, b].map(|m| vec![0; m.indices.len() / 3]);
    let options = Default::default();
    Ok(
        boolean_tagged_in_steps(a, b, [&tags[0], &tags[1]], operation, &options)
            .await?
            .0
            .mesh,
    )
}

/// The union or intersection of all solids, or the first one minus the others.
pub(crate) fn combine_solids(meshes: &[&Mesh], operation: Operation) -> Result<Mesh> {
    let plan = Plan::new(meshes, operation);
    polygon_core::pause::complete(plan.run(meshes, async |a: &Mesh, b: &Mesh| {
        pairwise(a, b, operation).await
    }))
}

/// The same operations over stored solids, and all but hulls over stored profiles, for a host that
/// takes control back between the stages of every pairwise operation. `token` is checked before
/// each of them. The job owns its operands; completion stores the result and returns its id.
pub(crate) fn shape_job(
    ids: &[u32],
    op: JobOp,
    token: nurbs_numerics::progress::CancellationToken,
    progress: Rc<crate::kernel_jobs::JobProgress>,
) -> Result<impl std::future::Future<Output = Result<Value>> + 'static> {
    let shapes: Vec<Rc<Shape>> = ids.iter().map(|&id| get(id)).collect::<Result<_>>()?;
    let flat = matches!(shapes.first().map(|s| &**s), Some(Shape::Profile(_)));
    for s in &shapes {
        if flat {
            profile(s)?;
        } else {
            solid(s)?;
        }
    }
    if flat && op == JobOp::Hull {
        return Err(input("Operation needs solids"));
    }
    Ok(async move {
        progress.set(0, 1);
        let live = || {
            token
                .check("mesh boolean")
                .map_err(|c| input(c.to_string()))
        };
        if flat {
            let regions = shapes.iter().map(|s| profile(s)).collect::<Result<Vec<_>>>()?;
            return put(Shape::Profile(match op {
                JobOp::Boolean(operation) => {
                    planar::planar_many_in_steps(&regions, name(operation)).await?
                }
                _ => planar::minkowski_in_steps(&regions).await?,
            }));
        }
        let meshes: Vec<&Mesh> = shapes.iter().map(|s| solid(s)).collect::<Result<_>>()?;
        let result = match op {
            JobOp::Boolean(operation) => {
                let plan = Plan::new(&meshes, operation);
                let (mut done, total) = (0, plan.steps() as u64);
                progress.set(done, total);
                let step = async |a: &Mesh, b: &Mesh| {
                    live()?;
                    let made = pairwise(a, b, operation).await;
                    done += 1;
                    // Operands that were refused together come again one by one.
                    progress.set(done, total.max(done));
                    yield_once().await;
                    made
                };
                plan.run(&meshes, step).await?
            }
            JobOp::Hull => solid::hull_in_steps(&meshes).await?,
            JobOp::Minkowski => {
                let mut m = meshes[0].clone();
                for b in &meshes[1..] {
                    let mut sum = minkowski::Minkowski::new(&m, b);
                    while sum.step().await? {
                        let (done, total) = sum.progress();
                        progress.set(done, total);
                        live()?;
                        yield_once().await;
                    }
                    m = sum.finish();
                }
                m
            }
        };
        put_solid(result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(mesh: &Mesh, offset: [f64; 3]) -> Mesh {
        let mut mesh = mesh.clone();
        for p in mesh.positions.as_chunks_mut::<3>().0 {
            (0..3).for_each(|k| p[k] += offset[k]);
        }
        mesh
    }

    #[test]
    fn separate_holes_are_cut_by_one_planar_arrangement() {
        let plate = solid::cube([86., 86., 8.], true).unwrap();
        let hole = solid::cylinder(12., 3., 3., 32, true).unwrap();
        let step = 80. / 6.;
        let holes: Vec<Mesh> = (0..36)
            .map(|i| [i % 6, i / 6].map(|k| -40. + step / 2. + f64::from(k) * step))
            .map(|[x, y]| moved(&hole, [x, y, 0.]))
            .collect();
        let solids: Vec<&Mesh> = [&plate].into_iter().chain(&holes).collect();
        assert_eq!(Plan::new(&solids, Operation::Difference).steps(), 1);
        let drilled = combine_solids(&solids, Operation::Difference).unwrap();
        let hole_area = 16. * (std::f64::consts::PI / 16.).sin() * 9.;
        let expected = 86. * 86. * 8. - 36. * hole_area * 8.;
        assert!((drilled.volume() - expected).abs() < 1e-6 * expected);
        // Two faces with 36 holes of 32 corners, and the walls.
        assert_eq!(
            drilled.indices.len() / 3,
            2 * (4 + 36 * 32 + 2 * 36 - 2) + 2 * (4 + 36 * 32)
        );
    }

    #[test]
    fn solids_that_touch_along_edges_take_part_in_further_operations() {
        let cube = solid::cube([1.; 3], false).unwrap();
        let cubes = |places: &[[f64; 3]]| -> Mesh {
            let parts: Vec<Mesh> = places.iter().map(|&place| moved(&cube, place)).collect();
            combine_solids(&parts.iter().collect::<Vec<_>>(), Operation::Union).unwrap()
        };
        let check = |solids: &[&Mesh], operation: Operation, volume: f64| -> Mesh {
            let made = combine_solids(solids, operation).unwrap();
            assert!(
                (made.volume() - volume).abs() < 1e-9,
                "{} instead of {volume}",
                made.volume()
            );
            // A second operation admits only a closed surface without pinched vertices.
            let far = moved(&cube, [-0.5; 3]);
            let bitten = combine_solids(&[&made, &far], Operation::Difference).unwrap();
            assert!((bitten.volume() - volume + 0.125).abs() < 1e-9);
            made
        };
        // Prisms over squares with a common corner, one stack on the other, a stair and a cross.
        let below = cubes(&[[0., 0., 0.], [1., 1., 0.]]);
        let above = cubes(&[[0., 0., 1.], [1., 1., 1.]]);
        let stack = check(&[&below, &above], Operation::Union, 4.);
        check(
            &[&stack, &cubes(&[[1., 0., 2.], [0., 1., 2.]])],
            Operation::Union,
            6.,
        );
        check(
            &[&cubes(&[[0.; 3], [1., 1., 1.], [2., 2., 2.]])],
            Operation::Union,
            3.,
        );
        check(
            &[&cubes(&[[0.; 3], [1., 0., 1.], [0., 1., 1.], [1., 1., 0.]])],
            Operation::Union,
            4.,
        );
        // Two holes with a common edge through a block.
        let block = moved(&solid::cube([4., 4., 1.], false).unwrap(), [0.; 3]);
        let holes = [[1., 1., -0.5], [2., 2., -0.5]]
            .map(|place| moved(&solid::cube([1., 1., 2.], false).unwrap(), place));
        check(&[&block, &holes[0], &holes[1]], Operation::Difference, 14.);
    }
}
