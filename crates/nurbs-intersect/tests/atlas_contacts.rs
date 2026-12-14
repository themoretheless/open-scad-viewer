//! Unequal refinements of the same projection. All authored test coordinates
//! are dyadic, so a perturbed coefficient cannot hide in an elevation tolerance.
use nurbs_core::surface::{Axis, Surface};
use nurbs_intersect::{
    Coverage, Options, Plane, SurfaceSurfaceComponent,
    nurbs_ss::{quadratic_plane_contacts, quadratic_sheet_contacts},
    surface_surface,
};

fn sheet(degree: usize, field: impl Fn(usize, usize) -> f64) -> Surface {
    let k = [vec![0.; degree + 1], vec![1.; degree + 1]].concat();
    Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u: k.clone(),
        knots_v: k,
        periodic_u: false,
        periodic_v: false,
        weights: vec![vec![1.; degree + 1]; degree + 1],
        control_points: (0..=degree)
            .map(|i| {
                (0..=degree)
                    .map(|j| {
                        let u = i as f64 / degree as f64;
                        let v = j as f64 / degree as f64;
                        vec![u, v, u * v + field(i, j)]
                    })
                    .collect()
            })
            .collect(),
    }
}
fn diagonal(i: usize, j: usize) -> f64 {
    f64::from(i == 2) + f64::from(j == 2) - (i * j) as f64 * 0.5
}
fn oblique(mut s: Surface) -> Surface {
    for p in s.control_points.iter_mut().flatten() {
        let (u, v, z) = (p[0], p[1], p[2]);
        *p = vec![
            100. + 2. * u - v + z,
            2. + u + v - 2. * z,
            -19. + 3. * u + 2. * v + 3. * z,
        ];
    }
    s
}
fn refined(a: &Surface, u: f64, v: f64) -> Surface {
    a.edit_axis(Axis::U, |c| c.insert(u, 1))
        .unwrap()
        .edit_axis(Axis::V, |c| c.insert(v, 1))
        .unwrap()
}
fn check(a: &Surface, b: &Surface) {
    let r = quadratic_sheet_contacts(a, b, Options::default())
        .unwrap()
        .expect("complete contact");
    assert_eq!(r.branches.len(), 1, "{r:?}");
    assert!(r.points.is_empty());
    let branch = &r.branches[0];
    assert_eq!(branch.multiplicity, 2);
    assert!(branch.image_error_upper <= 1e-9 && branch.uv_error_upper <= 1e-10);
    for i in 0..=80 {
        let f = i as f64 / 80.;
        let eval = |s: &Surface, p: &[f64]| s.evaluate(p[0], p[1]).unwrap().point;
        let x = eval(a, &branch.first.evaluate(f).unwrap().point);
        let y = eval(
            b,
            &branch.second.as_ref().unwrap().evaluate(f).unwrap().point,
        );
        assert!(x.into_iter().zip(y).all(|(x, y)| (x - y).abs() < 1e-12));
    }
    assert!(
        quadratic_sheet_contacts(
            a,
            b,
            Options {
                max_boxes: r.boxes_visited - 1,
                ..Default::default()
            }
        )
        .unwrap()
        .is_none()
    );
}
#[test]
fn unequal_degrees_and_oblique_projections_with_opposite_parameter_clocks() {
    let a = oblique(refined(&sheet(2, diagonal), 0.5, 0.75));
    let mut b = oblique(refined(&sheet(1, |_, _| 0.), 0.25, 0.5));
    b.control_points.reverse();
    b.knots_u = b.knots_u.iter().rev().map(|&t| 5. - t * 8.).collect();
    for y in &mut b.knots_v {
        *y = -10. + 16. * *y;
    }
    check(&a, &b);
    check(&b, &a);
    let reply = surface_surface(&a, &b, Options::default()).unwrap();
    assert_eq!(reply.coverage, Coverage::NumericallyResolved);
    assert!(!reply.permits_topology_change());
    assert!(matches!(
        reply.components.as_slice(),
        [SurfaceSurfaceComponent::Curve { .. }]
    ));
}
#[test]
fn rational_projection_checks_weights_by_cross_products_and_refuses_a_one_ulp_drift() {
    let a = sheet(2, diagonal);
    let mut b = sheet(2, |_, _| 0.);
    for i in 0..=2 {
        for j in 0..=2 {
            let u = [0., 0.25, 1.][i];
            let v = j as f64 * 0.5;
            b.weights[i][j] = (1 + i) as f64;
            b.control_points[i][j] = vec![u, v, u * v];
        }
    }
    check(&a, &b);
    check(&b, &a);
    b.control_points[1][1][0] = 0.25f64.next_up();
    assert!(
        quadratic_sheet_contacts(&a, &b, Options::default())
            .unwrap()
            .is_none()
    );
}
#[test]
fn complete_census_preserves_an_isolated_double_root_on_inserted_knots() {
    let mut s = sheet(2, |i, j| [0.25, -0.25, 0.25][i] + [0.25, -0.25, 0.25][j]);
    for p in s.control_points.iter_mut().flatten() {
        p[2] -= p[0] * p[1];
    }
    let s = refined(&s, 0.5, 0.5);
    let r = quadratic_plane_contacts(
        &s,
        Plane {
            normal: [0., 0., 1.],
            offset: 0.,
        },
        Options::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(r.points.len(), 1);
    assert!(r.branches.is_empty());
    assert_eq!(r.points[0].first, [0.5, 0.5]);
    assert_eq!(r.points[0].multiplicity, 2);
}
#[test]
fn a_fold_or_overlap_cannot_be_admitted_as_a_graph() {
    let mut a = sheet(2, diagonal);
    let mut b = sheet(2, |_, _| 0.);
    for s in [&mut a, &mut b] {
        for (i, row) in s.control_points.iter_mut().enumerate() {
            for p in row {
                p[0] = [1., -2., 4.][i];
            }
        }
    }
    let a = oblique(refined(&a, 0.5, 0.25));
    let b = oblique(b);
    assert!(
        quadratic_sheet_contacts(&a, &b, Options::default())
            .unwrap()
            .is_none()
    );
    assert!(
        quadratic_sheet_contacts(&a, &a, Options::default())
            .unwrap()
            .is_none()
    );
}

const Z: Plane = Plane {
    normal: [0., 0., 1.],
    offset: 0.,
};

fn broken(x: &[f64], y: &[f64]) -> Surface {
    let knots = |c: &[f64]| {
        if c.len() == 5 {
            vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.]
        } else {
            vec![0., 0., 0., 1., 1., 1.]
        }
    };
    Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: knots(x),
        knots_v: knots(y),
        control_points: x
            .iter()
            .enumerate()
            .map(|(i, a)| {
                y.iter()
                    .enumerate()
                    .map(|(j, b)| {
                        vec![
                            i as f64 / (x.len() - 1) as f64,
                            j as f64 / (y.len() - 1) as f64,
                            *a + *b,
                        ]
                    })
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; y.len()]; x.len()],
        periodic_u: false,
        periodic_v: false,
    }
}
#[test]
fn all_adjacent_cells_must_agree_before_a_knot_root_can_be_isolated() {
    // x = 1/4 is a double zero of the edge restriction, x=1/2
    // is itself a knot in the final example.
    let square = [1., -3., 9.];
    let crease = [2., 1., 0., 1., 3.];
    for (x, y, p) in [
        (&square[..], &crease[..], [0.25, 0.5]),
        (&crease[..], &square[..], [0.5, 0.25]),
        (&crease[..], &crease[..], [0.5, 0.5]),
    ] {
        let a = broken(x, y);
        let r = quadratic_plane_contacts(&a, Z, Options::default())
            .unwrap()
            .unwrap();
        assert_eq!(r.points.len(), 1, "{r:?}");
        assert_eq!(r.points[0].first, p);
        assert_eq!(r.points[0].multiplicity, 1);
        assert!(r.branches.is_empty());
        let b = sheet(1, |i, j| -(i as f64) * (j as f64));
        let r = quadratic_sheet_contacts(&a, &b, Options::default())
            .unwrap()
            .unwrap();
        assert_eq!(r.points.len(), 1);
        assert_eq!(r.points[0].second, Some(p));
    }
    let a = broken(&square, &[2., 1., 0., -1., -2.]);
    let mut a = a;
    a.control_points[0][0][2] += 0.25;
    let r = quadratic_plane_contacts(&a, Z, Options::default())
        .unwrap()
        .unwrap();
    assert!(
        r.points.is_empty(),
        "the adjacent panel owns an incident arc: {r:?}"
    );
    assert!(!r.branches.is_empty());
    for c in r.branches {
        for i in 0..=64 {
            let uv = c.first.evaluate(i as f64 / 64.).unwrap().point;
            assert!(a.evaluate(uv[0], uv[1]).unwrap().point[2].abs() < 1e-9);
        }
    }
}

