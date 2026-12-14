use nurbs_core::{curve::Curve, surface::Surface};
use nurbs_intersect::{
    Contact, Coverage, CurvePlaneComponent, Options, Plane, SurfaceSurfaceComponent, curve_plane,
    surface_surface,
};

fn polynomial(z: &[f64]) -> Curve {
    let n = z.len();
    Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: z
            .iter()
            .enumerate()
            .map(|(i, z)| vec![i as f64, 0., *z])
            .collect(),
        weights: vec![1.; n],
        periodic: false,
    }
}

fn plane() -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset: 0.,
    }
}

#[test]
fn exact_thirds_and_mixed_orders_survive_the_public_query() {
    for (z, expected) in [
        (&[1., -2., 4.][..], vec![(1. / 3., 2)]),
        (
            &[90., -120., 145., -150., 120., -80.][..],
            vec![(1. / 3., 3), (0.75, 2)],
        ),
    ] {
        let mut source = polynomial(z);
        source.knots.iter_mut().for_each(|t| *t = -2. + 7. * *t);
        let report = curve_plane(&source, plane(), Options::default()).unwrap();
        assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
        assert_eq!(report.components.len(), expected.len(), "{report:?}");
        assert!(!report.permits_topology_change());
        for (c, (root, multiplicity)) in report.components.iter().zip(expected) {
            let CurvePlaneComponent::Point(p) = c else {
                panic!("isolated root")
            };
            let t = -2. + root * 7.;
            assert_eq!(p.contact, Contact::Tangent { multiplicity });
            assert!(
                p.parameter_interval[0] <= t && t <= p.parameter_interval[1],
                "{p:?}"
            );
            assert!(p.parameter_interval[1] - p.parameter_interval[0] <= 1e-10);
            assert!(p.plane_residual <= 1e-9);
        }
    }
}

