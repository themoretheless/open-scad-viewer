use nurbs_core::{
    curve::Curve,
    patches::bezier,
    surface::Surface,
    trimmed_moments::{Patch, Report, integrate, integrate_joined},
};

fn wire(vertices: &[[f64; 2]]) -> Vec<Curve> {
    vertices
        .iter()
        .zip(vertices.iter().cycle().skip(1))
        .map(|(a, b)| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap())
        .collect()
}
fn square() -> Vec<Curve> {
    wire(&[[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
}
fn plane() -> Surface {
    bezier(
        vec![
            vec![vec![0., 0., 3.], vec![0., 1., 3.]],
            vec![vec![1., 0., 3.], vec![1., 1., 3.]],
        ],
        None,
    )
    .unwrap()
}
fn measure(
    s: &Surface,
    loops: &[Vec<Curve>],
    reversed: bool,
    limit: usize,
) -> nurbs_core::Result<Report> {
    let patch = Patch {
        surface: s,
        loops: loops.iter().map(|w| w.iter().collect()).collect(),
        reversed,
    };
    integrate(&[patch], [0.; 3], [1e-8; 4], limit)
}
fn encloses([lo, hi]: [f64; 2], x: f64) {
    assert!(lo <= x && x <= hi && hi - lo < 1e-8, "[{lo}, {hi}] vs {x}");
}
#[test]
fn oriented_plane_with_inner_wire_and_mixed_moments() {
    let s = plane();
    let holes = wire(&[[0.25, 0.25], [0.25, 0.75], [0.75, 0.75], [0.75, 0.25]]);
    let loops = [square(), holes];
    for reverse in [true, false] {
        let a = measure(&s, &loops, reverse, 64).unwrap();
        let sign = if reverse { -1. } else { 1. };
        assert!(a.within_tolerance, "{a:?}");
        encloses(a.area, 0.75);
        encloses(a.volume, 0.75 * sign);
        encloses(a.first[0], 0.375 * 3. / 4. * sign);
        encloses(a.first[2], 0.75 * 9. / 4. * sign);
        encloses(a.second[0], 0.265625 * 3. / 5. * sign);
        encloses(a.second[3], 0.1875 * 3. / 5. * sign);
        encloses(a.second[5], 0.375 * 9. / 5. * sign);
    }
}
#[test]
fn piecewise_planar_crease_crossed_in_both_knot_directions() {
    let s = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 0.25, 1., 1.],
        knots_v: vec![0., 0., 0.625, 1., 1.],
        control_points: [0., 0.25_f64, 1.]
            .into_iter()
            .map(|u| {
                [0., 0.625, 1.]
                    .into_iter()
                    .map(|v| vec![u, v, 1. + (u - 0.25).abs()])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    let a = measure(&s, &[wire(&[[0., 0.], [1., 0.], [1., 1.]])], false, 64).unwrap();
    assert!(a.within_tolerance, "{a:?}");
    encloses(a.area, 0.5 * 2f64.sqrt());
    encloses(a.volume, (1.25 / 32. + 0.75 * 15. / 32.) / 3.);
    assert!(a.strips >= 4);
}
#[test]
fn non_polynomial_rational_cylinder_and_insufficient_work() {
    let mut s = bezier(
        [[2., 0.], [2., 2.], [0., 2.]]
            .map(|[x, y]| vec![vec![x, y, 0.], vec![x, y, 3.]])
            .to_vec(),
        None,
    )
    .unwrap();
    s.weights[1].fill(std::f64::consts::FRAC_1_SQRT_2);
    let insufficient = measure(&s, &[square()], false, 1).unwrap();
    assert!(!insufficient.within_tolerance);
    let a = measure(&s, &[square()], false, 2000).unwrap();
    assert!(a.within_tolerance, "{a:?}");
    encloses(a.area, 3. * std::f64::consts::PI);
    encloses(a.volume, 2. * std::f64::consts::PI);
    encloses(a.first[0], 6.);
    encloses(a.first[1], 6.);
    encloses(a.first[2], 2.25 * std::f64::consts::PI);
}
fn hole() -> Vec<Curve> {
    let tangents = [[1., 0.], [0., -1.], [-1., 0.], [0., 1.]];
    let p = |x, y| vec![0.5 + x / 4., 0.5 + y / 4.];
    (0..4)
        .map(|i| {
            let [x, y] = tangents[i];
            let [a, b] = tangents[(i + 1) % 4];
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![p(x, y), p(x + a, y + b), p(a, b)],
                weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
                periodic: false,
            }
        })
        .collect()
}
#[test]
fn rational_clockwise_hole_crosses_a_nondyadic_internal_knot() {
    let mut s = plane();
    s.knots_v = vec![0., 0., 0.6, 1., 1.];
    for i in 0..2 {
        s.control_points[i].insert(1, vec![i as f64, 0.6, 3.]);
        s.weights[i].push(1.);
    }
    let a = measure(&s, &[square(), hole()], false, 3000).unwrap();
    assert!(a.within_tolerance, "{a:?}");
    let area = 1. - std::f64::consts::PI / 16.;
    encloses(a.area, area);
    encloses(a.volume, area);
    encloses(a.first[0], area * 0.375);
}
#[test]
fn refuses_open_or_out_of_domain_pcurves_and_incomplete_coverage() {
    let mut open = square();
    open.pop();
    assert!(measure(&plane(), &[open], false, 128).is_err());
    let outside = wire(&[[0., 0.], [1.001, 0.], [1., 1.], [0., 1.]]);
    assert!(measure(&plane(), &[outside], false, 128).is_err());
    assert!(measure(&plane(), &[square(), hole()], false, 1).is_err());
    assert!(measure(&plane(), &[], false, 12).is_err());
}

#[test]
fn collapsed_rational_triangle_with_varying_pole_weights_and_axis_reversals() {
    let mut net = vec![
        vec![vec![0., 0., 3.], vec![0., 0., 3.]],
        vec![vec![1., 0., 3.], vec![1., 1., 3.]],
    ];
    let mut weights = vec![vec![1., 1.25], vec![0.875, 1.]];
    for (swap, rev, sign) in [
        (false, false, 1.),
        (false, true, -1.),
        (true, false, 1.),
        (false, true, -1.),
    ] {
        if swap {
            net = (0..2)
                .map(|i| (0..2).map(|j| net[j][i].clone()).collect())
                .collect();
            weights = (0..2)
                .map(|i| (0..2).map(|j| weights[j][i]).collect())
                .collect();
        }
        if rev {
            if net[0][0] == net[0][1] {
                net.reverse();
                weights.reverse();
            } else {
                for row in &mut net {
                    row.reverse()
                }
                for row in &mut weights {
                    row.reverse()
                }
            }
        }
        let triangle = bezier(net.clone(), Some(weights.clone())).unwrap();
        let r = measure(&triangle, &[square()], false, 256).unwrap();
        assert!(r.within_tolerance, "{r:?}");
        encloses(r.area, 0.5);
        encloses(r.volume, 0.5 * sign);
        encloses(r.first[0], sign * 0.25);
        encloses(r.first[1], sign * 0.125);
    }
}

#[test]
fn both_ends_collapse_to_distinct_points_and_area_stays_positive() {
    // S=(u, u(1-u)v, 3). Its signed Jacobian is u(1-u).
    let s = bezier(
        vec![
            vec![vec![0., 0., 3.], vec![0., 0., 3.]],
            vec![vec![0.5, 0., 3.], vec![0.5, 0.5, 3.]],
            vec![vec![1., 0., 3.], vec![1., 0., 3.]],
        ],
        None,
    )
    .unwrap();
    for rev in [false, true] {
        let r = measure(&s, &[square()], rev, 2).unwrap();
        assert!(r.within_tolerance, "{r:?}");
        encloses(r.area, 1. / 6.);
        encloses(r.volume, if rev { -1. / 6. } else { 1. / 6. });
    }
}

#[test]
fn corners_open_within_the_joint_length_are_closed_and_counted() {
    let s = plane();
    let open: Vec<Curve> = [
        [[0., 0.], [1., 0.]],
        [[1., 1e-7], [1., 1.]],
        [[1. - 1e-7, 1.], [0., 1.]],
        [[0., 1.], [0., 0.]],
    ]
    .iter()
    .map(|e| Curve::from_polyline(e.iter().map(|p| p.to_vec()).collect()).unwrap())
    .collect();
    let run = |wire: &[Curve], joint: f64| {
        let patch = Patch {
            surface: &s,
            loops: vec![wire.iter().collect()],
            reversed: false,
        };
        integrate_joined(&[patch], [0.; 3], [1e-8; 4], 64, joint)
    };
    assert!(run(&open, 0.).is_err());
    assert!(run(&open, 1e-8).is_err());
    let r = run(&open, 1e-6).unwrap();
    assert_eq!(r.joints, 2);
    assert!((r.widest_joint - 1e-7).abs() < 1e-12);
    encloses(r.area, 1.);
    encloses(r.volume, 1.);
    // A missing edge is not a rounded corner, however generous the joint length.
    assert!(run(&open[..3], 10.).is_err());
}
