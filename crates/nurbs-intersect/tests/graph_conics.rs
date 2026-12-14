use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Coverage, Options, Plane, SurfacePlaneComponent as PC, SurfaceSurfaceComponent as SC,
    surface_plane, surface_surface,
};

fn patch(height: impl Fn(usize, usize) -> f64) -> Surface {
    nurbs_core::patches::bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 / 2., j as f64 / 2., height(i, j)])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn q(i: usize) -> f64 {
    [0.25, -0.25, 0.25][i]
}
fn saddle(i: usize, j: usize) -> f64 {
    i as f64 * j as f64 / 4.
}
fn z() -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset: 0.,
    }
}
fn disk(i: usize, j: usize) -> f64 {
    q(i) + q(j) - 0.0625
}

#[test]
fn oval_on_a_biquadratic_patch_keeps_four_rational_quarters() {
    let s = patch(disk);
    let r = surface_plane(&s, z(), Options::default()).unwrap();
    assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
    assert_eq!(r.components.len(), 4);
    for c in &r.components {
        let PC::Curve { trace, .. } = c else {
            panic!("{c:?}")
        };
        let curve = trace.to_curve().unwrap();
        let [lo, hi] = curve.domain();
        for i in 0..=32 {
            let t = f64::from(i) / 32.;
            let p = trace.evaluate(t).unwrap();
            let xyz = curve.evaluate(lo + t * (hi - lo)).unwrap().point;
            let [x, y, z] = p.point;
            assert!(((x - 0.5).powi(2) + (y - 0.5).powi(2) - 0.0625).abs() < 1e-12);
            assert!(z.abs() < 1e-12 && p.plane_residual < 1e-12);
            assert!(xyz.iter().zip(p.point).all(|(a, b)| (a - b).abs() < 1e-9));
        }
    }
}

#[test]
fn two_curved_graphs_meet_in_a_spatial_oval_with_distinct_uv_clocks() {
    let mut a = patch(|i, j| saddle(i, j) + disk(i, j));
    let mut b = patch(saddle);
    a.knots_u = vec![2., 2., 2., 8., 8., 8.];
    b.knots_v = vec![-8., -8., -8., -4., -4., -4.];
    for (x, y) in [(&a, &b), (&b, &a)] {
        let r = surface_surface(x, y, Options::default()).unwrap();
        assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
        assert_eq!(r.components.len(), 4);
        let mut vertices = Vec::new();
        for c in r.components {
            let SC::Curve { first, second, .. } = c else {
                panic!("{c:?}")
            };
            for i in 0..=24 {
                let t = f64::from(i) / 24.;
                let a = first.evaluate(t).unwrap();
                let b = second.evaluate(t).unwrap();
                assert!(
                    a.point
                        .iter()
                        .zip(b.point)
                        .all(|(x, y)| (x - y).abs() < 1e-12)
                );
                let [x, y, z] = a.point;
                assert!((x * y - z).abs() < 1e-12);
            }
            vertices.push([
                first.evaluate(0.).unwrap().uv,
                first.evaluate(1.).unwrap().uv,
            ]);
        }
        for segment in &vertices {
            assert_eq!(
                vertices.iter().filter(|next| next[0] == segment[1]).count(),
                1
            );
        }
    }
}

