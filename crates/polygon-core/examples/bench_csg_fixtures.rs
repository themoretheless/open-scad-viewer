//! `medium-csg` and `dense-sphere` CSG fixtures via rbench (release build).
//!
//! ```sh
//! cargo run --release -p polygon-core --example bench_csg_fixtures -- --profile quick
//! ```
//!
//! Native counterparts of the `bench:cpu` fixture ids of the same names
//! (`tools/manifold-bench/fixtures.mjs`), evaluated with the bridge policy:
//! prism arrangement first, the general Boolean otherwise, difference batches of 8.
//! `dense-sphere` is re-scoped to what the kernel accepts today (see ADR
//! 0013): overlapping sphere booleans at `$fn=32`, 64 and 128 through the
//! surface arrangement and three separated `$fn=128` spheres (`$fn=192+` exceeds
//! `MAX_MESH_TRIANGLES`). `csg_ladder` prints the full scaling ladder.
//! Every case checks its result volume so a faster wrong answer fails.
//! `tools/manifold-bench/rbench-regression.mjs` gates this suite at 15%.
use polygon_core::Mesh;
use polygon_core::solid::boolean::{Operation, Options, boolean, boolean_many};
use polygon_core::solid::primitives::{cube, cylinder, prism_boolean, sphere};
use rbench::{DropPolicy, Suite};

fn moved(mesh: &Mesh, d: [f64; 3]) -> Mesh {
    mesh.transform([
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ])
    .unwrap()
}

fn volume(mesh: &Mesh) -> f64 {
    mesh.inspect().unwrap().signed_volume_mm3
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= expected.abs() * 1e-9,
        "{label}: {actual} vs {expected}"
    );
}

fn pairwise(op: Operation) -> impl FnMut(&Mesh, &Mesh) -> polygon_core::Result<Mesh> {
    let name = match op {
        Operation::Union => "union",
        Operation::Difference => "difference",
        Operation::Intersection => "intersection",
    };
    move |a, b| {
        if let Ok(Some(m)) = prism_boolean(a, b, name) {
            return Ok(m);
        }
        Ok(boolean(a, b, op, &Options::default())?.mesh)
    }
}

fn main() -> rbench::Result<()> {
    // medium-csg: 86 x 86 x 8 panel minus 64 cylinders r=3, $fn=32, taller
    // than the panel (the OpenSCAD idiom against z-fighting).
    let panel = cube([86., 86., 8.], true).unwrap();
    let hole = cylinder(12., 3., 3., 32, true).unwrap();
    let holes: Vec<Mesh> = (0..64)
        .map(|i| {
            moved(
                &hole,
                [-35. + (i % 8) as f64 * 10., -35. + (i / 8) as f64 * 10., 0.],
            )
        })
        .collect();
    let hole_area = 144. * (std::f64::consts::PI / 16.).sin();
    let drilled = 86. * 86. * 8. - 64. * hole_area * 8.;

    // Union and intersection, difference and intersection add up to the operands.
    let overlapping: Vec<(usize, Mesh, Mesh, f64)> = [32, 64, 128]
        .into_iter()
        .map(|segments| {
            let a = sphere(30., segments).unwrap();
            let b = moved(&a, [20., 0., 0.]);
            let common = boolean(&a, &b, Operation::Intersection, &Options::default()).unwrap();
            (segments, a, b, volume(&common.mesh))
        })
        .collect();
    let ball128 = sphere(30., 128).unwrap();
    let balls: Vec<Mesh> = (0..3)
        .map(|i| moved(&ball128, [70. * i as f64, 0., 0.]))
        .collect();
    let ball128_volume = volume(&ball128);

    let mut suite = Suite::new("polygon-core/csg-fixtures");
    suite
        .bench_with_input(
            "medium-csg/panel-minus-64-cylinders-fn32",
            || (panel.clone(), holes.clone()),
            |(panel, holes)| {
                let solids: Vec<&Mesh> = [&*panel].into_iter().chain(&*holes).collect();
                let out = boolean_many(
                    &solids,
                    Operation::Difference,
                    &mut pairwise(Operation::Difference),
                )
                .unwrap();
                assert_close(volume(&out), drilled, "medium-csg");
                out.indices.len()
            },
            DropPolicy::InsideTiming,
        )
        .parameter("booleans", 64.);
    for (segments, a, b, common) in &overlapping {
        for (name, op, operands) in [
            ("union", Operation::Union, 2.),
            ("difference", Operation::Difference, 1.),
        ] {
            let name = format!("dense-sphere/overlapping-{name}-fn{segments}");
            let expected = operands * volume(a) - common;
            let label = name.clone();
            suite
                .bench_with_input(
                    &name,
                    || (a.clone(), b.clone()),
                    move |(a, b)| {
                        let out = boolean(a, b, op, &Options::default()).unwrap().mesh;
                        assert_close(volume(&out), expected, &label);
                        out.indices.len()
                    },
                    DropPolicy::InsideTiming,
                )
                .parameter("triangles", (2 * a.indices.len() / 3) as f64);
        }
    }
    suite
        .bench_with_input(
            "dense-sphere/separated-union-3x-fn128",
            || balls.clone(),
            |balls| {
                let out = boolean_many(
                    &balls.iter().collect::<Vec<_>>(),
                    Operation::Union,
                    &mut pairwise(Operation::Union),
                )
                .unwrap();
                assert_close(volume(&out), 3. * ball128_volume, "separated spheres");
                out.indices.len()
            },
            DropPolicy::InsideTiming,
        )
        .parameter("triangles", (3 * ball128.indices.len() / 3) as f64);
    suite.main()
}
