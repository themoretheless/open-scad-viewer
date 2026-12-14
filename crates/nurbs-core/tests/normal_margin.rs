use nurbs_core::{patches::bezier, surface_regularity::normal_margin};
fn unit() -> nurbs_core::surface::Surface {
    bezier(
        vec![
            vec![vec![0., 0., 0.], vec![0., 3., 0.]],
            vec![vec![2., 0., 0.], vec![2., 3., 0.]],
        ],
        None,
    )
    .unwrap()
}
#[test]
fn area_density_uses_physical_knots_and_rational_gauge() {
    let mut s = unit();
    s.knots_u = vec![10., 10., 13., 13.];
    s.knots_v = vec![-5., -5., -1., -1.];
    for w in [0.25, 1., 512.] {
        s.weights = vec![vec![w, w]; 2];
        let r = normal_margin(&s, 1).unwrap();
        assert_eq!(r.cells, 1);
        let value = r.lower_bound.unwrap();
        assert!(value > 0.499999999 && value <= 0.5);
        assert_eq!(r.reduced_lower_bound, r.lower_bound);
    }
}

#[test]
fn exact_poles_are_factored_on_either_axis_and_either_side() {
    for i in 0..4 {
        let mut s = unit();
        let (u, v) = match i {
            0 => (0, 1),
            1 => (1, 1),
            2 => (1, 0),
            _ => (1, 1),
        };
        s.control_points[u][v] =
            s.control_points[if i < 2 { u } else { 0 }][if i < 2 { 0 } else { v }].clone();
        let r = normal_margin(&s, 16).unwrap();
        assert_eq!(r.collapsed, std::array::from_fn(|k| k == i));
        assert_eq!(r.lower_bound, Some(0.));
        let b = r.reduced_lower_bound.unwrap();
        assert!(b > 5.999999 && b <= 6.);
    }
}
#[test]
fn refuses_interior_fold_hidden_behind_matching_corners_and_near_pole() {
    let mut s = unit();
    s.control_points[0][1] = vec![0., -1e-13, 0.];
    let r = normal_margin(&s, 128).unwrap();
    assert_eq!(r.collapsed, [false; 4]);
    assert_eq!(r.reduced_lower_bound, None);
    assert_eq!(r.lower_bound, None);
    assert!(r.cells <= 128);
    assert!(normal_margin(&s, 0).is_err());
}

#[test]
fn every_piece_is_charged_even_when_other_spans_are_regular() {
    let mut s = unit();
    s.control_points
        .push(vec![vec![4., 0., 0.], vec![4., 3., 0.]]);
    s.weights.push(vec![1., 1.]);
    s.knots_u = vec![0., 0., 1., 2., 2.];
    assert!(normal_margin(&s, 1).unwrap().lower_bound.is_none());
    assert!(normal_margin(&s, 2).unwrap().lower_bound.unwrap() > 5.99999);
    s.control_points[2][1] = vec![4., -1., 0.];
    assert!(normal_margin(&s, 128).unwrap().lower_bound.is_none());
}

#[test]
fn nonuniform_tensor_blossom_preserves_affine_field_on_smooth_and_repeated_knots() {
    // Greville control values reproduce the two authored parameters exactly.
    for p in 1..=5 {
        let mut s = unit();
        let mut knots = vec![-2.; p + 1];
        knots.push(-0.5);
        if p >= 3 {
            knots.push(-0.5)
        }
        knots.push(0.25);
        knots.extend(vec![1.; p + 1]);
        let g: Vec<_> = (0..knots.len() - p - 1)
            .map(|i| knots[i + 1..=i + p].iter().sum::<f64>() / p as f64)
            .collect();
        s.degree_u = p;
        s.degree_v = p;
        s.knots_u = knots.clone();
        s.knots_v = knots;
        s.control_points = g
            .iter()
            .map(|x| g.iter().map(|y| vec![2. * x, 3. * y, 0.]).collect())
            .collect();
        s.weights = vec![vec![1.; g.len()]; g.len()];
        let r = normal_margin(&s, 9).unwrap();
        assert_eq!(r.cells, 9);
        let lb = r.lower_bound.unwrap();
        assert!(lb > 5.999999 && lb <= 6., "degree {p} bound {lb}");
        // Break rank at a clamped corner. No interior control line is a pole.
        s.control_points[1][0] = s.control_points[0][0].clone();
        assert_eq!(normal_margin(&s, 48).unwrap().lower_bound, None);
    }
}

#[test]
fn unclamped_periodic_wall_does_not_lose_the_closing_span() {
    let mut s = unit();
    s.degree_u = 2;
    s.periodic_u = true;
    s.knots_u = (-2..=6).map(f64::from).collect();
    s.control_points = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.), (1., 0.), (0., 1.)]
        .map(|(x, y)| vec![vec![x, y, 0.], vec![x, y, 3.]])
        .to_vec();
    s.weights = vec![vec![1., 1.]; 6];
    assert!(normal_margin(&s, 3).unwrap().lower_bound.is_none());
    let r = normal_margin(&s, 4).unwrap();
    let lb = r.lower_bound.unwrap();
    assert!(lb > 2.999999 && lb <= 3.);
    assert_eq!(r.collapsed, [false; 4]);
    s.weights[2][0] = 1.5;
    assert!(normal_margin(&s, 64).unwrap().lower_bound.unwrap() > 0.);
}
