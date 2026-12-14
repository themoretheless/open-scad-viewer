use super::super::{plane_sphere::plane_patch, *};
use crate::analytic::{sphere, sphere_exact, torus};

#[test]
fn both_sphere_charts_keep_the_entire_pole_and_boundary_membership() {
    let at = |x| plane_patch([x, -1., 2.], [2., 0., 0.], [0., 2., 0.]);
    for (s, collapsed) in [
        (sphere(2.).unwrap(), false),
        (sphere_exact(2.).unwrap(), true),
    ] {
        let run = |x, max_boxes| {
            intersect_plane_sphere(
                &at(x),
                &s,
                Options {
                    max_boxes,
                    ..Options::default()
                },
            )
            .unwrap()
        };
        for x in [-1., 0., -2.] {
            let r = run(x, 100);
            let [
                PlaneSphereComponent::Point {
                    point,
                    plane_uv,
                    sphere_uv,
                    multiplicity,
                    ..
                },
            ] = &r.components[..]
            else {
                panic!("{r:?}")
            };
            assert_eq!(*point, [0., 0., 2.]);
            assert_eq!(*plane_uv, [-x / 2., 0.5]);
            assert_eq!(*multiplicity, 2);
            assert_eq!(sphere_uv.len(), 4);
            for lift in sphere_uv {
                assert_eq!(lift.end_uv.is_some(), collapsed);
                let end = lift.end_uv.unwrap_or(lift.uv);
                for i in 0..=10 {
                    let [u, v] = std::array::from_fn(|j| {
                        lift.uv[j] + (end[j] - lift.uv[j]) * (i as f64 / 10.)
                    });
                    let p = point3(&s.faces[lift.patch].surface.evaluate(u, v).unwrap().point);
                    assert!(norm(sub(p, *point)) < 1e-12);
                }
            }
        }
        let miss = run(1e-12, 100);
        assert!(miss.components.is_empty() && miss.unresolved.is_empty());
        let exhausted = run(-1., 4);
        assert!(exhausted.components.is_empty());
        assert_eq!(
            exhausted.unresolved[0].reason,
            UnresolvedReason::BudgetExceeded
        );
        assert_eq!(exhausted.boxes_visited, 4);
    }
}

#[test]
fn tangency_at_one_third_is_proved_in_the_interior_and_on_a_seam() {
    // Direction (6,6,7) has length 11. At radius 33 the contact
    // (18,18,21) has chart coordinates (1/3,1/3).
    let plane = plane_patch([19., 31., 9.], [12., -12., 0.], [-14., -14., 24.]);
    let sphere33 = sphere(33.).unwrap();
    let r = intersect_plane_sphere(&plane, &sphere33, Options::default()).unwrap();
    let [
        PlaneSphereComponent::Point {
            point,
            plane_uv,
            sphere_uv,
            ..
        },
    ] = &r.components[..]
    else {
        panic!("{r:?}")
    };
    assert_eq!(*point, [18., 18., 21.]);
    assert_eq!(*plane_uv, [0.5, 0.5]);
    assert_eq!(sphere_uv.len(), 1);
    assert_eq!(sphere_uv[0].uv, [1. / 3.; 2]);
    // The same rational parameter on a meridian has two owners.
    let plane = plane_patch([-1., -6., 7.], [8., 0., -6.], [0., 12., 0.]);
    let r = intersect_plane_sphere(&plane, &sphere(5.).unwrap(), Options::default()).unwrap();
    let [
        PlaneSphereComponent::Point {
            point, sphere_uv, ..
        },
    ] = &r.components[..]
    else {
        panic!("{r:?}")
    };
    assert_eq!(*point, [3., 0., 4.]);
    assert_eq!(sphere_uv.len(), 2);
    assert!(sphere_uv.iter().all(|p| p.uv.contains(&(1. / 3.))));
}

#[test]
fn outer_torus_support_is_one_point_in_four_charts_and_no_one_ulp_snap() {
    let t = torus(3., 1.).unwrap();
    let run = |x| {
        intersect_plane_torus(
            &plane_patch([x, -3., -2.], [0., 6., 0.], [0., 0., 4.]),
            &t,
            Options::default(),
        )
        .unwrap()
    };
    for x in [-4., 4.] {
        let r = run(x);
        let [
            PlaneTorusComponent::Point {
                point,
                torus_uv,
                multiplicity,
                ..
            },
        ] = &r.components[..]
        else {
            panic!("{r:?}")
        };
        assert_eq!(*point, [x, 0., 0.]);
        assert_eq!(*multiplicity, 2);
        assert_eq!(torus_uv.len(), 4);
        for lift in torus_uv {
            assert!(lift.end_uv.is_none());
            let [u, v] = lift.uv;
            assert_eq!(
                t.faces[lift.patch].surface.evaluate(u, v).unwrap().point,
                *point
            );
        }
        assert!(!r.permits_topology_change());
        for near in [x.next_down(), x.next_up()] {
            let unresolved = run(near);
            assert!(unresolved.components.is_empty());
            assert_eq!(
                unresolved.unresolved[0].reason,
                UnresolvedReason::TangencyOrMultipleRoot
            );
        }
    }
}

