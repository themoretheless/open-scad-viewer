use nurbs_core::{curve::Curve, surface::Surface};
use nurbs_intersect::{
    Contact, Coverage, CurveSurfaceComponent, Options, UnresolvedReason, curve_surface,
};

fn patch() -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![-2., -2., -2., 3., 3., 3.],
        knots_v: vec![5., 5., 5., 9., 9., 9.],
        control_points: (0..=2)
            .map(|i| {
                (0..=2)
                    .map(|j| {
                        let (x, y) = (i as f64 * 0.5, j as f64 * 0.5);
                        vec![x, y, (if i == 1 { -1. } else { 1. }) + x * y]
                    })
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![10., 10., 17., 17.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    }
}

#[test]
fn two_crossings_report_natural_knot_coordinates_and_opposite_orientations() {
    let curve = line([0., 0.5, 0.25], [1., 0.5, 0.75]);
    let s = patch();
    let report = curve_surface(&curve, &s, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
    assert_eq!(report.components.len(), 2);
    assert!(!report.permits_topology_change());
    for (event, x) in report.components.iter().zip([0.25, 0.75]) {
        let CurveSurfaceComponent::Point {
            curve: p,
            uv,
            surface_residual,
            enclosure: Some(bounds),
        } = event
        else {
            panic!()
        };
        let t = 10. + 7. * x;
        assert!(
            p.parameter_interval[0] <= t && t <= p.parameter_interval[1],
            "{p:?}"
        );
        assert!(p.parameter_interval[1] - p.parameter_interval[0] <= 1e-10);
        assert_eq!(p.contact, Contact::Transverse);
        assert_eq!(bounds.crossing_sign, Some(if x < 0.5 { 1 } else { -1 }));
        for (axis, expected) in [-2. + 5. * x, 7.].into_iter().enumerate() {
            assert!(bounds.uv_box[2 * axis] <= expected && expected <= bounds.uv_box[2 * axis + 1]);
        }
        assert!((uv[0] - (-2. + 5. * x)).abs() < 1e-10 && (uv[1] - 7.).abs() < 1e-10);
        assert!(*surface_residual <= 1e-9);
    }
}

#[test]
fn coupled_rational_biquadratic_source_has_an_interior_root_in_the_original_box() {
    let mut s = patch();
    s.weights = vec![vec![1., 0.625, 2.], vec![1.5, 1., 0.75], vec![2., 1.25, 1.]];
    s.control_points[1][2][0] += 0.0625;
    let [u, v] = [-0.125, 7.25];
    let point = s.evaluate(u, v).unwrap().point;
    let [x, y, z] = point;
    let mut c = line([x, y, z - 1.], [x, y, z + 1.]);
    c.weights = vec![1., 2.];
    let report = curve_surface(&c, &s, Options::default()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
    assert_eq!(report.components.len(), 1);
    let CurveSurfaceComponent::Point {
        curve,
        uv,
        surface_residual,
        ..
    } = &report.components[0]
    else {
        panic!()
    };
    assert!((curve.parameter - (10. + 7. / 3.)).abs() < 1e-10);
    assert!((uv[0] - u).abs() < 1e-10 && (uv[1] - v).abs() < 1e-10);
    assert!(*surface_residual <= 1e-9);
}

#[test]
fn depth_cell_and_accuracy_limits_never_hide_the_missing_part_of_a_root_search() {
    let mut target = patch();
    target.weights[1][1] = 1.25;
    let source = line([0., 0.5, 0.25], [1., 0.5, 0.75]);
    for options in [
        Options {
            max_boxes: 1,
            ..Options::default()
        },
        Options {
            max_depth: 1,
            ..Options::default()
        },
        Options {
            parameter_tolerance: 1e-30,
            ..Options::default()
        },
    ] {
        let report = curve_surface(&source, &target, options).unwrap();
        assert_eq!(report.coverage, Coverage::Incomplete, "{report:?}");
        assert!(!report.unresolved.is_empty());
        assert!(report.boxes_visited <= options.max_boxes);
        assert!(report.unresolved.iter().all(|b| b.parameter_box.len() == 6));
        if options.max_boxes == 1 {
            assert!(
                report
                    .unresolved
                    .iter()
                    .all(|b| b.reason == UnresolvedReason::BudgetExceeded)
            );
        }
    }
}

#[test]
fn singular_and_boundary_contacts_are_recovered_by_full_original_quadric_proofs() {
    let s = patch();
    for (c, expected, location) in [
        (
            line([0., 0.5, 0.], [1., 0.5, 0.5]),
            Contact::Tangent { multiplicity: 2 },
            [0.5, 7.],
        ),
        (
            line([0., 0., -1.], [0., 0., 2.]),
            Contact::Boundary,
            [-2., 5.],
        ),
    ] {
        let r = curve_surface(&c, &s, Options::default()).unwrap();
        assert_eq!(r.coverage, Coverage::NumericallyResolved, "{r:?}");
        assert!(!r.permits_topology_change());
        let [
            CurveSurfaceComponent::Point {
                curve,
                uv,
                enclosure: Some(bounds),
                ..
            },
        ] = &r.components[..]
        else {
            panic!("{r:?}")
        };
        assert_eq!(curve.contact, expected);
        assert_eq!(bounds.crossing_sign, None);
        for i in 0..2 {
            assert!((uv[i] - location[i]).abs() < 1e-10);
        }
    }
}

#[test]
fn a_single_ulp_off_the_candidate_graph_never_inherits_the_exact_tangent() {
    let mut s = patch();
    s.control_points[1][1][2] = s.control_points[1][1][2].next_up();
    let c = line([0., 0.5, 0.], [1., 0.5, 0.5]);
    let r = curve_surface(&c, &s, Options::default()).unwrap();
    assert!(!r.components.iter().any(|event| matches!(
        event,
        CurveSurfaceComponent::Point {
            curve: nurbs_intersect::CurvePoint {
                contact: Contact::Tangent { .. },
                ..
            },
            ..
        }
    )));
    assert!(r.boxes_visited <= Options::default().max_boxes);
}

#[test]
fn a_disjoint_curved_pair_can_be_excluded_without_roundoff_sensitive_point_tests() {
    let report = curve_surface(
        &line([0., 0.5, -2.], [1., 0.5, -1.5]),
        &patch(),
        Options::default(),
    )
    .unwrap();
    assert!(report.components.is_empty());
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert!(report.bernstein_excluded > 0);
}

#[test]
fn a_patch_side_is_reported_as_coincident_without_a_root_search() {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let ring = |z: f64, r: f64| vec![vec![r, 0., z], vec![r, r, z], vec![0., r, z]];
    let (low, high) = (ring(0., 1.), ring(4., 2.));
    let cone = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..3).map(|i| vec![low[i].clone(), high[i].clone()]).collect(),
        weights: vec![vec![1., 1.], vec![w, w], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    let arc = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: high.clone(),
        weights: vec![1., w, 1.],
        periodic: false,
    };
    let mut back = arc.clone();
    back.control_points.reverse();
    let ruling = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![low[2].clone(), high[2].clone()],
        weights: vec![1., 1.],
        periodic: false,
    };
    for side in [&arc, &back, &ruling] {
        let report = curve_surface(side, &cone, Options::default()).unwrap();
        assert_eq!(report.boxes_visited, 1);
        assert!(report.components.is_empty());
        assert_eq!(report.coverage, Coverage::Incomplete);
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(report.unresolved[0].reason, UnresolvedReason::CoincidentTrim);
    }
    // One changed pole or weight is an ordinary curve again.
    let mut bulged = arc.clone();
    bulged.weights[1] = 0.8;
    let mut moved = arc;
    moved.control_points[1][2] = 4.5;
    for other in [&bulged, &moved] {
        let report = curve_surface(other, &cone, Options::default()).unwrap();
        assert!(
            report
                .unresolved
                .iter()
                .all(|region| region.reason != UnresolvedReason::CoincidentTrim),
            "{report:?}"
        );
    }
}
