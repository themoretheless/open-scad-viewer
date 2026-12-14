use nurbs_core::{
    surface::Surface,
    surface_offset::{CandidateStatus, certify_candidate, inspect_ruled_volume as inspect},
};

fn sector(r: f64) -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![2., 2., 2., 7., 7., 7.],
        knots_v: vec![-75., -75., -73., -73.],
        periodic_u: false,
        periodic_v: false,
        weights: vec![
            vec![1.; 2],
            vec![std::f64::consts::FRAC_1_SQRT_2; 2],
            vec![1.; 2],
        ],
        control_points: [[r, 0.], [r, r], [0., r]]
            .into_iter()
            .map(|[x, y]| vec![vec![x, y, 0.], vec![x, y, 3.]])
            .collect(),
    }
}

#[test]
fn rotating_normal_displacement_is_bounded_on_one_original_cell() {
    for d in [0.25, -0.25] {
        for origin in [0., 8192.] {
            let [a, b] = [sector(2.), sector(2. + d)].map(|mut s| {
                for p in s.control_points.iter_mut().flatten() {
                    // Proper coordinate permutation and common translation.
                    p.rotate_left(1);
                    p[1] += origin;
                    p[2] -= origin;
                }
                s
            });
            let c = certify_candidate(&a, &b, d, 1e-8, 1).unwrap();
            assert_eq!(c.status, CandidateStatus::Within);
            assert!(c.error_upper.unwrap() <= 1e-8);
            assert_eq!(c.cells, 1);
            let r = inspect(&a, &b, 10_000).unwrap();
            assert_eq!(r.orientation, Some(if d > 0. { 1 } else { -1 }), "{r:?}");
            assert_eq!(r.unresolved_cell, None);
            assert!(r.cells > 1);
            let partial = inspect(&a, &b, r.cells - 1).unwrap();
            assert_eq!(partial.orientation, None);
            assert_eq!(partial.cells, r.cells - 1);
            assert!(partial.unresolved_cell.is_some());
            assert_eq!(
                inspect(&b, &a, r.cells).unwrap().orientation,
                r.orientation.map(|x| -x)
            );
        }
    }
}

#[test]
fn sign_and_interior_defects_are_not_lost_by_squaring() {
    let a = sector(2.);
    let mut b = sector(2.25);
    assert_ne!(
        certify_candidate(&a, &b, -0.25, 1e-8, 12).unwrap().status,
        CandidateStatus::Within
    );
    b.control_points[1][0][2] += 1e-5;
    assert_ne!(
        certify_candidate(&a, &b, 0.25, 1e-8, 128).unwrap().status,
        CandidateStatus::Within
    );
}

fn ramp(z: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-4., -4., -3., 9., 12., 12.],
        knots_v: vec![5., 5., 7., 7.],
        periodic_u: false,
        periodic_v: false,
        weights: vec![vec![1.; 2]; 4],
        control_points: [-4., -3., 9., 12.]
            .into_iter()
            .map(|x| vec![vec![x, 5., z], vec![x, 7., z + 0.125]])
            .collect(),
    }
}

#[test]
fn multiple_unequal_spans_need_one_global_coordinate_system() {
    let a = ramp(-1.);
    let b = ramp(1.);
    let c = inspect(&a, &b, 3).unwrap();
    assert_eq!(c.orientation, Some(1));
    assert_eq!(c.cells, 3);
    let c = inspect(&a, &b, 2).unwrap();
    assert_eq!(c.orientation, None);
    assert_eq!(c.unresolved_cell, Some([[9., 12.], [5., 7.]]));
}

#[test]
fn regular_caps_can_collapse_at_an_interior_level() {
    let a = ramp(-1.);
    let mut b = ramp(1.);
    for p in b.control_points.iter_mut().flatten() {
        p[0] *= -2.;
        p[1] *= -2.;
    }
    // At t=1/3 the whole u direction is collapsed. Both caps have
    // positive xy orientation, and the middle level is itself regular.
    let r = inspect(&a, &b, 4096).unwrap();
    assert_eq!(r.orientation, None);
    assert!(r.unresolved_cell.is_some());
    let r = inspect(&a, &a, 4096).unwrap();
    assert_eq!(r.orientation, None);
}

#[test]
fn one_folded_outer_span_blocks_all_positive_inner_spans() {
    let mut a = ramp(0.);
    let mut b = ramp(1.);
    for s in [&mut a, &mut b] {
        for p in &mut s.control_points[3] {
            p[0] = 7.;
        }
    }
    let c = inspect(&a, &b, 256).unwrap();
    assert_eq!(c.orientation, None);
    assert!(c.unresolved_cell.unwrap()[0][0] >= 9.);
}

#[test]
fn input_contract_excludes_detached_charts_and_unrelated_weights() {
    let a = ramp(0.);
    let mut b = ramp(1.);
    for work in [0, 100001] {
        assert!(inspect(&a, &b, work).is_err());
    }
    b.weights[0][0] = 2.;
    assert!(inspect(&a, &b, 100).is_err());
    b.weights[0][0] = 1.;
    b.knots_u[2] = b.knots_u[3];
    assert!(inspect(&b, &b, 100).is_err());
    let mut a = ramp(0.);
    a.knots_v[0] = 4.;
    assert!(inspect(&a, &a, 100).is_err());
}