#[test]
fn sub_sqrt_epsilon_tilt_does_not_snap_to_a_parallel_circle() {
    let angle = 6e-9_f64;
    assert_eq!(angle.cos(), 1.);
    let plane = |z| {
        plane_patch(
            [-5., -5., z - 5. * angle],
            [10., 0., 0.],
            [0., 10., 10. * angle],
        )
    };
    let first = plane(2.);
    let reason = UnresolvedReason::NearCoincidence;
    let opts = Options::default();
    let c = intersect_plane_cylinder(&first, &crate::analytic::cylinder(2., 5.).unwrap(), opts)
        .unwrap();
    assert!(c.components.is_empty());
    assert_eq!(c.unresolved[0].reason, reason);
    let f =
        intersect_plane_cone(&first, &crate::analytic::frustum(1., 3., 5.).unwrap(), opts).unwrap();
    assert!(f.components.is_empty());
    assert_eq!(f.unresolved[0].reason, reason);
    let t = intersect_plane_torus(&plane(0.), &torus(3., 1.).unwrap(), opts).unwrap();
    assert!(t.components.is_empty());
    assert_eq!(t.unresolved[0].reason, reason);
}

#[test]
fn double_parallel_keeps_both_quadrant_rows_over_every_clipped_arc() {
    let model = torus(3., 1.).unwrap();
    for h in [-1., 1.] {
        for x in [-5., -1., 0.5, 2.9, 4.] {
            let plane = plane_patch([x, -5., h], [10., 0., 0.], [0., 10., 0.]);
            let report = intersect_plane_torus(&plane, &model, Options::default()).unwrap();
            assert!(report.unresolved.is_empty(), "{report:?}");
            if x > 3. {
                assert!(report.components.is_empty());
                continue;
            }
            assert!(!report.components.is_empty());
            for part in report.components {
                let PlaneTorusComponent::Circle {
                    curve,
                    contact,
                    full,
                    torus_uv,
                    ..
                } = part
                else {
                    panic!("expected a circle")
                };
                assert_eq!(contact, Contact::Tangent { multiplicity: 2 });
                assert_eq!(full, x < -3.);
                assert_eq!(torus_uv.len() % 2, 0);
                for side in 0..=1 {
                    let pieces = torus_uv
                        .iter()
                        .skip(side)
                        .step_by(2)
                        .map(|p| CylinderPatchCurve {
                            patch: p.patch,
                            arcs: p.arcs.clone(),
                        })
                        .collect::<Vec<_>>();
                    conic_lifts::verify_lifts(&model, &curve, Some(&pieces));
                }
            }
        }
    }
}

fn ball(center: [f64; 3], radius: f64, pole: bool) -> crate::Model {
    let model = if pole {
        sphere_exact(radius)
    } else {
        sphere(radius)
    }
    .unwrap();
    super::super::test_utils::translated(&model, center)
}
fn verify_wall_point(
    sphere: &crate::Model,
    solid: &crate::Model,
    hit: &SphereWallPoint,
    point: [f64; 3],
    inside: bool,
    cap: bool,
) {
    assert_eq!(hit.point, point);
    assert_eq!((hit.internal, hit.cap), (inside, cap));
    assert_eq!(hit.wall_uv.len(), if cap { 1 } else { 2 });
    for (model, owners) in [(sphere, &hit.sphere_uv), (solid, &hit.wall_uv)] {
        assert!(!owners.is_empty());
        for owner in owners {
            let [u, v] = owner.uv;
            let p = point3(
                &model.faces[owner.patch]
                    .surface
                    .evaluate(u, v)
                    .unwrap()
                    .point,
            );
            assert!(norm(sub(p, point)) < 1e-12);
        }
    }
}

#[test]
fn off_axis_double_points_on_finite_disks_and_straight_generators() {
    let tube = crate::analytic::cylinder(2., 8.).unwrap();
    for pole in [false, true] {
        for (center, expected, inside, cap) in [
            ([3., 0., 4.], [2., 0., 4.], false, false),
            ([1., 0., 4.], [2., 0., 4.], true, false),
            ([0., -3., 2.], [0., -2., 2.], false, false),
            ([0.5, 0., 1.], [0.5, 0., 0.], true, true),
            ([0., 0.5, 9.], [0., 0.5, 8.], false, true),
        ] {
            let b = ball(center, 1., pole);
            let r = intersect_sphere_cylinder(&b, &tube, Options::default()).unwrap();
            let [SphereCylinderComponent::Point(hit)] = &r.components[..] else {
                panic!("{center:?} {r:?}")
            };
            verify_wall_point(&b, &tube, hit, expected, inside, cap);
            assert!(r.unresolved.is_empty());
            assert!(!r.permits_topology_change());
        }
    }
    for x in [3_f64.next_down(), 3_f64.next_up()] {
        let b = ball([x, 0., 4.], 1., false);
        let r = intersect_sphere_cylinder(&b, &tube, Options::default()).unwrap();
        assert!(r.components.is_empty());
        assert_eq!(
            r.unresolved[0].reason,
            UnresolvedReason::TangencyOrMultipleRoot
        );
    }
}