fn bicubic(f: impl Fn(f64, f64) -> [f64; 3]) -> Surface {
    Surface {
        degree_u: 3,
        degree_v: 3,
        knots_u: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: (0..4)
            .map(|i| (0..4).map(|j| f(i as f64, j as f64).to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; 4]; 4],
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn finite_bicubics_return_the_segment_in_both_charts() {
    let xy = bicubic(|u, v| [u, v, 0.]);
    let yz = bicubic(|u, v| [1.5, 1. + u, v - 1.]);
    for (a, b) in [(&xy, &yz), (&yz, &xy)] {
        let result = surface_surface(a, b, Options::default()).unwrap();
        assert_eq!(result.coverage, Coverage::Complete);
        let [SurfaceSurfaceComponent::Curve { first, second, .. }] = &*result.components else {
            panic!("{result:?}")
        };
        for i in 0..=32 {
            let t = f64::from(i) / 32.;
            let p = first.evaluate(t).unwrap();
            let q = second.evaluate(t).unwrap();
            assert!((p.point[0] - 1.5).abs() < 1e-12);
            assert!(p.point[2].abs() < 1e-12);
            assert!(
                (p.point[1] - 1. - 2. * t)
                    .abs()
                    .min((p.point[1] - 3. + 2. * t).abs())
                    < 1e-12
            );
            assert!(
                p.point
                    .iter()
                    .zip(q.point)
                    .all(|(x, y)| (x - y).abs() < 1e-12)
            );
        }
    }
}

#[test]
fn a_non_affine_line_parameterization_must_never_look_disjoint() {
    let xy = bicubic(|u, v| [u * u, v, 0.]);
    let yz = bicubic(|u, v| [1.5, u, v - 1.]);
    let result = surface_surface(&xy, &yz, Options::default()).unwrap();
    assert!(
        !result.components.is_empty() || !result.unresolved.is_empty(),
        "{result:?}"
    );
    assert!(result.unresolved.iter().all(|p| p.parameter_box.len() == 8));
}

fn check_section(a: &Surface, b: &Surface, count: usize) {
    for (source, target) in [(a, b), (b, a)] {
        let report = surface_surface(source, target, Options::default()).unwrap();
        assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
        assert_eq!(report.components.len(), count, "{report:?}");
        for component in report.components {
            let SurfaceSurfaceComponent::Curve { first, second, .. } = component else {
                panic!("expected a curve")
            };
            for i in 0..=32 {
                let t = f64::from(i) / 32.;
                let p = first.evaluate(t).unwrap();
                let q = second.evaluate(t).unwrap();
                assert!(
                    p.point
                        .iter()
                        .zip(q.point)
                        .all(|(x, y)| (x - y).abs() < 1e-9)
                );
                for (trace, carrier) in [(&first, source), (&second, target)] {
                    let world = trace.to_curve().unwrap();
                    let [lo, hi] = world.domain();
                    let sample = trace.evaluate(t).unwrap();
                    let own = carrier.evaluate(sample.uv[0], sample.uv[1]).unwrap().point;
                    assert!(
                        sample
                            .point
                            .iter()
                            .zip(own)
                            .all(|(x, y)| (x - y).abs() < 1e-9)
                    );
                    let value = world.evaluate(lo + t * (hi - lo)).unwrap().point;
                    assert!(
                        sample
                            .point
                            .iter()
                            .zip(value)
                            .all(|(x, y)| (x - y).abs() < 1e-9)
                    );
                }
            }
            #[cfg(feature = "codec")]
            for trace in [first, second] {
                use value_codec::Serialize;
                let restored: nurbs_intersect::SurfaceTrace =
                    value_codec::from_value(trace.to_value()).unwrap();
                assert_eq!(
                    trace.evaluate(0.33).unwrap().point,
                    restored.evaluate(0.33).unwrap().point
                );
            }
        }
    }
}

#[test]
fn rational_iso_section_tracks_both_clocks_and_clips_to_a_partial_plane() {
    let mut graph = bicubic(|u, v| [u, v, (v - 1.) * (v - 2.) + u * v / 4.]);
    graph.weights = vec![vec![1., 2., 0.5, 1.]; 4];
    let wide = bicubic(|u, v| [1.5, u, 2. * v - 1.]);
    check_section(&graph, &wide, 1);
    let narrow = bicubic(|u, v| [1.5, 0.5 + u * 0.5, 2. * v - 1.]);
    check_section(&graph, &narrow, 1);
    let result = surface_surface(&graph, &narrow, Options::default()).unwrap();
    let SurfaceSurfaceComponent::Curve { first, .. } = &result.components[0] else {
        panic!("section")
    };
    for (t, v) in [(0., 0.5), (1., 2.)] {
        assert!((first.evaluate(t).unwrap().point[1] - v).abs() < 1e-9);
    }
    let limited = surface_surface(
        &graph,
        &wide,
        Options {
            max_boxes: 1,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(limited.coverage, Coverage::Incomplete);
    assert!(
        limited
            .unresolved
            .iter()
            .all(|e| e.parameter_box.len() == 8)
    );
    assert_eq!(limited.boxes_visited, 1);
}

#[test]
fn tangential_and_crossing_iso_branches_are_not_empty() {
    let plane = bicubic(|u, v| [u, v, 0.]);
    let graph = bicubic(|u, v| [u, v, [-3., 4., -4., 0.][u as usize]]);
    check_section(&graph, &plane, 2);
    let tangent = bicubic(|u, v| [u, v, [1., -1., 0., 4.][u as usize]]);
    let report = surface_surface(&tangent, &plane, Options::default()).unwrap();
    let [SurfaceSurfaceComponent::Curve { first, second, .. }] = report.components.as_slice()
    else {
        panic!("{report:?}")
    };
    for trace in [first, second] {
        assert!(matches!(
            trace.as_ref(),
            nurbs_intersect::SurfaceTrace::Pcurve {
                multiplicity: Some(2),
                ..
            }
        ));
        assert!((trace.evaluate(0.4).unwrap().point[0] - 1.).abs() < 1e-9);
    }
    check_section(&tangent, &plane, 1);
}

#[test]
fn g6_transverse_segments_end_at_the_finite_domains() {
    use nurbs_intersect::nurbs_ss::{G6Component, narrow_transverse_bicubic};
    let a = bicubic(|x, y| [x, y, 0.]);
    let b = bicubic(|y, z| [1.5, 2.5 + y, z - 2.]);
    for (x, y) in [(&a, &b), (&b, &a)] {
        let report = narrow_transverse_bicubic(x, y, Options::default()).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        let [G6Component::Line { start, end }] = &report.components[..] else {
            panic!("{report:?}")
        };
        assert!((start[1].min(end[1]) - 2.5).abs() < 1e-12);
        assert!((start[1].max(end[1]) - 3.).abs() < 1e-12);
        for p in [start, end] {
            assert!((p[0] - 1.5).abs() < 1e-12 && p[2].abs() < 1e-12);
        }
        let limited = narrow_transverse_bicubic(
            x,
            y,
            Options {
                max_boxes: 1,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(limited.coverage, Coverage::Incomplete);
        assert!(limited.components.is_empty());
        assert_eq!(limited.unresolved[0].parameter_box.len(), 8);
    }
}

#[test]
fn small_nonzero_plane_angle_is_not_a_coincident_region() {
    let a = bicubic(|x, y| [x, y, 0.]);
    let epsilon = 2f64.powi(-46);
    let b = bicubic(|x, y| [x, y, epsilon * (x - 1.)]);
    for (first, second) in [(&a, &b), (&b, &a)] {
        let r = surface_surface(first, second, Options::default()).unwrap();
        assert_eq!(r.coverage, Coverage::Complete);
        let [SurfaceSurfaceComponent::Curve { first, second, .. }] = &r.components[..] else {
            panic!("{r:?}")
        };
        for t in [0., 0.5, 1.] {
            let p = first.evaluate(t).unwrap();
            let q = second.evaluate(t).unwrap();
            assert!((p.point[0] - 1.).abs() < 1e-12);
            assert!((q.point[0] - 1.).abs() < 1e-12);
        }
    }
}

#[test]
fn separated_parallel_slanted_planes_with_overlapping_hulls_are_empty() {
    let a = bicubic(|x, y| [x, y, x]);
    let b = bicubic(|x, y| [x, y, x + 2f64.powi(-40)]);
    let result = surface_surface(&a, &b, Options::default()).unwrap();
    assert_eq!(result.coverage, Coverage::Complete);
    assert!(result.components.is_empty());
}

#[test]
fn affine_span_detection_accounts_for_nonuniform_knots_and_the_mixed_term() {
    use nurbs_core::surface_injectivity::ExactAffineChart;
    let mut s = bicubic(|x, y| [x, y, 0.]);
    s.degree_u = 2;
    s.knots_u = vec![-4., -4., -4., -2., 4., 4., 4.];
    for (row, x) in s.control_points.iter_mut().zip([0., 1., 5., 8.]) {
        for p in row {
            p[0] = x;
        }
    }
    assert!(ExactAffineChart::new(&s).is_some());
    let b = bicubic(|y, z| [3., y, z - 1.]);
    let r = surface_surface(&s, &b, Options::default()).unwrap();
    assert_eq!(r.coverage, Coverage::Complete);
    let [SurfaceSurfaceComponent::Curve { first, .. }] = &r.components[..] else {
        panic!("{r:?}")
    };
    assert!((first.evaluate(0.5).unwrap().uv[0] + 1.).abs() < 1e-14);
    s.control_points[2][2][2] = f64::from_bits(1);
    assert!(ExactAffineChart::new(&s).is_none());
}

#[test]
fn one_third_tangent_to_the_finite_plane_is_an_isolated_point_not_a_miss() {
    // The retained section in the vertical plane is z=-(3t-1)^2.
    let graph = bicubic(|x, y| [x, y, [-1., 1., 0., -4.][y as usize]]);
    let vertical = bicubic(|u, v| [1.5, u, v]);
    for (a, b) in [(&graph, &vertical), (&vertical, &graph)] {
        let result = surface_surface(a, b, Options::default()).unwrap();
        assert_eq!(result.coverage, Coverage::NumericallyResolved, "{result:?}");
        let [
            SurfaceSurfaceComponent::Point {
                first,
                second,
                residual,
            },
        ] = &result.components[..]
        else {
            panic!("{result:?}")
        };
        assert!(*residual <= 1e-9);
        for p in [first, second] {
            assert!(
                (p.point[1] - 1.).abs() < 1e-9 && p.point[2].abs() < 1e-9,
                "{p:?}"
            );
        }
    }
}

#[test]
fn a_thin_finite_plane_retains_both_disconnected_arcs_and_their_parameter_order() {
    // z=3(2t-1)^2, clip to 3/4 <= z <= 3/2.
    let graph = bicubic(|x, y| [x, y, [3., -1., -1., 3.][y as usize]]);
    let vertical = bicubic(|u, v| [1.5, u, 0.75 + v / 4.]);
    let result = surface_surface(&graph, &vertical, Options::default()).unwrap();
    assert_eq!(result.coverage, Coverage::NumericallyResolved, "{result:?}");
    assert_eq!(result.components.len(), 2);
    for (i, segment) in result.components.iter().enumerate() {
        let SurfaceSurfaceComponent::Curve { first, second, .. } = segment else {
            panic!("{segment:?}")
        };
        let previous = first.evaluate(0.).unwrap();
        let next = first.evaluate(1.).unwrap();
        assert!(previous.point[1] < next.point[1]);
        assert!(
            (if i == 0 {
                next.point[1] - 0.75
            } else {
                previous.point[1] - 2.25
            })
            .abs()
                < 1e-9
        );
        for j in 0..=64 {
            let t = f64::from(j) / 64.;
            let a = first.evaluate(t).unwrap();
            let b = second.evaluate(t).unwrap();
            assert!((0.75 - 1e-9..=1.5 + 1e-9).contains(&a.point[2]));
            for k in 0..3 {
                assert!((a.point[k] - b.point[k]).abs() < 1e-9);
            }
        }
    }
}

#[test]
fn coplanar_curves_can_hit_a_corner_or_an_edge_at_a_non_dyadic_parameter() {
    use nurbs_intersect::{CurveSurfaceComponent, curve_surface};
    let plane = bicubic(|x, y| [x, y, 0.]);
    let diagonal = Curve::from_polyline(vec![vec![-1., 1., 0.], vec![2., -2., 0.]]).unwrap();
    let mut tangent = polynomial(&[0., 0., 0.]);
    for (p, y) in tangent.control_points.iter_mut().zip([-1., 2., -4.]) {
        p[1] = y;
    }
    for (c, expected) in [(diagonal, [0., 0.]), (tangent, [2. / 9., 0.])] {
        let result = curve_surface(&c, &plane, Options::default()).unwrap();
        assert_eq!(result.coverage, Coverage::NumericallyResolved, "{result:?}");
        let [
            CurveSurfaceComponent::Point {
                curve,
                uv,
                surface_residual,
                ..
            },
        ] = &result.components[..]
        else {
            panic!("{result:?}")
        };
        assert_eq!(curve.contact, Contact::Boundary);
        assert!((curve.parameter - 1. / 3.).abs() < 1e-10);
        assert!(*surface_residual < 1e-9);
        for d in 0..2 {
            assert!((uv[d] - expected[d]).abs() < 1e-9);
        }
    }
}
