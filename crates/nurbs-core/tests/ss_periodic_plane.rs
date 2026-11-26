use num_rational::BigRational as Q;
use nurbs_core::{ss_intersection as ss, surface::Surface};
#[path = "common/periodic_extrusion.rs"]
mod fixture;
fn plane(height: f64, radius: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-3., -3., 5., 5.],
        knots_v: vec![10., 10., 14., 14.],
        control_points: vec![
            vec![
                vec![-radius, -radius, height],
                vec![-radius, radius, height],
            ],
            vec![vec![radius, -radius, height], vec![radius, radius, height]],
        ],
        weights: vec![vec![3.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}
fn pair(scale: f64, height: f64) -> ss::FiberSources {
    let mut s = fixture::source(1);
    for row in &mut s.control_points {
        row[1][0] *= scale;
        row[1][1] *= scale;
    }
    ss::FiberSources::new(&s, &plane(height, 2.)).unwrap()
}
fn own(source: &ss::FiberSources) -> ss::QualifiedPeriodicPlaneSS {
    let o = ss::qualify_periodic_plane_ss(source, Default::default()).unwrap();
    o.reverify().unwrap();
    o
}
#[test]
fn periodic_cylinder_section_has_one_complete_closed_contour_and_original_seam() {
    let source = pair(1., 1.);
    let saved = (source.first().clone(), source.second().clone());
    let o = own(&source);
    assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::ClosedContour);
    assert!(o.covers_entire_surfaces());
    assert!(o.support_proof().proven);
    assert_eq!(o.transverse_parameter(), Some(&Q::new(1.into(), 2.into())));
    assert!(
        o.level_control_points()
            .iter()
            .all(|p| p[2] == Q::from_integer(1.into()))
    );
    let generic = ss::construct_qualified_ss_branches(&source, Default::default()).unwrap();
    assert!(matches!(
        generic,
        ss::QualifiedSurfaceIntersection::PeriodicPlaneSection(_)
    ));
    generic.reverify().unwrap();
    assert!(generic.covers_entire_surfaces());
    assert_eq!(saved, (source.first().clone(), source.second().clone()));
}
#[test]
fn periodic_section_preserves_the_original_rational_plane_and_seam() {
    let original = pair(1., 1.);
    let mut rational = original.second().clone();
    rational.degree_u = 2;
    rational.knots_u = vec![-3., -3., -3., 5., 5., 5.];
    rational.control_points = [-2., -1., 2.].map(|x| {
        vec![vec![x, -2., 1.], vec![x, 2., 1.]]
    }).to_vec();
    rational.weights = vec![vec![1.; 2], vec![2.; 2], vec![3.; 2]];
    let source = ss::FiberSources::new(original.first(), &rational).unwrap();
    let owner = own(&source);
    assert_eq!(owner.kind(), ss::PeriodicPlaneSSKind::ClosedContour);
    assert_eq!(owner.source().second(), &rational);
    assert_eq!(owner.periodic_axis(), 0);
    assert_eq!(owner.level_control_points(), own(&original).level_control_points());
    let wire = owner.to_root_wire(Default::default(), 64).unwrap();
    wire.reverify().unwrap();
    assert!(wire.edges().iter().all(|edge| edge.curve().source().second() == &rational));
}

