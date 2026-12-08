use super::*;

#[test]
fn operand_type_mismatches_are_explicit_unsupported_regions() {
    // Every analytic pair cell certifies the type of both operands instead of
    // numerically subdividing a mismatched pair.
    let sphere = brep_core::analytic::sphere(2.).unwrap();
    let other_sphere = translated(&brep_core::analytic::sphere(2.).unwrap(), [2.5, 0., 0.]);
    let cylinder = brep_core::analytic::cylinder(2., 8.).unwrap();
    let other_cylinder = translated(
        &brep_core::analytic::cylinder(3., 8.).unwrap(),
        [3.5, 0., 0.],
    );
    let cone = brep_core::analytic::frustum(1., 3., 6.).unwrap();
    let other_cone = translated(
        &brep_core::analytic::frustum(4., 2., 4.).unwrap(),
        [0., 0., 1.],
    );
    let torus = brep_core::analytic::torus(3., 1.).unwrap();
    let other_torus = translated(
        &brep_core::analytic::torus(3., 5.2_f64.sqrt()).unwrap(),
        [0., 0., 3.],
    );
    let plane = plane_patch([-5., -5., 0.], [10., 0., 0.], [0., 10., 0.]);
    assert_typed_unresolved(
        &intersect_sphere_cylinder(&cylinder, &sphere, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_sphere_cylinder(&sphere, &cone, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_sphere_sphere(&sphere, &cylinder, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_cylinder_cylinder(&cylinder, &sphere, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_cone_cone(&cone, &cylinder, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_torus_torus(&torus, &sphere, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_sphere_torus(&sphere, &cylinder, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_plane_cone(&cylinder, &cone, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    assert_typed_unresolved(
        &intersect_plane_torus(&torus, &plane, Options::default()).unwrap(),
        UnresolvedReason::UnsupportedSurface,
    );
    // The mismatched pairs do not poison the matching types: the canonical
    // configurations still resolve when the operands are matched.
    let tall = brep_core::analytic::cylinder(1., 4.).unwrap();
    assert_resolved(
        &intersect_sphere_cylinder(&sphere, &tall, Options::default()).unwrap(),
        1,
    );
    assert_resolved(
        &intersect_sphere_sphere(&sphere, &other_sphere, Options::default()).unwrap(),
        1,
    );
    assert_resolved(
        &intersect_cylinder_cylinder(&cylinder, &other_cylinder, Options::default()).unwrap(),
        2,
    );
    assert_resolved(
        &intersect_cone_cone(&cone, &other_cone, Options::default()).unwrap(),
        1,
    );
    assert_resolved(
        &intersect_torus_torus(&torus, &other_torus, Options::default()).unwrap(),
        2,
    );
}

#[test]
fn curved_pair_options_are_validated_before_recognition() {
    let sphere = brep_core::analytic::sphere(2.).unwrap();
    let other_sphere = translated(&brep_core::analytic::sphere(2.).unwrap(), [2.5, 0., 0.]);
    let cylinder = brep_core::analytic::cylinder(2., 8.).unwrap();
    let other_cylinder = translated(
        &brep_core::analytic::cylinder(3., 8.).unwrap(),
        [3.5, 0., 0.],
    );
    let cone = brep_core::analytic::frustum(1., 3., 6.).unwrap();
    let other_cone = translated(
        &brep_core::analytic::frustum(4., 2., 4.).unwrap(),
        [0., 0., 1.],
    );
    let torus = brep_core::analytic::torus(3., 1.).unwrap();
    let other_torus = translated(
        &brep_core::analytic::torus(3., 5.2_f64.sqrt()).unwrap(),
        [0., 0., 3.],
    );
    let plane = plane_patch([-5., -5., 0.], [10., 0., 0.], [0., 10., 0.]);
    let rejected = |options: Options| {
        // Each curved cell validates the shared options before recognizing any
        // operand, so a degenerate limit is a typed error, never a fallback.
        assert!(intersect_sphere_cylinder(&sphere, &cylinder, options).is_err());
        assert!(intersect_sphere_sphere(&sphere, &other_sphere, options).is_err());
        assert!(intersect_cylinder_cylinder(&cylinder, &other_cylinder, options).is_err());
        assert!(intersect_cone_cone(&cone, &other_cone, options).is_err());
        assert!(intersect_torus_torus(&torus, &other_torus, options).is_err());
        assert!(intersect_sphere_torus(&sphere, &torus, options).is_err());
        assert!(intersect_plane_cone(&plane, &cone, options).is_err());
        assert!(intersect_plane_torus(&plane, &torus, options).is_err());
    };
    rejected(Options {
        distance_tolerance: 0.,
        ..Options::default()
    });
    rejected(Options {
        distance_tolerance: f64::NAN,
        ..Options::default()
    });
    rejected(Options {
        parameter_tolerance: -1.,
        ..Options::default()
    });
    rejected(Options {
        parameter_tolerance: f64::INFINITY,
        ..Options::default()
    });
    rejected(Options {
        max_depth: 0,
        ..Options::default()
    });
    rejected(Options {
        max_depth: 65,
        ..Options::default()
    });
    rejected(Options {
        max_boxes: 0,
        ..Options::default()
    });
    rejected(Options {
        max_boxes: 65_537,
        ..Options::default()
    });
    // The default limits stay valid for the same curved pairs.
    assert!(intersect_sphere_cylinder(&sphere, &cylinder, Options::default()).is_ok());
    assert!(intersect_sphere_sphere(&sphere, &other_sphere, Options::default()).is_ok());
    assert!(intersect_cylinder_cylinder(&cylinder, &other_cylinder, Options::default()).is_ok());
    assert!(intersect_cone_cone(&cone, &other_cone, Options::default()).is_ok());
    assert!(intersect_torus_torus(&torus, &other_torus, Options::default()).is_ok());
    assert!(intersect_sphere_torus(&sphere, &torus, Options::default()).is_ok());
    assert!(intersect_plane_cone(&plane, &cone, Options::default()).is_ok());
    assert!(intersect_plane_torus(&plane, &torus, Options::default()).is_ok());
}
