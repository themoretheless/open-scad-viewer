//! Closed-domain multiplicities on retained (unrounded) equations.
use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Coverage, Options, Plane, SurfacePlaneComponent, SurfaceSurfaceComponent, SurfaceTrace,
    nurbs_ss::{QuadraticSection, quadratic_plane_contacts, quadratic_sheet_contacts},
    surface_plane, surface_surface,
};

const Z: Plane = Plane {
    normal: [0., 0., 1.],
    offset: 0.,
};
fn field(n: usize, f: impl Fn(usize, usize) -> f64) -> Surface {
    Surface {
        degree_u: n,
        degree_v: 2,
        knots_u: [vec![0.; n + 1], vec![1.; n + 1]].concat(),
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..=n)
            .map(|i| {
                (0..=2)
                    .map(|j| vec![i as f64 / n as f64, j as f64 * 0.5, f(i, j)])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; n + 1],
        periodic_u: false,
        periodic_v: false,
    }
}
fn solve(s: &Surface) -> QuadraticSection {
    quadratic_plane_contacts(s, Z, Options::default())
        .unwrap()
        .expect("supported contact")
}
fn square(i: usize, j: usize) -> f64 {
    // 6(v-u²)² clears the Bernstein denominators exactly.
    (if i == 4 { 6. } else { 0. }) + (if j == 2 { 6. } else { 0. })
        - (i * i - i) as f64 * j as f64 * 0.5
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() <= 2e-13, "{x} != {y}")
}

#[test]
fn isolated_rational_and_irrational_contacts_are_not_missed_at_subdivision_cuts() {
    for (s, u, v) in [
        (
            field(2, |i, j| [1., -2., 4.][i] + [4., -6., 9.][j]),
            1. / 3.,
            2. / 5.,
        ),
        (
            field(4, |i, j| [6., 6., 2., -6., 6.][i] + [0.25, -0.25, 0.25][j]),
            0.5f64.sqrt(),
            0.5,
        ),
    ] {
        let result = solve(&s);
        assert!(result.branches.is_empty());
        assert_eq!(result.points.len(), 1);
        let p = &result.points[0];
        assert_eq!(p.multiplicity, 2);
        assert!(p.uv_error_upper > 0. && p.image_error_upper > 0.);
        close(p.first[0], u);
        close(p.first[1], v);
        let general = surface_plane(&s, Z, Options::default()).unwrap();
        assert_ne!(general.coverage, Coverage::Incomplete, "{general:?}");
        assert!(matches!(
            general.components.as_slice(),
            [SurfacePlaneComponent::Point(_)]
        ));
        assert!(!general.permits_topology_change());
    }
}

#[test]
fn boundary_isolation_distinguishes_a_regular_crossing_and_a_double_zero() {
    for (row, expected) in [([0., 0.5, 1.], 1), ([0., 0., 1.], 2), ([1., 0.5, 0.], 1)] {
        let s = field(2, |i, j| row[i] + [0.25, -0.25, 0.25][j]);
        let result = solve(&s);
        assert_eq!(result.points.len(), 1);
        assert_eq!(result.points[0].multiplicity, expected);
        close(result.points[0].first[1], 0.5);
    }
    let outside = field(2, |i, j| [1., -2., 4.][i] + [4., 2., 1.][j]);
    let r = solve(&outside);
    assert!(r.points.is_empty() && r.branches.is_empty());
}

#[test]
fn double_parabola_and_two_nearby_traces_stay_distinct_from_a_clearance() {
    let delta = 6. * 2f64.powi(-50);
    for (gap, n) in [(0., 1), (-delta, 2), (delta, 0)] {
        let s = field(4, |i, j| square(i, j) + gap);
        let r = solve(&s);
        assert!(r.points.is_empty());
        assert!(r.branches.len() >= n);
        if n == 0 {
            assert!(r.branches.is_empty());
            continue;
        }
        let mut sides = [false; 2];
        for arc in &r.branches {
            assert_eq!(arc.multiplicity, if n == 1 { 2 } else { 1 });
            for i in 0..=20 {
                let p = arc.first.evaluate(i as f64 / 20.).unwrap().point;
                let e = p[1] - p[0] * p[0];
                sides[usize::from(e > 0.)] = true;
                close(e.abs(), (-gap / 6.).sqrt());
            }
        }
        if n == 2 {
            assert!(sides.into_iter().all(|x| x));
        }
    }
    let generic = surface_plane(&field(4, square), Z, Options::default()).unwrap();
    assert_ne!(generic.coverage, Coverage::Incomplete, "{generic:?}");
    assert!(matches!(
        generic.components.as_slice(),
        [SurfacePlaneComponent::Curve {
            trace: SurfaceTrace::Pcurve {
                multiplicity: Some(2),
                ..
            },
            ..
        }]
    ));
}

