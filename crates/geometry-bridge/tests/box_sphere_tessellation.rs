use brep_core::{cuboid, cylinder, operations, sphere, transform};
use geometry_bridge::brep::nurbs;

fn placed_sphere(radius: f64, at: [f64; 3]) -> brep_core::Model {
    transform::affine(
        &sphere(radius).unwrap(),
        [
            [1., 0., 0., at[0]],
            [0., 1., 0., at[1]],
            [0., 0., 1., at[2]],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn aabb(points: impl Iterator<Item = [f64; 3]>) -> [f64; 6] {
    let mut out = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in points {
        for k in 0..3 {
            out[2 * k] = out[2 * k].min(p[k]);
            out[2 * k + 1] = out[2 * k + 1].max(p[k]);
        }
    }
    out
}

/// The app pairs each displayed body's mesh with its B-rep by AABB; the
/// tessellation of every box/sphere result must respect the trims.
#[test]
fn box_sphere_results_tessellate_within_their_vertex_bounds() {
    let big = cuboid([-10., -10., -10.], [10., 10., 10.]).unwrap();
    let bar = cuboid([-10., -1.5, -1.2], [10., 1.5, 1.2]).unwrap();
    let cases = [
        ("dome", big.clone(), placed_sphere(5., [0.3, -0.7, 8.])),
        ("edge", big.clone(), placed_sphere(4., [9., 0.4, 9.])),
        ("corner", big.clone(), placed_sphere(4., [9.3, 8.9, 9.1])),
        (
            "slab",
            cuboid([-10., -10., -2.], [10., 10., 2.]).unwrap(),
            placed_sphere(5., [0.3, -0.7, 0.1]),
        ),
        ("bar", bar, placed_sphere(4., [0.3, 0.1, -0.2])),
        (
            "axial belt",
            cylinder(3., 10.).unwrap(),
            placed_sphere(4., [0., 0., 5.]),
        ),
        (
            "axial cap ring",
            cylinder(3., 10.).unwrap(),
            placed_sphere(2., [0., 0., 9.]),
        ),
        (
            "axial wall and cap",
            cylinder(3., 10.).unwrap(),
            placed_sphere(4., [0., 0., 8.]),
        ),
        (
            "axial cap seam",
            cylinder(3., 10.).unwrap(),
            placed_sphere(2., [0., 0., 10.]),
        ),
        ("face seam", big.clone(), placed_sphere(5., [10., 0., 0.])),
        ("edge poles", big.clone(), placed_sphere(4., [10., 10., 0.])),
        (
            "corner poles",
            big.clone(),
            placed_sphere(4., [10., 10., 10.]),
        ),
        ("split seam", big, placed_sphere(5., [10., 7., 0.])),
        (
            "sphere sphere",
            sphere(3.).unwrap(),
            placed_sphere(3., [4.1, 0.3, -0.2]),
        ),
        (
            "sphere bulge",
            sphere(5.).unwrap(),
            placed_sphere(1.5, [4.6, 0.7, 0.9]),
        ),
        (
            "retained crossing cylinders",
            cylinder(2., 12.).unwrap(),
            transform::affine(
                &cylinder(1.2, 12.).unwrap(),
                [
                    [1., 0., 0., 0.3],
                    [0., 0., -1., 6.],
                    [0., 1., 0., 6.],
                    [0., 0., 0., 1.],
                ],
            )
            .unwrap(),
        ),
        // Traced pairs must pass the same native tolerance contract as
        // the analytic cases above, including both subtraction orders.
        (
            "tolerant off-axis",
            cylinder(3., 10.).unwrap(),
            placed_sphere(2., [2.5, 0.4, 5.]),
        ),
        (
            "tolerant box sphere",
            cuboid([-4., -4., -4.], [4., 4., 4.]).unwrap(),
            placed_sphere(3., [3.1, 2.7, 2.9]),
        ),
        (
            "tolerant two stubs",
            cylinder(3., 10.).unwrap(),
            placed_sphere(4., [0.2, 0.1, 5.]),
        ),
        (
            "tolerant drilled sphere",
            sphere(5.).unwrap(),
            transform::affine(
                &cylinder(1., 20.).unwrap(),
                [
                    [1., 0., 0., 0.3],
                    [0., 1., 0., 0.2],
                    [0., 0., 1., -10.],
                    [0., 0., 0., 1.],
                ],
            )
            .unwrap(),
        ),
    ];
    for (name, b, s) in &cases {
        for operation in ["union", "difference", "intersection"] {
            let model = operations::boolean(b, s, operation)
                .unwrap_or_else(|e| panic!("{name} {operation}: {e:?}"));
            if *name == "retained crossing cylinders" {
                assert!(model.tolerance_mm <= 10. * b.tolerance_mm.max(s.tolerance_mm));
                assert_eq!(
                    model
                        .validate_continuous(100_000)
                        .unwrap()
                        .boundary_edge_count,
                    0
                );
                assert!(model.faces.iter().any(|f| f.surface.degree_u == 2));
                assert!(model.shells.iter().all(|shell| shell.closed));
            }
            for segments in [2usize, 4, 8] {
                let t = nurbs(&model, segments)
                    .unwrap_or_else(|e| panic!("{name} {operation} lod {segments}: {e:?}"));
                assert!(
                    t.built.report.closed,
                    "{name} {operation} lod {segments} closed"
                );
                assert!(
                    t.built.report.signed_volume_mm3 > 0.,
                    "{name} {operation} lod {segments} volume"
                );
                // The mesh samples the B-rep: it must reach every vertex and
                // never leave the control hull (curved edges and trimmed
                // faces may legitimately extend past the vertices).
                let mesh = aabb(t.built.mesh.positions.chunks(3).map(|p| [p[0], p[1], p[2]]));
                let verts = aabb(model.vertices.iter().map(|v| v.point));
                let hull = aabb(
                    model
                        .vertices
                        .iter()
                        .map(|v| v.point)
                        .chain(model.edges.iter().flat_map(|e| {
                            e.curve.control_points.iter().map(|p| [p[0], p[1], p[2]])
                        }))
                        .chain(model.faces.iter().flat_map(|f| {
                            f.surface
                                .control_points
                                .iter()
                                .flatten()
                                .map(|p| [p[0], p[1], p[2]])
                        })),
                );
                for axis in 0..3 {
                    let (lo, hi) = (2 * axis, 2 * axis + 1);
                    assert!(
                        mesh[lo] >= hull[lo] - 1e-9 && mesh[hi] <= hull[hi] + 1e-9,
                        "{name} {operation} lod {segments}: mesh {mesh:?} leaves hull {hull:?}"
                    );
                    assert!(
                        mesh[lo] <= verts[lo] + 1e-3 && mesh[hi] >= verts[hi] - 1e-3,
                        "{name} {operation} lod {segments}: mesh {mesh:?} misses vertices {verts:?}"
                    );
                }
            }
        }
    }
}

/// The general way follows this pair; its results tessellate closed and share
/// out the material of the two bodies.
#[test]
fn a_torus_beside_the_seams_of_a_box_tessellates_closed() {
    let a = cuboid([0., 0., 0.], [10., 10., 10.]).unwrap();
    let b = transform::affine(
        &brep_core::torus(4., 1.).unwrap(),
        [
            [1., 0., 0., 0.3],
            [0., 1., 0., 0.7],
            [0., 0., 1., 0.4],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let [union, difference, intersection] =
        ["union", "difference", "intersection"].map(|operation| {
            let model = operations::boolean(&a, &b, operation).unwrap();
            for segments in [2, 4, 8] {
                let t = nurbs(&model, segments).unwrap();
                assert!(t.built.report.closed, "{operation} lod {segments}");
            }
            brep_core::analysis::mass_properties(&model, 1e-5, 2_000_000)
                .unwrap()
                .signed_volume_mm3
        });
    let torus = 8. * std::f64::consts::PI.powi(2);
    assert!((union + intersection - 1000. - torus).abs() < 1e-3);
    assert!((difference + intersection - 1000.).abs() < 1e-3);
    assert!(intersection > 1. && intersection < torus / 2.);
}
