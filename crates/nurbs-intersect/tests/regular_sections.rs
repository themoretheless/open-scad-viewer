//! The residuals below have exact dyadic tensor coefficients. Direct
//! evaluation of the original sheet independently checks both UV clocks.
use nurbs_core::surface::{Axis, Surface};
use nurbs_intersect::{
    Coverage, Options, Plane,
    nurbs_ss::{QuadraticSection, quadratic_plane_contacts, quadratic_sheet_contacts},
    surface_plane, surface_surface,
};
const Z: Plane = Plane {
    normal: [0., 0., 1.],
    offset: 0.,
};

fn graph(n: usize, z: impl Fn(usize, usize) -> f64) -> Surface {
    let k = [vec![0.; n + 1], vec![1.; n + 1]].concat();
    Surface {
        degree_u: n,
        degree_v: n,
        knots_u: k.clone(),
        knots_v: k,
        periodic_u: false,
        periodic_v: false,
        control_points: (0..=n)
            .map(|i| (0..=n).map(|j| vec![i as f64, j as f64, z(i, j)]).collect())
            .collect(),
        weights: vec![vec![1.; n + 1]; n + 1],
    }
}

fn trace(s: &Surface) -> QuadraticSection {
    let o = Options::default();
    let section = quadratic_plane_contacts(s, Z, o)
        .unwrap()
        .expect("complete regular atlas");
    eprintln!(
        "{} events, {} points, {} arcs, {} poles",
        section.boxes_visited,
        section.points.len(),
        section.branches.len(),
        section
            .branches
            .iter()
            .map(|b| b.first.control_points.len())
            .sum::<usize>()
    );
    assert!(section.boxes_visited <= o.max_boxes);
    for path in &section.branches {
        assert!(path.image_error_upper <= o.distance_tolerance);
        assert!(path.uv_error_upper <= o.parameter_tolerance);
        assert_eq!(path.multiplicity, 1);
        path.first.validate().unwrap();
        for i in 0..=150 {
            let q = path.first.evaluate(i as f64 / 150.).unwrap().point;
            let d = s.evaluate(q[0], q[1]).unwrap().point[2].abs();
            assert!(d <= path.image_error_upper + 3e-14, "residual {d} at {q:?}");
        }
    }
    section
}

fn cubic(i: usize, j: usize) -> f64 {
    j as f64 + f64::from(j == 3) - 0.25 - f64::from(i == 3)
}

#[test]
fn nonrational_cubic_graph_has_a_verified_clock_and_no_partial_budget_results() {
    // 3v+v^3=1/4+u^3. A sampled point cloud cannot certify all preimages.
    let s = graph(3, cubic);
    let result = trace(&s);
    assert!(result.points.is_empty());
    assert_eq!(result.branches.len(), 1);
    let p = &result.branches[0];
    assert_eq!(p.axis, 1);
    assert_eq!(p.first.control_points[0][0], 0.);
    assert_eq!(p.first.control_points.last().unwrap()[0], 1.);
    for i in 0..=100 {
        let q = p.first.evaluate(i as f64 / 100.).unwrap().point;
        let (u, v) = (q[0], q[1]);
        let exact = 2. * ((0.125 + u.powi(3) / 2.).asinh() / 3.).sinh();
        assert!((v - exact).abs() <= p.uv_error_upper + 2e-15);
    }
    assert!(
        quadratic_plane_contacts(
            &s,
            Z,
            Options {
                max_boxes: result.boxes_visited - 1,
                ..Options::default()
            }
        )
        .unwrap()
        .is_none()
    );
    let report = surface_plane(&s, Z, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.components.is_empty());
}

