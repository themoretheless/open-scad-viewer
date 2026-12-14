use nurbs_core::{
    curve_plane::tensor::{Limits, partition},
    surface::Surface,
};

fn limits() -> Limits {
    Limits {
        parameter_tolerance: 1e-12,
        distance_tolerance: 1e-8,
        max_cells: 100000,
        max_exact_work: 1_000_000,
    }
}

fn saddle() -> Surface {
    let mut s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    s.knots_u = vec![-3., -3., 1., 1.];
    s.knots_v = vec![2., 2., 11., 11.];
    s.weights = vec![vec![1., 2.], vec![4., 1.]];
    for i in 0..=1 {
        for j in 0..=1 {
            s.control_points[i][j][2] = [-1., 2.][i] * [-3., 1.][j] / s.weights[i][j];
        }
    }
    s
}

#[test]
fn nonseparable_weights_can_have_two_transverse_zerolines() {
    let s = saddle();
    let r = partition(&s, [0., 0., 1.], 0., limits()).unwrap().unwrap();
    assert_eq!(r.pivot_sign, 1);
    for (axis, t) in r.axes.iter().zip([-3. + 4. / 3., 8.75]) {
        assert_eq!(axis.bands.len(), 2);
        assert_eq!(axis.roots.len(), 1);
        let e = &axis.roots[0];
        assert!(e.bounds[0] <= t && t <= e.bounds[1], "{e:?}");
        assert!(e.displacement_bound <= limits().distance_tolerance);
    }
    for u in &r.axes[0].bands {
        for v in &r.axes[1].bands {
            let z = s
                .evaluate(
                    u.range[0].midpoint(u.range[1]),
                    v.range[0].midpoint(v.range[1]),
                )
                .unwrap()
                .point[2];
            assert_eq!(z.signum() as i8, u.sign * v.sign * r.pivot_sign);
        }
    }
    assert!(r.cells <= limits().max_cells && r.exact_work <= limits().max_exact_work);
}

#[test]
fn rank_one_test_uses_exact_original_poles_and_one_global_budget() {
    let mut s = saddle();
    let n = [0., 0., 1.];
    let bounded = Limits {
        max_cells: 4,
        ..limits()
    };
    assert!(partition(&s, n, 0., bounded).is_err());
    assert!(partition(&s, [0.; 3], 0., limits()).is_err());
    s.control_points[1][1][2] = s.control_points[1][1][2].next_up();
    assert!(partition(&s, n, 0., limits()).unwrap().is_none());
}

#[test]
fn repeated_contacts_do_not_change_side_or_create_zero_width_bands() {
    let s = nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [9., 0., 0., -6., 0., 1.])
        .unwrap();
    let r = partition(&s, [0., 0., 1.], 0., limits()).unwrap().unwrap();
    assert_eq!(r.axes[0].roots.len(), 1);
    assert_eq!(r.axes[0].roots[0].orders, vec![Some(2)]);
    assert!(r.axes.iter().all(|axis| axis.bands.len() == 1));
    assert_eq!(
        r.pivot_sign * r.axes[0].bands[0].sign * r.axes[1].bands[0].sign,
        1
    );
}

#[test]
fn coincidence_over_whole_or_partial_spans_is_retained() {
    let mut s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    let n = [0., 0., 1.];
    let r = partition(&s, n, 0., limits()).unwrap().unwrap();
    assert_eq!(r.pivot_sign, 0);
    s.knots_u = vec![0., 0., 0.25, 0.75, 1., 1.];
    s.control_points = [0., 0.25, 0.75, 1.]
        .into_iter()
        .zip([-1., 0., 0., 1.])
        .map(|(x, z)| vec![vec![x, 0., z], vec![x, 1., z]])
        .collect();
    s.weights = vec![vec![1.; 2]; 4];
    let r = partition(&s, n, 0., limits()).unwrap().unwrap();
    assert_eq!(
        r.axes[0]
            .bands
            .iter()
            .map(|b| b.sign * r.pivot_sign * r.axes[1].bands[0].sign)
            .collect::<Vec<_>>(),
        [-1, 0, 1]
    );
    assert_eq!(r.axes[0].bands[1].range, [0.25, 0.75]);
}