#[test]
fn whole_knot_lines_are_counted_once_including_their_lowest_one_sided_order() {
    let zero = [0.; 3];
    let crease = [1., 0., 0., 0.5, 1.];
    for (x, y, axis) in [(&zero[..], &crease[..], 1), (&crease[..], &zero[..], 0)] {
        let s = broken(x, y);
        let r = quadratic_plane_contacts(&s, Z, Options::default())
            .unwrap()
            .unwrap();
        assert_eq!(r.branches.len(), 1);
        assert!(r.points.is_empty());
        assert_eq!(r.branches[0].multiplicity, 1);
        for v in [0., 0.125, 0.75, 1.] {
            let p = r.branches[0].first.evaluate(v).unwrap().point;
            assert_eq!(p[axis], 0.5);
            assert_eq!(p[1 - axis], v);
        }
    }
}
#[test]
fn algebraic_edge_rank_keeps_two_irrational_tangencies_on_the_same_seam_distinct() {
    // The Bernstein coefficients of 192*(x²-x+1/8)² are 3,-9,19,-9,3.
    let mut a = broken(&[0.; 3], &[2., 1., 0., 1., 3.]);
    let zs = a.control_points[0].clone();
    a.degree_u = 4;
    a.knots_u = [vec![0.; 5], vec![1.; 5]].concat();
    a.weights = vec![vec![1.; 5]; 5];
    a.control_points = [3., -9., 19., -9., 3.]
        .into_iter()
        .enumerate()
        .map(|(i, x)| {
            zs.iter()
                .map(|p| vec![i as f64 / 4., p[1], p[2] + x])
                .collect()
        })
        .collect();
    let r = quadratic_plane_contacts(&a, Z, Options::default())
        .unwrap()
        .unwrap();
    assert!(r.branches.is_empty());
    assert_eq!(r.points.len(), 2, "{r:?}");
    for (p, sign) in r.points.into_iter().zip([-1., 1.]) {
        assert_eq!(p.first[1], 0.5);
        assert!((p.first[0] - (1. + sign * 0.5f64.sqrt()) / 2.).abs() <= p.uv_error_upper + 1e-14);
    }
}

