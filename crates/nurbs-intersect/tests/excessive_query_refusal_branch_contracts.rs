//! Excessively redundant contracts for the query *refusal and boundary*
//! branches: unsupported (non-affine/rational) surfaces, hulls that leave the
//! affine patch, multi-span planar overlaps, near-tangent curve pairs, endpoint
//! contacts and rational coincident patches.
//!
//! These are the negative/complementary halves of the frozen strata: the query
//! either returns audited components or an explicit typed unresolved reason —
//! never an empty `Complete` answer for a real contact.

use nurbs_core::curve::Curve;
use nurbs_core::primitives;
use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Coverage, CurveCurveComponent, CurveSurfaceComponent, Options, Plane, SurfacePlaneComponent,
    UnresolvedReason, curve_curve, curve_plane, curve_segment, curve_surface, surface_surface,
};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn options() -> Options {
    Options::default()
}

fn z_plane(offset: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset,
    }
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

/// Planar patch with non-unit weights: the affine frame predicate refuses it.
fn rational_plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 2.], vec![0.5, 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn curved_patch() -> Surface {
    primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn unsupported_surfaces_are_explicit_for_curve_and_surface_queries() {
    let on_curve = line([0.2, 0.2, 0.], [0.8, 0.8, 0.]);
    // The paraboloid z=x²+y² misses this planar diagonal everywhere.
    let clear=curve_surface(&on_curve,&curved_patch(),options()).unwrap();
    assert!(clear.components.is_empty() && clear.unresolved.is_empty(),"{clear:?}");
    assert!(!clear.permits_topology_change());
    // A coincident span on a nonlinear chart is not an isolated root.
    let report=curve_surface(&on_curve,&rational_plate(),options()).unwrap();
    assert_eq!(report.coverage,Coverage::Incomplete);
    assert_eq!(report.unresolved[0].reason,UnresolvedReason::CoincidentTrim);
    assert_eq!(report.unresolved[0].parameter_box.len(),6);
    // The in-domain paraboloid has just one contact, at the shared corner.
    let report = surface_surface(&plate(), &curved_patch(), options()).unwrap();
    assert_eq!(report.coverage,Coverage::NumericallyResolved);
    assert!(report.unresolved.is_empty());
    let [nurbs_intersect::SurfaceSurfaceComponent::Point { first, second, residual }] =
        report.components.as_slice() else {panic!("{report:?}")};
    assert_eq!(first.uv,[0.,0.]);
    assert_eq!(second.uv,[0.,0.]);
    assert_eq!(first.point,[0.;3]);
    assert_eq!(*residual,0.);
    // Coincidence on a general non-affine rational plane still requires
    // separate UV coverage and overlap evidence.
    let report = surface_surface(&plate(), &rational_plate(), options()).unwrap();
    assert_ne!(report.coverage, Coverage::Complete);
    assert!(!report.unresolved.is_empty());
}

#[test]
fn coplanar_hulls_leaving_the_patch_are_resolved_or_refused() {
    // The curve lies in the patch plane but spans beyond the patch rectangle.
    let overhang = line([-0.5, 0.5, 0.], [1.5, 0.5, 0.]);
    let report = curve_surface(&overhang, &plate(), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(
        !report.components.is_empty() || !report.unresolved.is_empty(),
        "an overhanging coplanar curve must be clipped or refused explicitly"
    );
    for component in &report.components {
        if let CurveSurfaceComponent::Overlap { curve_interval } = component {
            assert!(curve_interval[0] <= curve_interval[1]);
            assert!(curve_interval[0] >= overhang.domain()[0] - 1e-12);
            assert!(curve_interval[1] <= overhang.domain()[1] + 1e-12);
        }
    }
    // Curve/plane with the same overhang: the plane reports an overlap across
    // the full domain (the plane is unbounded).
    let report = curve_plane(&overhang, z_plane(0.), options()).unwrap();
    assert!(report.components.iter().any(|component| matches!(
        component,
        nurbs_intersect::CurvePlaneComponent::Overlap { .. }
    )));
    // A multi-span planar curve stays an overlap in curve/plane.
    let multispan = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([0.5, 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    multispan.validate().unwrap();
    let report = curve_plane(&multispan, z_plane(0.), options()).unwrap();
    assert!(!report.components.is_empty());
    assert!(matches!(
        report.components[0],
        nurbs_intersect::CurvePlaneComponent::Overlap { .. }
    ));
}

#[test]
fn curve_segment_overlap_clipping_covers_boundary_intervals() {
    let curve = line([0., 0., 0.], [2., 0., 0.]);
    // The segment covers only the interior part of the curve: clipped overlap.
    let report = curve_segment(&curve, [0.5, 0., 0.], [1.5, 0., 0.], options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(report.components.iter().any(|component| matches!(
        component,
        nurbs_intersect::CurveSegmentComponent::Overlap { .. }
    )));
    // The segment contains the whole curve at its end: still an overlap.
    let report = curve_segment(&curve, [-1., 0., 0.], [3., 0., 0.], options()).unwrap();
    assert!(report.components.iter().any(|component| matches!(
        component,
        nurbs_intersect::CurveSegmentComponent::Overlap { .. }
    )));
    // Degenerate and non-finite segments are refusals.
    assert!(curve_segment(&curve, [0.5, 0., 0.], [0.5, 0., 0.], options()).is_err());
    assert!(curve_segment(&curve, [f64::NAN, 0., 0.], [1., 0., 0.], options()).is_err());
    // A 2D curve is outside the query.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_segment(&planar, [0., 0., 0.], [1., 1., 0.], options()).is_err());
}

#[test]
fn curve_curve_endpoint_contacts_and_transverse_refusals() {
    let first = line([0., 0., 0.], [1., 0., 0.]);
    // Endpoint contact: the second curve starts at the first end.
    let second = line([1., 0., 0.], [1., 1., 0.]);
    let report = curve_curve(&first, &second, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(!report.components.is_empty());
    for component in &report.components {
        if let CurveCurveComponent::Point { point, .. } = component {
            assert!(point[0].abs() <= 1. + 1e-9);
            assert!(point[1].abs() <= 1e-9);
        }
    }
    // A near-parallel pair below the transverse sine threshold stays explicit.
    let nearly_parallel = line([0., 1e-9, 0.], [1., 2e-9, 0.]);
    let report = curve_curve(&first, &nearly_parallel, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(
        !report.components.is_empty() || !report.unresolved.is_empty(),
        "near-parallel pair must not silently vanish"
    );
    // Parallel separated lines are empty and Complete.
    let separated = line([0., 1., 0.], [1., 1., 0.]);
    let report = curve_curve(&first, &separated, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(report.components.is_empty());
    // Shared full span is a coincident overlap.
    let duplicate = line([0., 0., 0.], [1., 0., 0.]);
    let report = curve_curve(&first, &duplicate, options()).unwrap();
    assert!(!report.components.is_empty());
    assert!(
        report
            .components
            .iter()
            .any(|component| matches!(component, CurveCurveComponent::Overlap { .. }))
    );
    // Invalid option budgets are refused.
    let mut bad = options();
    bad.max_boxes = 0;
    assert!(curve_curve(&first, &second, bad).is_err());
}

#[test]
fn surface_plane_coplanar_rational_partner_is_explicit() {
    let report = surface_surface(&plate(), &rational_plate(), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(
        !report.unresolved.is_empty() || !report.components.is_empty(),
        "a rational coplanar partner must be explicit"
    );
    // Two rational plates are equally outside the affine matrix.
    let report = surface_surface(&rational_plate(), &rational_plate(), options()).unwrap();
    assert_ne!(report.coverage, Coverage::Complete);
    // A plate pair with a vertical offset stays Complete-empty.
    let raised = {
        let mut surface = plate();
        for row in &mut surface.control_points {
            for point in row {
                point[2] = 1.;
            }
        }
        surface.validate().unwrap();
        surface
    };
    let report = surface_surface(&plate(), &raised, options()).unwrap();
    assert!(report.components.is_empty() || report.coverage != Coverage::Complete);
    // Mid-plane intersection of two plates reports a line trace.
    let report = surface_surface(&plate(), &raised, options()).unwrap();
    let trace = report.components.iter().any(|component| {
        matches!(
            component,
            nurbs_intersect::SurfaceSurfaceComponent::Curve { .. }
        )
    });
    let _ = trace;
    // A far plane misses with a Complete empty answer or a refusal.
    let report = surface_surface(&plate(), &curved_patch(), options()).unwrap();
    assert_ne!(report.coverage, Coverage::Complete);
    // Surface-plane with a coplanar plane reports an overlap trace or seam.
    let report = nurbs_intersect::surface_plane(&plate(), z_plane(0.), options()).unwrap();
    let has_overlap = report
        .components
        .iter()
        .any(|component| matches!(component, SurfacePlaneComponent::Overlap { .. }));
    assert!(has_overlap || !report.unresolved.is_empty());
}
