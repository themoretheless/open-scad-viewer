use super::*;
#[test]
fn moving_hollow_tensor_sides_fit_shared_exact_work_budget() {
    let ring = |radius: f64, z: f64, f: f64| {
        let h = f.hypot(1.);
        [
            [[radius, 0.], [radius, radius], [0., radius]],
            [[0., radius], [-radius, radius], [-radius, 0.]],
            [[-radius, 0.], [-radius, -radius], [0., -radius]],
            [[0., -radius], [radius, -radius], [radius, 0.]],
        ]
        .into_iter()
        .map(|points| nurbs_core::curve::Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: points
                .into_iter()
                .map(|xy| vec![2. * xy[0], xy[1] / h, z - xy[1] * f / h])
                .collect(),
            weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
            periodic: false,
        })
        .collect::<Vec<_>>()
    };
    let mut sections = (0..=8)
        .map(|i| {
            let f = i as f64 / 8.;
            let outer = ring(0.5, 10. * f, f);
            let hole = ring(0.25, 10. * f, f)
                .into_iter()
                .rev()
                .map(|c| c.reverse().unwrap())
                .collect();
            vec![outer, hole]
        })
        .collect::<Vec<_>>();
    for (index, z) in [(0, 0.), (8, 10.)] {
        let flat = sections[index]
            .iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        let projected = nurbs_core::section_projection::project(
            &flat,
            2,
            [0., 0.],
            z,
            2_f64.powi(-40),
            0.6,
            1000000,
        )
        .unwrap()
        .curves
        .unwrap();
        sections[index] = vec![projected[..4].to_vec(), projected[4..].to_vec()];
    }
    let model = crate::rational_section_loft(&sections).unwrap();
    assert_eq!(model.faces.len(), 66);
    let report = verify_exact(&model, 1000000).unwrap();
    assert!(
        report.all_equal && report.all_joins_exact,
        "work={} unresolved={:?}",
        report.work,
        report
            .uses
            .iter()
            .filter(|u| !u
                .decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal))
            .collect::<Vec<_>>()
    );
    assert!(report.work < 1000000);
    let partial = verify_exact(&model, report.work - 1).unwrap();
    assert!(!partial.all_equal && partial.work < report.work);
    assert_eq!(partial.uses.len(), report.uses.len());
}
#[test]
fn exact_closure_survives_a_nonplanar_bilinear_warp_and_weight_scaling() {
    let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    // z -> z + xy/4: top/bottom become bilinear graphs. Every box edge
    // has constant x or y, so its exact image remains a straight segment.
    for v in &mut m.vertices {
        v.point[2] += v.point[0] * v.point[1] / 4.;
    }
    for e in &mut m.edges {
        for p in &mut e.curve.control_points {
            p[2] += p[0] * p[1] / 4.;
        }
        for w in &mut e.curve.weights {
            *w *= 3.;
        }
    }
    for f in &mut m.faces {
        for row in &mut f.surface.control_points {
            for p in row {
                p[2] += p[0] * p[1] / 4.;
            }
        }
        for row in &mut f.surface.weights {
            for w in row {
                *w *= 2.;
            }
        }
    }
    m.validate().unwrap();
    let r = verify_exact(&m, 1000000).unwrap();
    assert!(r.all_equal);
    assert!(r.all_joins_exact);
    assert_eq!(r.joins.len(), 6);
    assert_eq!(r.uses.len(), 24);
    let needed = r.work;
    assert!(needed > 0 && needed < 1000000);
    assert!(verify_exact(&m, needed).unwrap().all_equal);
    let partial = verify_exact(&m, needed - 1).unwrap();
    assert!(!partial.all_equal);
    assert!(partial.work < needed);
    assert_eq!(partial.uses.len(), 24);
}
#[test]
fn exact_closure_uses_native_endpoints_of_an_unclamped_use() {
    let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    let outer = model.faces[0].outer;
    let pcurve = &mut model.0.loops[outer].coedges[0].pcurve;
    let a = &pcurve.control_points[0];
    let b = &pcurve.control_points[1];
    pcurve.control_points = [-0.25, 0.25, 0.75, 1.25]
        .map(|t| a.iter().zip(b).map(|(a, b)| a + t * (b - a)).collect())
        .to_vec();
    pcurve.degree = 2;
    pcurve.knots = vec![-2., -1., 0., 1., 2., 3., 4.];
    pcurve.weights = vec![1.; 4];
    model.validate().unwrap();

    let report = verify_exact(&model, 1_000_000).unwrap();
    assert!(report.all_joins_exact);
    let short = verify_exact(&model, 1).unwrap();
    assert!(!short.all_joins_exact);
    assert!(short.work <= 1);
}
#[test]
fn exact_closure_distinguishes_a_subtolerance_gap_and_keeps_every_use() {
    let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    let r = verify_exact(&m, 1000000).unwrap();
    assert!(r.all_equal);
    assert!(r.all_joins_exact);
    assert_eq!(r.joins.len(), 6);
    assert_eq!(r.uses.len(), 24);
    assert!(r.work <= 1000000);
    let partial = verify_exact(&m, 1).unwrap();
    assert!(!partial.all_equal);
    assert_eq!(partial.uses.len(), 24);
    assert!(partial.work <= 1);
    m.edges[0].curve.control_points[0][2] += 1e-12;
    assert!(verify(&m, 10000).unwrap().complete);
    let before = format!("{m:?}");
    let r = verify_exact(&m, 1000000).unwrap();
    assert!(!r.all_equal);
    assert!(r.uses.iter().any(|u| {
        u.decision
            .as_ref()
            .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
    }));
    assert_eq!(format!("{m:?}"), before);
}
#[test]
fn exhaustion_preserves_all_boundary_uses_without_mutation() {
    let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    let before = format!("{model:?}");
    let result = verify(&model, 1).unwrap();
    assert!(!result.complete);
    assert_eq!(result.cells, 1);
    assert_eq!(result.uses.len(), 24);
    assert_eq!(result.uses[0].status, Status::WithinTolerance);
    assert!(
        result.uses[1..]
            .iter()
            .all(|u| u.status == Status::Unresolved)
    );
    assert_eq!(format!("{model:?}"), before);
}
#[test]
fn cylinder_and_sphere_boundary_charts_at_model_tolerance() {
    for model in [crate::cylinder(2., 3.).unwrap(), crate::sphere(2.).unwrap()] {
        let report = verify(&model, 4096).unwrap();
        assert!(report.complete);
        assert_eq!(report.uses.len(), 24);
        assert!(
            report
                .uses
                .iter()
                .all(|u| u.status == Status::WithinTolerance)
        );
    }
}
#[test]
fn lifted_periodic_uv_uses_the_same_wrap_in_validation_and_diagnostics() {
    let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    let face = &mut model.faces[0];
    face.surface
        .control_points
        .push(face.surface.control_points[0].clone());
    face.surface.weights.push(face.surface.weights[0].clone());
    face.surface.knots_u = vec![-1., 0., 1., 2., 3.];
    face.surface.periodic_u = true;
    let wire = face.outer;
    for coedge in &mut model.loops[wire].coedges {
        for uv in &mut coedge.pcurve.control_points {
            uv[0] += 2.;
        }
    }
    let before = format!("{model:?}");
    assert!(model.validate().is_ok());
    let result = verify(&model, 10_000).unwrap();
    assert!(result.complete);
    assert_eq!(result.uses.len(), 24);
    assert!(model.validate().is_ok());
    assert_eq!(format!("{model:?}"), before);
    // A literal whole-period lift is valid. A fractional shift changes
    // the represented boundary and must still fail both validators.
    let mut displaced = model.clone();
    for coedge in &mut displaced.loops[wire].coedges {
        for uv in &mut coedge.pcurve.control_points {
            uv[0] += 0.25;
        }
    }
    assert!(displaced.validate().is_err());
    assert!(!verify(&displaced, 10_000).unwrap().complete);
}
#[test]
fn sampled_mismatch_gets_a_local_diagnostic_and_bad_indices_still_refuse() {
    let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    for row in &mut model.faces[0].surface.control_points {
        for cp in row {
            cp[2] += 0.125;
        }
    }
    assert!(model.validate().is_err());
    let result = verify(&model, 10_000).unwrap();
    assert!(!result.complete);
    let bad: Vec<_> = result
        .uses
        .iter()
        .filter(|u| u.status == Status::Mismatch)
        .collect();
    assert_eq!(bad.len(), 4);
    assert!(
        bad.iter()
            .all(|u| u.face == 0 && u.witness_distance.unwrap()[0] > model.tolerance_mm)
    );
    model.loops[0].coedges[0].edge = usize::MAX;
    assert!(verify(&model, 10_000).is_err());
}
#[test]
fn every_cube_boundary_use_can_be_proven() {
    let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
    let result = verify(&model, 24).unwrap();
    assert!(result.complete);
    assert_eq!(result.uses.len(), 24);
    assert_eq!(result.cells, 24);
    assert!(
        result
            .uses
            .iter()
            .all(|u| u.status == Status::WithinTolerance)
    );
}