#[test]
fn positive_taper_keeps_exact_level_coefficients() {
    let o = own(&pair(0.5, 1.));
    assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::ClosedContour);
    assert_eq!(o.level_control_points()[0][0], Q::new(3.into(), 4.into()));
    assert!(o.pole_point().is_none());
}
#[test]
fn rational_clock_is_not_rounded_and_natural_domains_are_preserved() {
    let source = pair(1., 1.);
    let mut s = source.first().clone();
    for row in &mut s.weights {
        row[1] *= 2.;
    }
    s.knots_v = vec![-2., -2., 6., 6.];
    let source = ss::FiberSources::new(&s, source.second()).unwrap();
    let o = own(&source);
    assert_eq!(o.transverse_parameter(), Some(&Q::new(2.into(), 3.into())));
    assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::ClosedContour);
    o.to_root_wire(Default::default(), 64)
        .unwrap()
        .reverify()
        .unwrap();
}
#[test]
fn either_collapsed_shore_is_one_point_instead_of_a_degenerate_closed_edge() {
    for reverse in [false, true] {
        let source = pair(0., 2.);
        let mut s = source.first().clone();
        if reverse {
            for row in &mut s.control_points {
                row.swap(0, 1);
            }
            for row in &mut s.weights {
                row.swap(0, 1);
            }
        }
        let source = ss::FiberSources::new(&s, &plane(2., 0.125)).unwrap();
        let o = own(&source);
        assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::CollapsedPoleContact);
        assert_eq!(
            o.pole_point(),
            Some(&[
                Q::from_integer(0.into()),
                Q::from_integer(0.into()),
                Q::from_integer(2.into())
            ])
        );
        assert!(
            o.level_control_points()
                .iter()
                .all(|p| Some(p) == o.pole_point())
        );
        let generic = ss::construct_qualified_ss_branches(&source, Default::default()).unwrap();
        generic.reverify().unwrap();
    }
}
#[test]
fn outside_height_is_a_complete_empty_intersection() {
    for h in [-1., 3.] {
        let o = own(&pair(1., h));
        assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::Disjoint);
        assert!(o.level_control_points().is_empty());
        assert!(o.transverse_parameter().is_none());
    }
}
#[test]
fn parameter_axis_and_operand_reversal_keep_original_quotient_ownership() {
    let source = pair(0.5, 1.);
    let mut s = source.first().clone();
    let old = s.control_points.clone();
    let w = s.weights.clone();
    s.control_points = (0..2)
        .map(|j| (0..old.len()).map(|i| old[i][j].clone()).collect())
        .collect();
    s.weights = (0..2)
        .map(|j| (0..w.len()).map(|i| w[i][j]).collect())
        .collect();
    std::mem::swap(&mut s.degree_u, &mut s.degree_v);
    std::mem::swap(&mut s.knots_u, &mut s.knots_v);
    s.periodic_u = false;
    s.periodic_v = true;
    for reverse in [false, true] {
        let source = if reverse {
            ss::FiberSources::new(source.second(), &s)
        } else {
            ss::FiberSources::new(&s, source.second())
        }
        .unwrap();
        let o = own(&source);
        assert_eq!(o.periodic_axis(), 1);
        assert_eq!(o.periodic_surface(), usize::from(reverse));
        let wire = o.to_root_wire(Default::default(), 64).unwrap();
        wire.reverify().unwrap();
        let mut expected = [0; 4];
        expected[2 * usize::from(reverse) + 1] = 1;
        assert_eq!(wire.edges().last().unwrap().end().phase(), expected);
    }
}
#[test]
fn finite_plane_clipping_double_winding_and_damaged_seams_cannot_claim_a_full_contour() {
    let s = fixture::source(1);
    assert!(
        ss::qualify_periodic_plane_ss(
            &ss::FiberSources::new(&s, &plane(1., 0.5)).unwrap(),
            Default::default()
        )
        .is_err()
    );
    let double = fixture::source(2);
    assert!(
        ss::qualify_periodic_plane_ss(
            &ss::FiberSources::new(&double, &plane(1., 2.)).unwrap(),
            Default::default()
        )
        .is_err()
    );
    let mut bad = s.clone();
    bad.control_points[0][0][0] = bad.control_points[0][0][0].next_up();
    let repeated = bad.control_points.len() - 2;
    bad.control_points[repeated][0][0] = bad.control_points[0][0][0];
    assert!(
        ss::qualify_periodic_plane_ss(
            &ss::FiberSources::new(&bad, &plane(1., 2.)).unwrap(),
            Default::default()
        )
        .is_err()
    );
    let mut collapse = s.clone();
    for row in &mut collapse.control_points {
        row[1][0] *= -0.5;
        row[1][1] *= -0.5;
    }
    assert!(
        ss::qualify_periodic_plane_ss(
            &ss::FiberSources::new(&collapse, &plane(1., 2.)).unwrap(),
            Default::default()
        )
        .is_err()
    );
}
#[test]
fn budgets_and_invalid_limits_never_publish_partial_periodic_owners() {
    let source = pair(1., 1.);
    for limits in [
        ss::PeriodicSSBuildLimits {
            max_pairs: 1,
            max_cells: 100000,
        },
        ss::PeriodicSSBuildLimits {
            max_pairs: 10000,
            max_cells: 1,
        },
    ] {
        assert_eq!(
            ss::qualify_periodic_plane_ss(&source, limits)
                .unwrap_err()
                .code,
            "NURBS_RESOURCE_LIMIT"
        );
        let limits = ss::QualifiedSSBuildLimits {
            periodic: limits,
            ..Default::default()
        };
        assert_eq!(
            ss::construct_qualified_ss_branches(&source, limits)
                .unwrap_err()
                .code,
            "NURBS_RESOURCE_LIMIT"
        );
    }
    assert!(
        ss::qualify_periodic_plane_ss(
            &source,
            ss::PeriodicSSBuildLimits {
                max_pairs: 0,
                ..Default::default()
            }
        )
        .is_err()
    );
    let full = own(&source);
    // The observed work is not a minimal required budget: the underlying
    // bounded proof may choose a different valid partition. Every admitted
    // owner must fit its actual caller allowance and independently replay.
    for budget in [full.cells() - 1, full.cells(), full.cells() + 1] {
        if let Ok(owner) = ss::qualify_periodic_plane_ss(
            &source,
            ss::PeriodicSSBuildLimits {
                max_cells: budget,
                ..Default::default()
            },
        ) {
            assert!(owner.cells() <= budget);
            owner.reverify().unwrap();
        }
    }
}