#[test]
fn isolated_contact_and_true_empty_are_distinct_at_the_same_tolerance() {
    let other = patch(saddle);
    for (k, count) in [(0., 1usize), (2_f64.powi(-38), 0)] {
        let a = patch(|i, j| q(i) + q(j) + k);
        let b = patch(|i, j| saddle(i, j) + q(i) + q(j) + k);
        let plane = surface_plane(&a, z(), Options::default()).unwrap();
        assert_eq!(plane.coverage, Coverage::NumericallyResolved, "{plane:?}");
        assert_eq!(plane.components.len(), count);
        let pair = surface_surface(&b, &other, Options::default()).unwrap();
        assert_eq!(pair.coverage, Coverage::NumericallyResolved, "{pair:?}");
        assert_eq!(pair.components.len(), count);
        if count != 0 {
            let SC::Point { first, second, .. } = &pair.components[0] else {
                panic!()
            };
            assert_eq!(first.uv, [0.5, 0.5]);
            assert_eq!(second.point, [0.5, 0.5, 0.25]);
        }
    }
}
#[test]
fn a_perturbed_polynomial_gets_its_own_bounded_traces_and_respects_budget() {
    let mut a = patch(disk);
    let r = surface_plane(
        &a,
        z(),
        Options {
            max_boxes: 2,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(r.coverage, Coverage::Incomplete);
    assert!(r.boxes_visited <= 2 && r.components.is_empty());
    a.control_points[2][2][2] = a.control_points[2][2][2].next_up();
    let r = surface_plane(&a, z(), Options::default()).unwrap();
    // The perturbation introduces u²v². Reusing the four conic quarters
    // would silently discard it. The quadratic-in-v solver works directly
    // on this different residual, with a numerical storage error only.
    let contacts = nurbs_intersect::nurbs_ss::quadratic_plane_contacts(&a, z(), Options::default())
        .unwrap()
        .unwrap();
    assert_eq!(r.coverage, Coverage::NumericallyResolved);
    assert!(!r.permits_topology_change());
    assert!(r.unresolved.is_empty() && contacts.points.is_empty());
    assert_eq!(contacts.branches.len(), 2);
    assert_eq!(r.components.len(), contacts.branches.len());
    for (component, branch) in r.components.iter().zip(&contacts.branches) {
        let PC::Curve { trace, .. } = component else {
            panic!("expected a retained trace")
        };
        assert_eq!(branch.multiplicity, 1);
        assert!(branch.image_error_upper <= 1e-9);
        for i in 0..=128 {
            let t = i as f64 / 128.;
            let p = trace.evaluate(t).unwrap();
            let uv = branch.first.evaluate(t).unwrap().point;
            assert_eq!(p.uv, [uv[0], uv[1]]);
            assert!(p.plane_residual <= branch.image_error_upper + 1e-14);
        }
    }
}

#[test]
fn multiple_open_conic_arcs_keep_both_nonplanar_clocks_and_finite_plane_sections() {
    let field = |i, j| q(i) + q(j) - 0.3125;
    let plane = surface_plane(&patch(field), z(), Options::default()).unwrap();
    assert_eq!(plane.coverage, Coverage::NumericallyResolved);
    let a = patch(|i, j| field(i, j) + saddle(i, j));
    let mut b =
        nurbs_core::surface_edit::reverse(&patch(saddle), nurbs_core::surface::Axis::V).unwrap();
    b.knots_u = vec![-2., -2., -2., 6., 6., 6.];
    let pair = surface_surface(&a, &b, Options::default()).unwrap();
    assert_eq!(pair.coverage, Coverage::NumericallyResolved);
    assert!(pair.components.len() >= 4);
    assert_eq!(plane.components.len(), pair.components.len());
    let mut quadrants = [false; 4];
    for c in pair.components {
        let SC::Curve { first, second, .. } = c else {
            panic!()
        };
        for k in 0..=12 {
            let t = k as f64 / 12.;
            let p = first.evaluate(t).unwrap();
            let r = second.evaluate(t).unwrap();
            for (u, v) in p.point.iter().zip(r.point) {
                assert!((u - v).abs() < 1e-12);
            }
            let [x, y, z] = p.point;
            assert!(((x - 0.5).powi(2) + (y - 0.5).powi(2) - 0.3125).abs() < 1e-12);
            assert!((z - x * y).abs() < 1e-12);
            quadrants[usize::from(x > 0.5) + 2 * usize::from(y > 0.5)] = true;
        }
    }
    assert!(quadrants.into_iter().all(|seen| seen));
}