#[test]
fn repeated_rational_law_clips_on_two_algebraic_chart_edges() {
    // 3(2v+1-4u²)²; 1/2 <= u <= sqrt(3)/2.
    let s = field(4, |i, j| {
        3. + 6. * j as f64 + (if j == 2 { 12. } else { 0. }) + (if i == 4 { 48. } else { 0. })
            - 2. * ((i * i - i) * (j + 1)) as f64
    });
    let r = solve(&s);
    assert_eq!(r.branches.len(), 1);
    let arc = &r.branches[0];
    assert_eq!(arc.multiplicity, 2);
    for i in 0..=128 {
        let f = i as f64 / 128.;
        let p = arc.first.evaluate(f).unwrap().point;
        close(p[0], 0.5 + f * (0.75f64.sqrt() - 0.5));
        close(p[1], 2. * p[0] * p[0] - 0.5);
    }
    assert!(arc.image_error_upper <= 1e-9 && arc.uv_error_upper <= 1e-10);
}

#[test]
fn positive_rational_nonseparable_weights_and_large_origins_keep_the_equation() {
    // ((1+u)v-u)^2 with an independently stored weight on every pole.
    let mut s = field(2, |i, j| {
        [[0., 0., 1.], [0., -0.5, 1.], [1., -1., 1.]][i][j]
    });
    for (i, row) in s.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            let w = [1., 2., 4.][(i + j) % 3];
            p[0] += 1e9 - 1.;
            p[2] = 17. + p[2] / w;
            s.weights[i][j] = w;
        }
    }
    let r = quadratic_plane_contacts(
        &s,
        Plane {
            normal: [0., 0., -3.],
            offset: -51.,
        },
        Options::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(r.branches.len(), 1);
    let arc = &r.branches[0];
    assert_eq!(arc.multiplicity, 2);
    for i in 0..=64 {
        let p = arc.first.evaluate(i as f64 / 64.).unwrap().point;
        close(p[1], p[0] / (1. + p[0]));
    }
}