#[test]
fn sloped_seam_gives_a_double_point_for_either_direction_of_taper() {
    for (bottom, top, z) in [(2., 8., 1.), (8., 2., -1.)] {
        let cone = crate::analytic::frustum(bottom, top, 8.).unwrap();
        for (center, radius, inside) in [
            ([9., 0., 4. - 3. * z], 5., false),
            ([4., 0., 4. + 0.75 * z], 1.25, true),
        ] {
            let b = ball(center, radius, false);
            let r = intersect_sphere_cone(&b, &cone, Options::default()).unwrap();
            let [SphereConeComponent::Point(hit)] = &r.components[..] else {
                panic!("{center:?} {r:?}")
            };
            verify_wall_point(&b, &cone, hit, [5., 0., 4.], inside, false);
        }
    }
}

#[test]
fn regularized_support_preserves_the_retained_operand_in_both_orders() {
    use crate::analytic_boolean::analytic_boolean;
    use crate::boolean;
    let cyl = crate::analytic::cylinder(2., 8.).unwrap();
    let cone = crate::analytic::frustum(2., 8., 8.).unwrap();
    for (wall, inner, outer, p) in [
        (
            &cyl,
            ball([1., 0., 4.], 1., false),
            ball([3., 0., 4.], 1., true),
            [2., 0., 4.],
        ),
        (
            &cyl,
            ball([0.5, 0., 1.], 1., true),
            ball([0.5, 0., -1.], 1., false),
            [0.5, 0., 0.],
        ),
        (
            &cone,
            ball([4., 0., 4.75], 1.25, false),
            ball([9., 0., 1.], 5., false),
            [5., 0., 4.],
        ),
    ] {
        for reverse in [true, false] {
            let (a, b, expected) = if reverse {
                (wall, &inner, SupportRelation::SecondInsideFirst)
            } else {
                (&inner, wall, SupportRelation::FirstInsideSecond)
            };
            let (r, mut cert) = analytic_boolean(a, b, "intersection").unwrap();
            assert_eq!(r, inner);
            assert!(cert.permits_topology_change() && !cert.imprint_authored);
            let contact = cert.support_contact.as_mut().unwrap();
            assert_eq!(contact.point, p);
            assert_eq!(contact.relation, expected);
            for (model, lifts) in [(a, &contact.first_uv), (b, &contact.second_uv)] {
                for lift in lifts {
                    let [u, v] = lift.uv;
                    let q = point3(
                        &model.faces[lift.patch]
                            .surface
                            .evaluate(u, v)
                            .unwrap()
                            .point,
                    );
                    assert!(norm(sub(q, p)) < 1e-12);
                }
            }
            contact.first_uv[0].uv[0] = f64::NAN;
            assert!(!cert.permits_topology_change());
            assert_eq!(boolean(a, b, "union").unwrap(), *wall);
            let (a, b) = if reverse {
                (wall, &outer)
            } else {
                (&outer, wall)
            };
            assert!(boolean(a, b, "intersection").unwrap().faces.is_empty());
            assert_eq!(boolean(a, b, "difference").unwrap(), *a);
            assert_eq!(
                boolean(a, b, "union").unwrap_err().code,
                "BREP_NONMANIFOLD_CONTACT"
            );
        }
        assert!(
            boolean(&inner, wall, "difference")
                .unwrap()
                .bodies
                .is_empty()
        );
        assert_eq!(
            boolean(wall, &inner, "difference").unwrap_err().code,
            "BREP_NONMANIFOLD_CONTACT"
        );
    }
}

#[test]
fn supporting_separators_and_subdivision_are_charged_before_publication() {
    let cone = crate::analytic::frustum(2., 8., 8.).unwrap();
    let inner = ball([4., 0., 4.75], 1.25, false);
    let query = |max_boxes| {
        intersect_sphere_cone(
            &inner,
            &cone,
            Options {
                max_boxes,
                ..Options::default()
            },
        )
        .unwrap()
    };
    let report = query(256);
    let needed = report.boxes_visited;
    assert!(report.unresolved.is_empty());
    assert_eq!(report.components.len(), 1);
    for bound in [1, 2, 7, needed - 1] {
        let r = query(bound);
        assert_eq!(r.boxes_visited, bound);
        assert!(r.components.is_empty());
        assert_eq!(r.unresolved[0].reason, UnresolvedReason::BudgetExceeded);
    }
    assert_eq!(query(needed).components.len(), 1);
}