#[test]
fn partial_annular_ruled_support_closes_every_authored_boundary_exactly() {
    let model =
        crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
    let before = format!("{model:?}");
    let r = verify_exact(&model, 1_000_000).unwrap();
    assert!(r.all_equal && r.all_joins_exact);
    assert_eq!(r.uses.len(), 108);
    assert!(r.work <= 1_000_000);
    assert!(r.uses.iter().all(|u| {
        u.decision
            .as_ref()
            .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal)
    }));
    assert_eq!(format!("{model:?}"), before);
}
#[test]
fn partial_annular_exact_boundaries_cover_scale_radius_and_direction_matrix() {
    for scale in [0.1, 1., 10.] {
        for radius in [0.5, 1.25, 2.] {
            for direction in [-1., 1.] {
                let model = crate::circular_blend::partial_annular_quarter(
                    20. * scale,
                    5. * scale,
                    6. * scale,
                    radius * scale,
                    direction,
                    1e-7 * scale,
                )
                .unwrap();
                let r = verify_exact(&model, 1_000_000).unwrap();
                assert!(
                    r.all_equal && r.all_joins_exact,
                    "scale={scale} radius={radius} direction={direction}: {r:?}"
                );
                assert_eq!(r.uses.len(), 108);
            }
        }
    }
}
#[test]
fn sphere_charts_have_global_perspective_injectivity() {
    for radius in [2., 3., 1e-5, 1e6] {
        let model = crate::sphere(radius).unwrap();
        let before = format!("{model:?}");
        for (index, face) in model.faces.iter().enumerate() {
            let basis = [[1., 0., 0., 0.], [0., 1., 0., 0.]];
            let denominator = [0., 0., if index < 4 { 1. } else { -1. }, radius];
            let q = nurbs_core::surface_injectivity::certify_projective_projection(
                &face.surface,
                basis,
                denominator,
                16,
            )
            .unwrap();
            assert!(q.is_some(), "radius={radius}, face={index}, q={q:?}");
            assert!(
                nurbs_core::surface_injectivity::certify_projective_projection(
                    &face.surface,
                    basis,
                    denominator,
                    15
                )
                .unwrap()
                .is_none()
            );
        }
        assert_eq!(format!("{model:?}"), before);
    }
}
#[test]
fn sphere_equator_uses_exact_rational_circle_traversal() {
    // Radius 3 makes the stereographic control coordinates binary-exact,
    // separating circle parameterization from control-coordinate rounding.
    let model = crate::sphere(3.).unwrap();
    let before = format!("{model:?}");
    let r = verify_exact(&model, 1000000).unwrap();
    assert!(r.all_equal, "{:?}", r.uses);
    assert!(r.all_joins_exact);
    assert_eq!(format!("{model:?}"), before);
    // Radius 2 still requires nonbinary 4/3 surface coordinates. A
    // tolerance-qualified sphere must not acquire an exact volume claim.
    let rounded = crate::sphere(2.).unwrap();
    assert!(verify(&rounded, 4096).unwrap().complete);
    let r = verify_exact(&rounded, 1000000).unwrap();
    assert!(!r.all_equal);
    assert!(r.uses.iter().any(|u| {
        u.decision
            .as_ref()
            .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
    }));
}
