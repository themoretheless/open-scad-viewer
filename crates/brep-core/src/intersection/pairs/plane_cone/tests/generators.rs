use super::*;

fn verify(plane: &Model, cone: &Model, c: &PlaneConeComponent, tangent: bool, owners: usize) {
    let PlaneConeComponent::Line {
        curve,
        start,
        end,
        direction,
        contact,
        plane_uv,
        cone_uv,
        max_sample_residual,
    } = c
    else {
        panic!("expected generator {c:?}")
    };
    assert_eq!(
        *contact,
        if tangent {
            Contact::Tangent { multiplicity: 2 }
        } else {
            Contact::Boundary
        }
    );
    assert_eq!(contact.multiplicity(), if tangent { 2 } else { 1 });
    assert_eq!(cone_uv.len(), owners);
    assert_eq!(plane_uv.len(), 1);
    assert!(dot(sub(*end, *start), *direction) > 0.);
    assert!(*max_sample_residual <= 1e-11);
    for i in 0..=32 {
        let t = i as f64 / 32.;
        let reference = point3(&curve.evaluate(t).unwrap().point);
        let check = |m: &Model, patch: usize, arc: &Curve| {
            let uv = arc.evaluate(t).unwrap().point;
            assert!(uv.iter().all(|v| (0.0..=1.).contains(v)));
            let xyz = point3(&m.faces[patch].surface.evaluate(uv[0], uv[1]).unwrap().point);
            assert!(
                norm(sub(reference, xyz)) < 1e-11,
                "{reference:?} vs {xyz:?}"
            );
        };
        for lift in plane_uv {
            check(plane, lift.patch, &lift.arcs[0]);
        }
        for lift in cone_uv {
            check(cone, lift.patch, &lift.arcs[0]);
        }
    }
}

#[test]
fn tangent_generators_own_both_seam_arcs_even_when_the_taper_is_reversed() {
    for (r0, r1) in [(3., 1.), (1., 3.), (0., 3.), (3., 0.)] {
        for sign in [-1., 1.] {
            let cone = crate::analytic::frustum(r0, r1, 5.).unwrap();
            let plane = plane_patch(
                [sign * (2. * r0 - r1), -4., -5.],
                [0., 8., 0.],
                [3. * sign * (r1 - r0), 0., 15.],
            );
            let r = intersect_plane_cone(&plane, &cone, Options::default()).unwrap();
            assert_eq!(r.coverage, Coverage::NumericallyResolved);
            assert_eq!(r.components.len(), 1, "{r:?}");
            verify(&plane, &cone, &r.components[0], true, 2);
            let PlaneConeComponent::Line { start, end, .. } = r.components[0] else {
                unreachable!()
            };
            assert_eq!(start, [sign * r0, 0., 0.]);
            assert_eq!(end, [sign * r1, 0., 5.]);
        }
    }
}
#[test]
fn finite_rectangle_clips_both_non_seam_oblique_generators() {
    let cone = crate::analytic::frustum(3., 1., 5.).unwrap();
    // x=r(z)/2, so y = ±sqrt(3) r(z)/2. The patch covers 2.5<=z<=7.5.
    let plane = plane_patch([1., -5., 2.5], [0., 10., 0.], [-1., 0., 5.]);
    let r = intersect_plane_cone(&plane, &cone, Options::default()).unwrap();
    assert_eq!(r.components.len(), 2, "{r:?}");
    let mut signs = 0.;
    for c in &r.components {
        verify(&plane, &cone, c, false, 1);
        let PlaneConeComponent::Line { start, end, .. } = c else {
            unreachable!()
        };
        assert!((start[2] - 2.5).abs() < 1e-12);
        assert_eq!(end[2], 5.);
        assert!((end[1].abs() - 3_f64.sqrt() / 2.).abs() < 1e-12);
        signs += end[1].signum();
    }
    assert_eq!(signs, 0.);
}

#[test]
fn virtual_apex_is_absent_and_a_true_pole_is_clipped_by_the_patch() {
    for (r0, r1, z) in [(3., 1., 7.5), (3., 0., 5.), (0., 3., 0.)] {
        let cone = crate::analytic::frustum(r0, r1, 5.).unwrap();
        let run = |x| {
            intersect_plane_cone(
                &plane_patch([x, -4., z - 1.], [8., 0., 0.], [0., 8., 2.]),
                &cone,
                Options::default(),
            )
            .unwrap()
        };
        assert!(run(9.).components.is_empty());
        let r = run(-4.);
        assert!(r.unresolved.is_empty(), "{r:?}");
        if z == 7.5 {
            assert!(r.components.is_empty());
            continue;
        }
        let [
            PlaneConeComponent::Point {
                point,
                multiplicity: 2,
                cone_uv,
                ..
            },
        ] = &r.components[..]
        else {
            panic!("{r:?}")
        };
        assert_eq!(*point, [0., 0., z]);
        assert_eq!(cone_uv.len(), 4);
        assert_eq!(run(0.).coverage, Coverage::Incomplete);
    }
}
#[test]
fn one_ulp_translation_cannot_inherit_a_double_root() {
    let cone = crate::analytic::frustum(3., 1., 5.).unwrap();
    for x in [5_f64.next_down(), 5_f64.next_up()] {
        let plane = plane_patch([x, -4., -5.], [0., 8., 0.], [-6., 0., 15.]);
        let r = intersect_plane_cone(&plane, &cone, Options::default()).unwrap();
        assert!(r.components.is_empty() && !r.unresolved.is_empty(), "{r:?}");
    }
}
