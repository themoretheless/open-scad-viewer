use brep_core::{cuboid, cylinder, frustum, revolve_angle, sphere};
use geometry_bridge::brep::nurbs;

#[test]
fn curved_wall_with_differently_partitioned_opposite_rims_tessellates_closed() {
    use brep_core::edge_partition::{PcurveCut, partition_to_vertex};
    use nurbs_core::curve::Curve;

    let arc = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![-1., 0.], vec![0.25, -1.], vec![1., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let sides = Curve::from_polyline(vec![
        vec![1., 0.], vec![1., 1.], vec![-1., 1.], vec![-1., 0.],
    ]).unwrap();
    let model = brep_core::prism::extrude(&[vec![arc, sides]], 0., 1.).unwrap();
    let model = brep_core::transform::affine(&model, [
        [1., 1.5, 0., 0.], [1., 2., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ]).unwrap();
    let edge = model.edges.iter().position(|edge| {
        edge.curve.degree == 2 && edge.curve.control_points.iter().all(|p| p[2] == 0.)
    }).unwrap();
    let cuts: Vec<_> = model.loops.iter().enumerate().flat_map(|(wire, loop_)| {
        loop_.coedges.iter().enumerate().filter(|(_, use_)| use_.edge == edge)
            .map(move |(coedge, use_)| {
                let [a, b] = use_.pcurve.domain();
                PcurveCut { wire, coedge, parameter: a.midpoint(b) }
            })
    }).collect();
    let curve = &model.edges[edge].curve;
    let [a, b] = curve.domain();
    let split = a.midpoint(b);
    let vertex = curve.evaluate(split).unwrap().point.try_into().unwrap();
    let result = partition_to_vertex(&model, edge, split, &cuts, vertex, 1000).unwrap();
    for segments in [2, 4, 8, 12] {
        let mesh = nurbs(&result.model, segments).unwrap();
        assert!(mesh.built.report.closed);
        assert_eq!(mesh.built.report.non_manifold_edges, 0);
        assert_eq!(mesh.built.report.orientation_conflicts, 0);
    }
}

#[test]
fn sphere_and_both_cone_poles_tessellate_closed_at_each_lod() {
    for model in [
        sphere(3.).unwrap(),
        frustum(3., 0., 5.).unwrap(),
        frustum(0., 3., 5.).unwrap(),
    ] {
        for detail in [1, 2, 4, 8, 16, 32] {
            let t = nurbs(&model, detail)
                .unwrap_or_else(|e| panic!("LOD {detail}, faces {}: {e:?}", model.faces.len()));
            assert!(t.built.report.closed);
            assert_eq!(t.built.report.degenerate_triangles, 0);
            assert_eq!(t.built.report.non_manifold_edges, 0);
            assert_eq!(t.built.report.orientation_conflicts, 0);
            assert!(t.built.report.signed_volume_mm3 > 0.);
        }
    }
}

#[test]
fn partial_revolve_caps_share_side_tessellation_at_each_lod() {
    let profile = [[0., 0.], [3., 0.], [3., 4.], [0., 4.]];
    for angle in [0.01, 30., 90., 137., -30., -270.] {
        let model = revolve_angle(&profile, angle).unwrap();
        for detail in [1, 2, 4, 8, 16, 32] {
            let t = nurbs(&model, detail)
                .unwrap_or_else(|e| panic!("Angle {angle}, LOD {detail}: {e:?}"));
            assert!(t.built.report.closed);
            assert!(t.built.report.signed_volume_mm3 > 0.);
        }
    }
}

#[test]
fn very_small_partial_revolve_fails_explicitly_when_display_tolerance_collapses_sector() {
    let profile = [[0., 0.], [3., 0.], [3., 4.], [0., 4.]];
    let model = revolve_angle(&profile, 0.00001).unwrap();
    model.validate().unwrap();
    let error = match nurbs(&model, 32) {
        Ok(_) => return,
        Err(error) => error,
    };
    assert!(
        error.message.contains("manifold seams"),
        "Expected explicit display resolution refusal: {error:?}"
    );
}

#[test]
fn certified_planar_and_rational_cells_publish_two_sided_coverage() {
    for model in [
        cuboid([0., 0., 0.], [3., 4., 5.]).unwrap(),
        cylinder(3., 7.).unwrap(),
    ] {
        let certified = geometry_bridge::brep::certified_nurbs(&model, 0.02, 20_000).unwrap();
        assert!(certified.surface_to_mesh_deviation_mm <= 0.02);
        assert_eq!(
            certified.surface_to_mesh_deviation_mm,
            certified.mesh_to_surface_deviation_mm
        );
        assert!(certified.audit.ok);
        assert!(certified.naming_complete);
        assert_eq!(certified.context, certified.evidence.context);
        let report = &certified.tessellation.built.report;
        assert!(report.closed);
        assert_eq!(report.orientation_conflicts, 0);
        assert_eq!(report.non_manifold_edges, 0);
    }
}

#[test]
fn certified_tessellation_has_typed_budget_mutation_and_sphere_successor() {
    let cylinder = cylinder(100., 10.).unwrap();
    let error = match geometry_bridge::brep::certified_nurbs(&cylinder, 1e-12, 20_000) {
        Ok(_) => panic!("tiny tolerance unexpectedly certified"),
        Err(error) => error,
    };
    assert_eq!(error.code, "BREP_TESSELLATION_BUDGET_EXHAUSTED");
    let mut mutated = cuboid([0.; 3], [1.; 3]).unwrap();
    mutated.1.change_set.changes.clear();
    let error = match geometry_bridge::brep::certified_nurbs(&mutated, 0.1, 20_000) {
        Ok(_) => panic!("mutated naming unexpectedly certified"),
        Err(error) => error,
    };
    assert_eq!(error.code, "BREP_CERTIFIED_TESSELLATION_REFUSED");
    let sphere = geometry_bridge::brep::certified_nurbs(&sphere(2.).unwrap(), 0.1, 20_000).unwrap();
    assert_eq!(sphere.capability, "certified-brep-tessellation/2");
    assert!(sphere.surface_to_mesh_deviation_mm <= 0.1);
    assert!(sphere.tessellation.built.report.closed);
}

#[test]
fn rotated_holed_concave_boolean_chains_preserve_volume_and_manifold_seams() {
    let mut stock = brep_core::extrude_polygon_with_holes(
        &[[3., 2.], [3., 5.], [0., 5.], [0., 0.], [5., 0.], [5., 2.]],
        &[vec![[1., 1.], [1., 2.], [2., 2.], [2., 1.]]],
        0.,
        2.,
    )
    .unwrap();
    let mut cutter = cuboid([0., 0., -1.], [2.5, 6., 3.]).unwrap();
    let (sin, cos) = 0.37_f64.sin_cos();
    let rotate = |p: &mut [f64]| {
        let x = p[0];
        let y = p[1];
        p[0] = cos * x - sin * y;
        p[1] = sin * x + cos * y;
    };
    for model in [&mut stock, &mut cutter] {
        for vertex in &mut model.0.vertices {
            rotate(&mut vertex.point);
        }
        for edge in &mut model.0.edges {
            for p in &mut edge.curve.control_points {
                rotate(p);
            }
        }
        for face in &mut model.0.faces {
            for row in &mut face.surface.control_points {
                for p in row {
                    rotate(p);
                }
            }
        }
    }
    for (operation, volume, next_volume) in [
        ("intersection", 23., 60.),
        ("difference", 13., 73.),
        ("union", 73., 73.),
    ] {
        let result = brep_core::boolean(&stock, &cutter, operation).unwrap();
        let mesh = nurbs(&result, 2).unwrap();
        assert!(mesh.built.report.closed, "{operation}");
        assert!((mesh.built.report.signed_volume_mm3 - volume).abs() < 1e-6);
        let again = brep_core::boolean(&result, &cutter, "union").unwrap();
        let mesh = nurbs(&again, 2).unwrap();
        assert!(mesh.built.report.closed);
        assert!((mesh.built.report.signed_volume_mm3 - next_volume).abs() < 1e-6);
    }
}

#[test]
fn certified_display_levels_feed_the_viewer_lod_selector() {
    use geometry_bridge::brep::certified_display_levels;
    for model in [cylinder(3., 7.).unwrap(), sphere(2.).unwrap()] {
        let levels = certified_display_levels(&model, &[2, 4, 8])
            .unwrap()
            .expect("curved shells refine");
        assert_eq!(
            levels.iter().map(|l| l.0).collect::<Vec<_>>(),
            vec![2, 4, 8]
        );
        for pair in levels.windows(2) {
            assert!(pair[0].1 > pair[1].1, "bounds strictly decrease");
            assert!(pair[0].2.built.mesh.indices.len() < pair[1].2.built.mesh.indices.len());
        }
        for (_, bound, tessellation) in &levels {
            assert!(bound.is_finite() && *bound > 0.);
            assert!(tessellation.built.report.closed);
        }
        let ladder: Vec<_> = levels
            .iter()
            .map(|(_, bound, t)| nurbs_core::tessellation::lod::Level {
                triangle_count: t.built.mesh.indices.len() / 3,
                error_upper: *bound,
            })
            .collect();
        let request = |pixels_per_unit| nurbs_core::tessellation::lod::Request {
            pixels_per_unit,
            pixel_budget: 1.,
            triangle_budget: 100_000,
            hysteresis: 1.5,
        };
        let coarse_enough = 1. / ladder[0].error_upper;
        assert_eq!(
            nurbs_core::tessellation::lod::select(&ladder, None, request(coarse_enough * 0.5))
                .unwrap()
                .level,
            2
        );
        assert_eq!(
            nurbs_core::tessellation::lod::select(&ladder, Some(2), request(coarse_enough * 0.5))
                .unwrap()
                .level,
            1
        );
    }
    let planar = cuboid([0., 0., 0.], [3., 4., 5.]).unwrap();
    assert!(certified_display_levels(&planar, &[2, 4])
        .unwrap()
        .is_none());
    assert!(certified_display_levels(&planar, &[4, 2]).is_err());
    assert!(certified_display_levels(&planar, &[2]).is_err());
}