#[test]
fn paired_nonlinear_sheets_recover_their_own_opposite_clocks() {
    let s = field(4, |i, j| square(i, j) + i as f64 * j as f64 / 8.);
    let t = Surface {
        degree_u: 2,
        degree_v: 4,
        knots_u: vec![-2., -2., -2., 6., 6., 6.],
        knots_v: [vec![5.; 5], vec![7.; 5]].concat(),
        control_points: (0..=2)
            .map(|j| {
                (0..=4)
                    .map(|i| {
                        let x = 1. - i as f64 * 0.25;
                        let y = j as f64 * 0.5;
                        vec![x, y, x * y]
                    })
                    .collect()
            })
            .collect(),
        weights: vec![vec![3.; 5]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    for (a, b) in [(&s, &t), (&t, &s)] {
        let r = quadratic_sheet_contacts(a, b, Options::default())
            .unwrap()
            .unwrap();
        assert_eq!(r.branches.len(), 1);
        let arc = &r.branches[0];
        assert_eq!(arc.multiplicity, 2);
        for i in 0..=48 {
            let f = i as f64 / 48.;
            let uv = arc.first.evaluate(f).unwrap().point;
            let st = arc.second.as_ref().unwrap().evaluate(f).unwrap().point;
            let p = a.evaluate(uv[0], uv[1]).unwrap().point;
            let q = b.evaluate(st[0], st[1]).unwrap().point;
            for (x, y) in p.into_iter().zip(q) {
                close(x, y);
            }
        }
        let general = surface_surface(a, b, Options::default()).unwrap();
        assert_ne!(general.coverage, Coverage::Incomplete, "{general:?}");
        assert!(matches!(
            general.components.as_slice(),
            [SurfaceSurfaceComponent::Curve { .. }]
        ));
        assert!(!general.permits_topology_change());
    }
}

#[test]
fn no_partial_census_on_budget_fold_or_coincidence() {
    let s = field(4, square);
    assert!(
        quadratic_plane_contacts(
            &s,
            Z,
            Options {
                max_boxes: 1,
                ..Default::default()
            }
        )
        .unwrap()
        .is_none()
    );
    assert!(
        quadratic_sheet_contacts(&s, &s, Options::default())
            .unwrap()
            .is_none()
    );
    let nonsquare = field(4, |i, j| square(i, j) - i as f64);
    assert!(
        quadratic_plane_contacts(
            &nonsquare,
            Z,
            Options {
                max_boxes: 50,
                ..Default::default()
            }
        )
        .unwrap()
        .is_none()
    );
    let mut a = s.clone();
    let mut b = field(4, |_, _| 0.);
    for sheet in [&mut a, &mut b] {
        for row in &mut sheet.control_points {
            for p in row {
                p[0] = 0.;
            }
        }
    }
    assert!(
        quadratic_sheet_contacts(&a, &b, Options::default())
            .unwrap()
            .is_none()
    );
}

#[test]
fn two_radicals_have_whole_span_error_and_meet_only_at_the_turn() {
    let s = field(1, |i, j| [0.25, -0.25, 0.25][j] - 0.25 * i as f64);
    let r = solve(&s);
    assert!(r.points.is_empty());
    assert_eq!(r.branches.len(), 2);
    for (k, arc) in r.branches.iter().enumerate() {
        assert_eq!(arc.multiplicity, 1);
        for i in 0..=128 {
            let t = i as f64 / 128.;
            let p = arc.first.evaluate(t).unwrap().point;
            close(p[0], t * t);
            close(p[1], 0.5 + (k as f64 - 0.5) * t);
        }
    }
    let regular = surface_plane(&s, Z, Options::default()).unwrap();
    assert_ne!(regular.coverage, Coverage::Incomplete);
    assert!(!regular.permits_topology_change());
}

fn check_traces(s: &Surface, r: &QuadraticSection) {
    assert!(r.points.is_empty());
    assert_eq!(r.branches.len(), 2);
    for arc in &r.branches {
        assert_eq!(arc.multiplicity, 1);
        let c = &arc.first;
        c.validate().unwrap();
        assert!(arc.uv_error_upper <= 1e-10 && arc.image_error_upper <= 1e-9);
        for i in 0..=512 {
            let uv = c.evaluate(i as f64 / 512.).unwrap().point;
            let z = s.evaluate(uv[0], uv[1]).unwrap().point[2];
            assert!(
                z.abs() <= arc.image_error_upper + 2e-14,
                "{z} > {}",
                arc.image_error_upper
            );
        }
    }
}

#[test]
fn oval_with_two_turns_and_two_boundary_tangencies() {
    let s = field(2, |i, j| [0., -0.5, 0.][i] + [0.25, -0.25, 0.25][j]);
    let r = solve(&s);
    check_traces(&s, &r);
    for i in [0., 1.] {
        let a = r.branches[0].first.evaluate(i).unwrap().point;
        let b = r.branches[1].first.evaluate(i).unwrap().point;
        assert_eq!(a, b);
    }
    for branch in &r.branches {
        assert!(branch.first.control_points.len() > branch.first.degree + 1);
    }
}

#[test]
fn nonsquare_crossing_preserves_two_algebraic_clips_and_the_shared_turn() {
    // 6(v-u²)² - 4u. The positive branch starts at the origin and
    // hits the top edge, the other enters at u³=2/3 and exits at u=1.
    let s = field(4, |i, j| square(i, j) - i as f64);
    let r = solve(&s);
    check_traces(&s, &r);
    let l = &r.branches[0].first;
    let h = &r.branches[1].first;
    let start = l.evaluate(0.).unwrap().point;
    close(start[0], (2.0f64 / 3.).cbrt());
    close(start[1], 0.);
    close(l.evaluate(1.).unwrap().point[0], 1.);
    close(h.evaluate(0.).unwrap().point[0], 0.);
    close(h.evaluate(1.).unwrap().point[1], 1.);
    let tight = Options {
        max_boxes: r.boxes_visited - 1,
        ..Default::default()
    };
    assert!(quadratic_plane_contacts(&s, Z, tight).unwrap().is_none());
    let t = field(4, |_, _| 0.);
    let pair = quadratic_sheet_contacts(&s, &t, Options::default())
        .unwrap()
        .unwrap();
    check_traces(&s, &pair);
    for a in pair.branches {
        assert_eq!(Some(a.first), a.second);
    }
}

#[test]
fn turn_at_an_irrational_root_carries_isolator_and_fit_error() {
    // D=(u³-1/2)/4. One turn is interior, not a representable number.
    let s = field(3, |i, j| {
        [0.25, -0.25, 0.25][j] + 0.125 - if i == 3 { 0.25 } else { 0. }
    });
    let r = solve(&s);
    check_traces(&s, &r);
    let t = 0.5_f64.cbrt();
    for a in r.branches {
        let start = a.first.evaluate(0.).unwrap().point;
        close(start[0], t);
        close(start[1], 0.5);
        assert!(a.uv_error_upper > 0.);
    }
    let shallow = Options {
        max_depth: 5,
        ..Default::default()
    };
    assert!(quadratic_plane_contacts(&s, Z, shallow).unwrap().is_none());
}

#[test]
fn isolated_contact_on_a_regular_radical_is_clipped_by_exact_signs() {
    // 2v+v²+3(u-1/2)² vanishes only on the lower rim, with F_v = 2.
    for gap in [0., 2f64.powi(-49)] {
        let s = field(3, |i, j| {
            [0., 1., 3.][j] + [0.75, -0.25, -0.25, 0.75][i] + gap
        });
        let r = solve(&s);
        assert!(r.branches.is_empty());
        if gap > 0. {
            assert!(r.points.is_empty())
        } else {
            assert_eq!(r.points.len(), 1);
            assert_eq!(r.points[0].first, [0.5, 0.]);
            assert_eq!(r.points[0].multiplicity, 1);
        }
    }
}

fn ruled_heights(columns: [[f64; 2]; 3], transpose: bool) -> Surface {
    let mut surface = field(2, |_, _| 0.);
    let linear = vec![0., 0., 1., 1.];
    let p = |i: usize, j: usize| vec![i as f64 / 2., j as f64, columns[i][j]];
    if transpose {
        surface.degree_u = 1;
        surface.knots_u = linear;
        surface.weights = vec![vec![1.; 3]; 2];
        surface.control_points = (0..2).map(|j| (0..3).map(|i| p(i, j)).collect()).collect();
    } else {
        surface.degree_v = 1;
        surface.knots_v = linear;
        surface.weights = vec![vec![1.; 2]; 3];
        surface.control_points = (0..3).map(|i| (0..2).map(|j| p(i, j)).collect()).collect();
    }
    surface
}

#[test]
fn denominator_zero_between_two_arcs_does_not_clip_either_sign() {
    // F=(4u-1)(1-v)+(3-4u)v. There is no solution at the pole u=1/2.
    for transpose in [false, true] {
        for sign in [1., -1.] {
            let s = ruled_heights(
                [[-sign, 3. * sign], [sign, sign], [3. * sign, -sign]],
                transpose,
            );
            let r = solve(&s);
            let i = usize::from(transpose);
            assert_eq!(r.axis, 1 - i);
            assert!(r.points.is_empty());
            assert_eq!(r.branches.len(), 2);
            for (arc, [lo, hi]) in r.branches.iter().zip([[0., 0.25], [0.75, 1.]]) {
                assert!(arc.first.weights.iter().all(|w| *w > 0.));
                assert_eq!(arc.multiplicity, 1);
                assert!(arc.image_error_upper < 1e-10);
                for k in 0..=100 {
                    let t = k as f64 / 100.;
                    let uv = arc.first.evaluate(t).unwrap().point;
                    let u = lo + (hi - lo) * t;
                    close(uv[i], u);
                    close(uv[1 - i], (4. * u - 1.) / (8. * u - 4.));
                }
            }
        }
    }
}
#[test]
fn a_shared_zero_is_never_replaced_by_a_single_graph() {
    // (2u-1)(1-2v) has an entire generator at u=1/2.
    for transpose in [true, false] {
        let s = ruled_heights([[-1., 1.], [0., 0.], [1., -1.]], transpose);
        assert!(
            quadratic_plane_contacts(&s, Z, Options::default())
                .unwrap()
                .is_none()
        );
    }
}