#[test]
fn isolated_tangent_clipped_ends_and_clearance_have_distinct_censuses() {
    // F=3v+v^3+(2u-1)^2(1+u). An exact tangent to the lower rim.
    let s = |lift| {
        graph(3, |i, j| {
            j as f64 + f64::from(j == 3) + [1., 0., -1., 2.][i] + lift
        })
    };
    let result = trace(&s(0.));
    assert!(result.branches.is_empty());
    assert_eq!(result.points.len(), 1);
    assert_eq!(result.points[0].first, [0.5, 0.]);
    assert_eq!(result.points[0].multiplicity, 1);
    let disjoint = trace(&s(1. / 1024.));
    assert!(disjoint.points.is_empty() && disjoint.branches.is_empty());
    let cut = trace(&s(-1. / 1024.));
    assert!(cut.points.is_empty());
    assert_eq!(cut.branches.len(), 1);
    let line = &cut.branches[0].first;
    assert_eq!(line.control_points[0][1], 0.);
    assert_eq!(line.control_points.last().unwrap()[1], 0.);
    assert!(line.evaluate(0.5).unwrap().point[1] > 1e-5);
    let clipped = trace(&graph(3, |i, j| {
        j as f64 + f64::from(j == 3) + 1. - 8. * f64::from(i == 3)
    }));
    assert_eq!(clipped.branches.len(), 1);
    let c = &clipped.branches[0].first;
    assert_eq!(c.control_points[0], [0.5, 0.]);
    let end = c.control_points.last().unwrap();
    assert_eq!(end[1], 1.);
    assert!((end[0] - 0.625f64.cbrt()).abs() < 1e-14);
}

#[test]
fn regular_quartic_oval_is_covered_with_solved_direction_changes() {
    let v = [4., -1., 0., -1., 4.];
    let s = graph(4, |i, j| v[i] + v[j] - 1.25);
    let r = trace(&s);
    assert!(r.points.is_empty());
    assert!(r.branches.iter().any(|p| p.axis == 0) && r.branches.iter().any(|p| p.axis == 1));
    let ends: Vec<_> = r
        .branches
        .iter()
        .flat_map(|p| {
            [
                &p.first.control_points[0],
                p.first.control_points.last().unwrap(),
            ]
        })
        .collect();
    for p in &ends {
        assert_eq!(
            ends.iter()
                .filter(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-10)
                .count(),
            2,
            "{p:?} {ends:?}"
        );
    }
    assert!(ends.iter().any(|p| p[0] < 0.25));
    assert!(ends.iter().any(|p| p[1] > 0.75));
}

#[test]
fn a_whole_dyadic_line_has_one_owner_and_an_unresolved_singular_region_never_returns_a_subset() {
    let s = graph(3, |i, j| [-6., 2., -2., 6.][j] * (1. + f64::from(i == 3)));
    let r = trace(&s);
    assert!(r.points.is_empty());
    let mut length = 0.;
    for b in &r.branches {
        for p in &b.first.control_points {
            assert_eq!(p[1], 0.5);
        }
        length += b.first.control_points.last().unwrap()[0] - b.first.control_points[0][0];
    }
    assert_eq!(length, 1.);
    let v = [-1., 1., -1., 1.];
    let bad = graph(3, |i, j| v[i] + v[j]);
    assert!(
        quadratic_plane_contacts(
            &bad,
            Z,
            Options {
                max_depth: 3,
                ..Default::default()
            }
        )
        .unwrap()
        .is_none()
    );
}

#[test]
fn paired_cubic_graphs_and_original_knot_domains_share_the_same_geometric_clock() {
    let a = graph(3, cubic);
    let mut b = graph(3, |_, _| 0.);
    b.knots_u = vec![-2., -2., -2., -2., 5., 5., 5., 5.];
    b.knots_v = vec![11., 11., 11., 11., 15., 15., 15., 15.];
    let r = quadratic_sheet_contacts(&a, &b, Options::default())
        .unwrap()
        .unwrap();
    assert_eq!(r.branches.len(), 1);
    let p = &r.branches[0];
    for k in 0..=200 {
        let t = k as f64 / 200.;
        let u = p.first.evaluate(t).unwrap().point;
        let v = p.second.as_ref().unwrap().evaluate(t).unwrap().point;
        let x = a.evaluate(u[0], u[1]).unwrap().point;
        let y = b.evaluate(v[0], v[1]).unwrap().point;
        for j in 0..3 {
            assert!((x[j] - y[j]).abs() <= p.image_error_upper + 1e-14);
        }
    }
    let report = surface_surface(&a, &b, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.components.is_empty());
}

