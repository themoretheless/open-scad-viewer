use brep_core::shell_thickness::{Limits, Stop, thicken_patch_with_cap};
use nurbs_core::surface::Surface;
fn patch() -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.2]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}
fn cap(s: &Surface, d: f64) -> Surface {
    let mut c = s.clone();
    for p in c.control_points.iter_mut().flatten() {
        p[2] += d;
    }
    c
}
#[test]
fn nonplanar_skin_separates_normal_and_sewing_tolerances() {
    for d in [-0.1, 0.1] {
        let s = patch();
        let c = cap(&s, d);
        let r = thicken_patch_with_cap(&s, &c, d, 0.05, 4096, 1e-7, Limits::default()).unwrap();
        assert_eq!(r.stop, Stop::ConstructedCertifiedNormalDisplacement);
        let model = r.model.as_ref().unwrap();
        assert_eq!(model.faces[0].surface, s);
        assert_eq!(model.faces[1].surface, c);
        assert_eq!(model.faces.len(), 6);
        assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
        assert!(r.continuous_thickness_error_upper.unwrap() <= 0.05);
        assert!(r.rounding_inclusive_thickness_certified);
        assert!(r.max_sampled_thickness_deviation.is_none());
        assert!(!r.solid_geometry_certified);
        assert!(r.agreement.unwrap().complete);
    }
}
#[test]
fn rejected_and_unresolved_caps_never_return_models() {
    let s = patch();
    let c = cap(&s, 0.1);
    let r = thicken_patch_with_cap(&s, &c, 0.1, 1e-12, 1, 1e-7, Limits::default()).unwrap();
    assert_eq!(r.stop, Stop::NormalOffsetUnresolved);
    assert!(r.model.is_none());
    let c = cap(&s, -0.1);
    let r = thicken_patch_with_cap(&s, &c, 0.1, 0.01, 4096, 1e-7, Limits::default()).unwrap();
    assert_eq!(r.stop, Stop::NormalOffsetExceedsTolerance);
    assert!(r.model.is_none());
}

#[test]
fn generated_caps_use_the_saved_rational_basis_and_do_not_promote_sampling() {
    use brep_core::shell_thickness::thicken_patch_certified;
    let mut s = patch();
    s.control_points[1][1][2] = 0.;
    s.weights = vec![vec![1., 1.25], vec![0.75, 1.5]];
    for d in [-0.25, 0.25] {
        let r = thicken_patch_certified(&s, d, 1e-7, 100000, 1e-6, Limits::default()).unwrap();
        assert_eq!(r.stop, Stop::ConstructedCertifiedNormalDisplacement);
        assert!(r.rounding_inclusive_thickness_certified);
        assert!(!r.solid_geometry_certified);
        assert!(r.agreement.as_ref().unwrap().complete);
        assert!(r.continuous_thickness_error_upper.unwrap() <= 1e-7);
        let model = r.model.unwrap();
        assert_eq!(model.faces[0].surface, s);
        assert_eq!(model.faces[1].surface.weights, s.weights);
        for p in model.faces[1].surface.control_points.iter().flatten() {
            assert!((p[2] - d).abs() <= 1e-7);
        }
    }
    let unresolved =
        thicken_patch_certified(&patch(), 0.01, 1e-10, 1, 1e-5, Limits::default()).unwrap();
    assert!(matches!(
        unresolved.stop,
        Stop::NormalOffsetExceedsTolerance | Stop::NormalOffsetUnresolved
    ));
    assert!(unresolved.model.is_none());
    assert!(!unresolved.rounding_inclusive_thickness_certified);
    assert!(thicken_patch_certified(&s, 0.1, 0., 1000, 1e-6, Limits::default()).is_err());
    assert!(thicken_patch_certified(&s, 0.1, 1e-6, 0, 1e-6, Limits::default()).is_err());
}

#[test]
fn signed_solid_mode_requires_the_actual_six_face_volume() {
    use brep_core::shell_thickness::thicken_patch_solid;
    let s = patch();
    for d in [-0.1, 0.1] {
        let b = cap(&s, d);
        let report =
            thicken_patch_solid(&s, Some(&b), d, 0.05, 4096, 1e-7, Limits::default()).unwrap();
        assert_eq!(report.stop, Stop::ConstructedCertifiedSolid);
        assert!(report.solid_geometry_certified);
        let volume = report.embedding.as_ref().unwrap();
        assert_eq!(volume.orientation, Some(if d > 0. { 1 } else { -1 }));
        let model = report.model.unwrap();
        assert_eq!(model.faces[0].surface, s);
        assert_eq!(model.faces[1].surface, b);
        assert_eq!(model.shells.len(), 1);
        assert!(model.shells[0].closed);
        assert_eq!(
            model.validate_continuous(4096).unwrap().boundary_edge_count,
            0
        );
    }
}

#[test]
fn loose_normal_bounds_must_not_approve_the_wrong_side() {
    use brep_core::shell_thickness::thicken_patch_solid;
    let mut s = patch();
    s.control_points[1][1][2] = 0.;
    let b = cap(&s, -0.1);
    let r = thicken_patch_solid(&s, Some(&b), 0.1, 0.25, 1000, 1e-7, Limits::default()).unwrap();
    assert_eq!(r.stop, Stop::VolumeOrientationMismatch);
    assert!(r.rounding_inclusive_thickness_certified);
    assert_eq!(r.embedding.unwrap().orientation, Some(-1));
    assert!(r.model.is_none());
    assert!(!r.solid_geometry_certified);
}

fn quarter(r: f64) -> Surface {
    let mut s = patch();
    s.degree_u = 2;
    s.knots_u = vec![2., 2., 2., 7., 7., 7.];
    s.control_points = [[r, 0.], [r, r], [0., r]]
        .into_iter()
        .map(|[x, y]| vec![vec![x, y, 0.], vec![x, y, 3.]])
        .collect();
    s.weights = vec![
        vec![1.; 2],
        vec![std::f64::consts::FRAC_1_SQRT_2; 2],
        vec![1.; 2],
    ];
    s
}
#[test]
fn exact_quarter_tube_normal_proof_does_not_spend_the_volume_budget() {
    use brep_core::shell_thickness::thicken_patch_solid;
    for d in [-0.25, 0.25] {
        let s = quarter(2.);
        let b = quarter(2. + d);
        let result = |cells| {
            thicken_patch_solid(&s, Some(&b), d, 1e-8, cells, 1e-7, Limits::default()).unwrap()
        };
        let q = result(10000);
        assert_eq!(q.stop, Stop::ConstructedCertifiedSolid);
        assert_eq!(q.normal_offset_certificate.unwrap().cells, 1);
        let volume = q.embedding.unwrap();
        assert!(volume.cells > 1);
        assert_eq!(volume.orientation, Some(if d > 0. { 1 } else { -1 }));
        assert_eq!(q.model.unwrap().faces[1].surface, b);
        let r = result(volume.cells - 1);
        assert_eq!(r.stop, Stop::VolumeEmbeddingUnresolved);
        assert!(r.rounding_inclusive_thickness_certified);
        assert!(r.agreement.unwrap().complete);
        assert!(!r.solid_geometry_certified);
        assert!(r.model.is_none());
    }
}