#[test]
fn world_coordinate_permutation_preserves_the_exact_section() {
    let source = pair(0.5, 1.);
    let mut s = source.first().clone();
    let mut p = source.second().clone();
    for surface in [&mut s, &mut p] {
        for point in surface.control_points.iter_mut().flatten() {
            point.swap(1, 2);
        }
    }
    let source = ss::FiberSources::new(&s, &p).unwrap();
    let o = own(&source);
    assert_eq!(o.kind(), ss::PeriodicPlaneSSKind::ClosedContour);
    assert!(
        o.level_control_points()
            .iter()
            .all(|p| p[1] == Q::from_integer(1.into()))
    );
}

#[test]
fn rational_cylinder_quadrant_lifts_both_crossing_planes_in_native_uv() {
    use num_traits::ToPrimitive;
    let surface = Surface {
        degree_u: 2, degree_v: 1,
        knots_u: vec![3., 3., 3., 5., 5., 5.],
        knots_v: vec![-2., -2., 2., 2.],
        control_points: [[1., 0.], [1., 1.], [0., 1.]].into_iter()
            .map(|[x,y]| vec![vec![x,y,-2.], vec![x,y,2.]]).collect(),
        weights: vec![vec![1.;2], vec![std::f64::consts::FRAC_1_SQRT_2;2], vec![1.;2]],
        periodic_u: false, periodic_v: false,
    };
    for slope in [-1., 1.] {
        let arcs = ss::ruled_plane_native_arcs(&surface, [-slope,0.,1.], 0., 64)
            .unwrap().unwrap();
        assert_eq!(arcs.len(), 1);
        for i in 0..=16 {
            let t = Q::new(i.into(), 16.into());
            let mut row = arcs[0].clone();
            while row.len() > 1 {
                row = row.windows(2).map(|p| std::array::from_fn(|k|
                    &p[0][k] + &t * (&p[1][k] - &p[0][k]))).collect();
            }
            let uv = &row[0];
            let u = &uv[0] / &uv[2];
            let v = &uv[1] / &uv[2];
            assert_eq!(u, Q::from_integer(3.into()) + Q::from_integer(2.into()) * t);
            let p = surface.evaluate(u.to_f64().unwrap(), v.to_f64().unwrap()).unwrap().point;
            assert!((p[2] - slope*p[0]).abs() < 1e-12);
            if i == 16 { assert_eq!(v, Q::from_integer(0.into())); }
        }
    }
}

#[test]
fn periodic_crossing_sections_keep_native_seam_and_both_branch_nodes() {
    let mut wall = fixture::source(1);
    for p in wall.control_points.iter_mut().flatten() { p[2] = 2.*p[2] - 2.; }
    assert!(ss::ruled_plane_span_arcs(&wall, [1.,0.,1.], 0., 3).is_err());
    let branches = [-1., 1.].map(|slope|
        ss::ruled_plane_span_arcs(&wall, [-slope,0.,1.], 0., 32).unwrap().unwrap());
    let mut nodes = Vec::new();
    for branch in branches {
        assert_eq!(branch.len(), 4);
        let mut ports = Vec::new();
        for (i, span) in branch.iter().enumerate() {
            assert_eq!(span.domain[0], [i as f64, (i+1) as f64]);
            assert_eq!(span.arcs.len(), 1);
            let uv = |p: &[Q;3]| [&p[0]/&p[2], &p[1]/&p[2]];
            let start = uv(span.arcs[0].first().unwrap());
            let end = uv(span.arcs[0].last().unwrap());
            if i > 0 { assert_eq!(ports.last(), Some(&start)); }
            else { ports.push(start); }
            ports.push(end);
        }
        assert_eq!(ports[0][1], ports[4][1]);
        nodes.push(ports);
    }
    let shared: Vec<_> = (0..5).filter(|&i| nodes[0][i] == nodes[1][i]).collect();
    assert_eq!(shared, [1, 3]);
}