#[test]
fn a_shared_knot_contact_belongs_to_all_closed_cells_or_to_an_incident_branch() {
    for sign in [1., -1.] {
        let mut s = graph(3, cubic);
        s.knots_v = vec![0., 0., 0., 0., 0.5, 0.5, 0.5, 1., 1., 1., 1.];
        let h = [4. * sign, 2. * sign, sign, 0., 1., 2., 4.];
        s.weights = vec![vec![1.; 7]; 4];
        for (i, row) in s.control_points.iter_mut().enumerate() {
            *row = h
                .iter()
                .enumerate()
                .map(|(j, z)| vec![i as f64, j as f64, z + [1., 0., -1., 2.][i]])
                .collect();
        }
        let r = trace(&s);
        if sign > 0. {
            assert!(r.branches.is_empty());
            assert_eq!(r.points.len(), 1);
            assert_eq!(r.points[0].first, [0.5, 0.5]);
        } else {
            assert!(r.points.is_empty());
            assert!(!r.branches.is_empty());
            for b in &r.branches {
                assert!(b.first.control_points.iter().all(|p| p[1] <= 0.5));
            }
        }
    }
    let s = graph(3, cubic)
        .edit_axis(Axis::U, |c| c.insert(0.25, 1))
        .unwrap()
        .edit_axis(Axis::V, |c| c.insert(0.5, 2))
        .unwrap();
    let r = trace(&s);
    assert_eq!(r.branches.len(), 1);
    assert_eq!(r.branches[0].first.control_points.last().unwrap()[0], 1.);
}

#[test]
fn high_degree_rational_sheet_uses_the_homogeneous_residual_without_binomial_overflow() {
    for n in [5, 9, 12] {
        let mut s = graph(n, |i, j| {
            j as f64 + f64::from(j == n) - 0.25 - f64::from(i == n)
        });
        for i in 0..=n {
            for j in 0..=n {
                let w = if (i + j) % 3 == 0 { 2. } else { 1. };
                s.weights[i][j] = w;
                s.control_points[i][j][2] /= w;
            }
        }
        let result = trace(&s);
        assert_eq!(result.branches.len(), 1);
        for i in 0..=100 {
            let b = &result.branches[0];
            let p = b.first.evaluate(i as f64 / 100.).unwrap().point;
            let error = (n as f64 * p[1] + p[1].powi(n as i32) - 0.25 - p[0].powi(n as i32)).abs();
            assert!(error / n as f64 <= b.uv_error_upper + 2e-14);
        }
    }
}

#[test]
fn clip_a_high_order_trace_to_a_smaller_inclined_affine_target_in_both_orders() {
    // Along the plane x=z the source projects to (3u,3v,3u). Only
    // 1/6<=u<=5/6 is inside the target. No high-order XYZ lift is needed.
    let mut s = graph(3, cubic);
    for p in s.control_points.iter_mut().flatten() {
        let z = p[2];
        p[2] = p[0] - z;
        p[0] += z;
    }
    let mut plane = graph(1, |_, _| 0.);
    for p in plane.control_points.iter_mut().flatten() {
        p[0] = 0.5 + 2. * p[0];
        p[1] *= 3.;
        p[2] = p[0];
    }
    plane.knots_u = vec![-2., -2., 5., 5.];
    plane.knots_v = vec![11., 11., 15., 15.];
    for swapped in [false, true] {
        let (a, b) = if swapped { (&plane, &s) } else { (&s, &plane) };
        let r = surface_surface(a, b, Options::default()).unwrap();
        assert_eq!(
            r.coverage,
            Coverage::NumericallyResolved,
            "{:?}",
            r.unresolved
        );
        assert_eq!(r.components.len(), 1);
        let nurbs_intersect::SurfaceSurfaceComponent::Curve { first, second, .. } =
            &r.components[0]
        else {
            panic!()
        };
        for i in 0..=128 {
            let t = i as f64 / 128.;
            let p = first.evaluate(t).unwrap().point;
            let q = second.evaluate(t).unwrap().point;
            for j in 0..3 {
                assert!((p[j] - q[j]).abs() <= 1e-9);
            }
            assert!(p[0] >= 0.5 - 1e-9 && p[0] <= 2.5 + 1e-9);
        }
        for (t, x) in [(0., 0.5), (1., 2.5)] {
            assert!((first.evaluate(t).unwrap().point[0] - x).abs() <= 1e-9);
        }
    }
}