#[test]
fn repeated_factors_keep_their_actual_order_including_isolated_corners() {
    let fac = |n: usize| (1..=n).product::<usize>();
    for n in 3..=12 {
        for corner in [false, true] {
            let mut s = sheet(n, |_, _| 0.);
            for (i, row) in s.control_points.iter_mut().enumerate() {
                for (j, p) in row.iter_mut().enumerate() {
                    // n! (u+v)^n or n! (u-v)^n in degree (n,n).
                    p[2] = if corner {
                        (n - j..=i)
                            .map(|k| fac(i) / fac(i - k) * (fac(j) / fac(j + k - n)))
                            .sum::<usize>() as f64
                    } else if i + j == n {
                        (fac(i) * fac(j)) as f64 * if j % 2 == 0 { 1. } else { -1. }
                    } else {
                        0.
                    };
                }
            }
            for point in s.control_points.iter_mut().flatten() {
                point[2] /= 4096.;
            }
            let r = quadratic_plane_contacts(&s, Z, Options::default())
                .unwrap()
                .unwrap_or_else(|| panic!("n={n}, corner={corner}"));
            if corner {
                assert_eq!(r.points.len(), 1);
                assert!(r.branches.is_empty());
                assert_eq!(r.points[0].first, [0., 0.]);
                assert_eq!(r.points[0].multiplicity, n as u32);
            } else {
                assert_eq!(r.branches.len(), 1);
                assert!(r.points.is_empty());
                assert_eq!(r.branches[0].multiplicity, n as u32);
                assert_eq!(r.branches[0].first.degree, 1);
                assert_eq!(
                    r.branches[0].first.control_points,
                    [vec![0., 0.], vec![1., 1.]]
                );
            }
        }
    }
}
