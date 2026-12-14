use nurbs_core::{
    surface::{Axis, Surface},
    surface_edit,
};
use nurbs_intersect::{
    Coverage, Options, Plane, SurfacePlaneComponent, SurfaceSurfaceComponent, SurfaceTrace,
    surface_plane, surface_surface,
};

fn net(f: impl Fn(usize, usize) -> f64) -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![-2., -2., -2., 4., 4., 4.],
        knots_v: vec![3., 3., 3., 5., 5., 5.],
        control_points: (0..3)
            .map(|i| (0..3).map(|j| vec![i as f64, j as f64, f(i, j)]).collect())
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}
fn base(i: usize, j: usize) -> f64 {
    (i * i + i * j + j * j) as f64 / 4.
}

fn compare(a: &Surface, b: &Surface, count: usize, order: u32) {
    let r = surface_surface(a, b, Options::default()).unwrap();
    assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
    assert_eq!(r.components.len(), count, "{r:?}");
    assert!(!r.permits_topology_change() && r.unresolved.is_empty());
    for event in r.components {
        let SurfaceSurfaceComponent::Curve {
            first,
            second,
            max_sample_residual,
        } = event
        else {
            panic!("{event:?}")
        };
        assert!(max_sample_residual <= 1e-9);
        for trace in [&first, &second] {
            if order > 1 {
                assert!(
                    matches!(trace.as_ref(),SurfaceTrace::Pcurve{multiplicity:Some(n),..} if *n==order)
                );
            }
            let curve = trace.to_curve().unwrap();
            let [a, b] = curve.domain();
            for i in 0..=32 {
                let t = f64::from(i) / 32.;
                let on_curve = curve.evaluate(a + (b - a) * t).unwrap().point;
                let p = first.evaluate(t).unwrap();
                let q = second.evaluate(t).unwrap();
                for k in 0..3 {
                    assert!((p.point[k] - q.point[k]).abs() <= 1e-9);
                    assert!((p.point[k] - on_curve[k]).abs() <= 1e-9);
                }
            }
        }
    }
}

#[test]
fn two_curved_graphs_keep_both_crossing_branches_under_a_reversed_transposed_clock() {
    let a = net(base);
    let b = net(|i, j| base(i, j) + (i as f64 - 1.) * (j as f64 - 1.));
    let mut b = surface_edit::reverse(&surface_edit::transpose(&b).unwrap(), Axis::U).unwrap();
    b.knots_u = vec![-4., -4., -4., 2., 2., 2.];
    b.knots_v = vec![10., 10., 10., 11., 11., 11.];
    b.weights.iter_mut().flatten().for_each(|w| *w *= 4.);
    compare(&a, &b, 2, 1);
    compare(&b, &a, 2, 1);
}

#[test]
fn a_non_dyadic_tangent_graph_has_one_trace_with_order_two_on_both_sides() {
    let a = net(base);
    let b = net(|i, j| base(i, j) + [1., -2., 4.][i]);
    compare(&a, &b, 1, 2);
    compare(&b, &a, 1, 2);
}

#[test]
fn affine_height_difference_produces_a_curved_diagonal_on_both_carriers() {
    let a = net(base);
    let b = net(|i, j| base(i, j) + (i + j) as f64 - 2.);
    compare(&a, &b, 1, 1);
    compare(&b, &a, 1, 1);
}

#[test]
fn coincident_and_strictly_ordered_graphs_do_not_depend_on_overlapping_z_boxes() {
    let a = net(base);
    let b = surface_edit::reverse(&a, Axis::V).unwrap();
    let overlap = surface_surface(&a, &b, Options::default()).unwrap();
    assert!(overlap.unresolved.is_empty());
    let [
        SurfaceSurfaceComponent::Overlap {
            first_boundary,
            second_boundary,
            ..
        },
    ] = &overlap.components[..]
    else {
        panic!("{overlap:?}")
    };
    for (p, q) in first_boundary.iter().zip(second_boundary) {
        assert_eq!(
            a.evaluate(p[0], p[1]).unwrap().point,
            b.evaluate(q[0], q[1]).unwrap().point
        );
    }
    let high = net(|i, j| base(i, j) + 0.0625);
    let r = surface_surface(&a, &high, Options::default()).unwrap();
    assert!(r.components.is_empty() && r.unresolved.is_empty(), "{r:?}");
}

#[test]
fn one_ulp_clock_changes_or_extreme_budget_do_not_inherit_a_graph_pair_proof() {
    let a = net(base);
    let mut b = net(|i, j| base(i, j) + [1., -2., 4.][i]);
    let limited = surface_surface(
        &a,
        &b,
        Options {
            max_boxes: 1,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(limited.coverage, Coverage::Incomplete);
    assert!(limited.boxes_visited <= 1);
    b.control_points[1][1][0] = 1_f64.next_up();
    let r = surface_surface(&a, &b, Options::default()).unwrap();
    assert_eq!(r.coverage, Coverage::Incomplete);
    assert!(r.unresolved.iter().all(|x| x.parameter_box.len() == 8));
}

#[test]
fn nonseparable_rational_saddle_and_plane_retain_both_generators() {
    let mut s = net(|i, j| (i as f64 - 1.) * (j as f64 - 1.));
    s.weights[0][0] = 2.;
    s.control_points[0][0][2] *= 0.5;
    let r = surface_plane(
        &s,
        Plane {
            normal: [0., 0., 1.],
            offset: 0.,
        },
        Options::default(),
    )
    .unwrap();
    assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
    assert_eq!(r.components.len(), 2);
    for branch in r.components {
        let SurfacePlaneComponent::Curve { trace, .. } = branch else {
            panic!()
        };
        assert!(trace.evaluate(0.5).unwrap().point[2].abs() < 1e-10);
        assert!(
            trace
                .to_curve()
                .unwrap()
                .control_points
                .iter()
                .all(|p| p[2].abs() < 1e-10)
        );
    }
}

#[test]
fn full_overlap_across_different_degrees_and_knot_clocks_has_both_uv_boundaries() {
    let mut a = nurbs_core::patches::plane([0.; 3], [2., 0., 0.], [0., 4., 0.]).unwrap();
    a.control_points[1][1][2] = 1.;
    let b = surface_edit::elevate(&a, Axis::V, 2).unwrap();
    let b = surface_edit::insert(&b, Axis::U, 0.25, 1).unwrap();
    let mut b = surface_edit::transpose(&b).unwrap();
    b.knots_v = vec![-4., -4., -2., 4., 4.];
    b.knots_u = vec![10., 10., 10., 20., 20., 20.];
    for (x, y) in [(&a, &b), (&b, &a)] {
        let r = surface_surface(x, y, Options::default()).unwrap();
        assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
        let [
            SurfaceSurfaceComponent::Overlap {
                first_boundary,
                second_boundary,
                points,
                ..
            },
        ] = r.components.as_slice()
        else {
            panic!("{r:?}")
        };
        assert_eq!(first_boundary.len(), 4);
        for ((p, q), xyz) in first_boundary.iter().zip(second_boundary).zip(points) {
            assert_eq!(x.evaluate(p[0], p[1]).unwrap().point, *xyz);
            assert_eq!(y.evaluate(q[0], q[1]).unwrap().point, *xyz);
        }
    }
    b.control_points[1][1][2] = b.control_points[1][1][2].next_up();
    let r = surface_surface(&a, &b, Options::default()).unwrap();
    assert!(
        !r.components
            .iter()
            .any(|c| matches!(c, SurfaceSurfaceComponent::Overlap { .. }))
    );
}