#[test]
fn orthogonal_walls_pair_every_world_span_in_both_native_charts() {
    let mut a = fixture::source(1);
    for p in a.control_points.iter_mut().flatten() { p[2] = 2.*p[2]-2.; }
    let mut b = a.clone();
    for p in b.control_points.iter_mut().flatten() {
        let (x,z) = (p[0],p[2]); p[0]=z; p[2]=-x;
    }
    for sign in [-1.,1.] {
        let paired = ss::paired_ruled_plane_sections([&a,&b],[sign,0.,1.],0.,256).unwrap().unwrap();
        assert_eq!(paired.len(),4);
        assert!(paired.iter().all(|segment| segment.world.len()==3 && segment.uv.iter().all(|c| c.len()==4)));
        for (i,segment) in paired.iter().enumerate() {
            assert_eq!(segment.domains[0][0][0],i as f64);
            // Use an asymmetric interior clock to expose an incorrectly reversed UV lift.
            let eval = |poles: Vec<Vec<Q>>| {
                let mut row = poles;
                while row.len() > 1 {
                    row = row.windows(2).map(|pair| pair[0].iter().zip(&pair[1])
                        .map(|(a,b)| (a*Q::from_integer(2.into())+b)/Q::from_integer(3.into()))
                        .collect()).collect();
                }
                let p = row.pop().unwrap();
                p[..p.len()-1].iter().map(|v| {
                    use num_traits::ToPrimitive;
                    (v/p.last().unwrap()).to_f64().unwrap()
                }).collect::<Vec<_>>()
            };
            let world = eval(segment.world.iter().map(|p| p.to_vec()).collect());
            for (surface, lift) in [&a, &b].into_iter().zip(&segment.uv) {
                let uv = eval(lift.iter().map(|p| p.to_vec()).collect());
                let lifted = surface.evaluate(uv[0], uv[1]).unwrap().point;
                assert!((0..3).all(|k| (lifted[k]-world[k]).abs() < 1e-12));
            }
            let p = segment.world.last().unwrap();
            let next = &paired[(i+1)%4].world[0];
            assert!((0..3).all(|k| &p[k]*&next[3] == &next[k]*&p[3]));
        }
    }
    let automatic = ss::complete_ruled_bisector_sections([&a,&b], 1024).unwrap().unwrap();
    assert_eq!(automatic.iter().map(Vec::len).collect::<Vec<_>>(), [4,4]);
    let sources = ss::FiberSources::new(&a, &b).unwrap();
    let owned = ss::construct_qualified_ss_branches(&sources, Default::default()).unwrap();
    assert!(matches!(owned, ss::QualifiedSurfaceIntersection::RuledSections(_)));
    assert!(owned.covers_entire_surfaces());
    owned.reverify().unwrap();
    b.control_points[2][0][1] += 0.01;
    assert!(ss::complete_ruled_bisector_sections([&a,&b], 1024).unwrap().is_none());
    assert!(ss::paired_ruled_plane_sections([&a,&b],[1.,0.,1.],0.,256).unwrap().is_none());
}

#[test]
fn matching_sections_do_not_certify_extra_profile_folds() {
    let mut a = fixture::source(1);
    for (i,row) in a.control_points.iter_mut().enumerate() {
        for p in row {
            p[2] = 2.*p[2]-2.;
            if i % 2 == 1 { p[1] *= 2.; }
        }
    }
    let mut b = a.clone();
    for p in b.control_points.iter_mut().flatten() {
        let (x,z) = (p[0],p[2]); p[0]=z; p[2]=-x;
    }
    assert_eq!(ss::discover_ruled_bisector_sections([&a,&b],1024).unwrap().len(),2);
    assert!(ss::complete_ruled_bisector_sections([&a,&b],1024).unwrap().is_none());
}
