//! Excessively redundant contracts for the `surface_plane` section module:
//! affine patches, the transposed linear-U path, rational ruled patches linear
//! in V, boundary/tangent point contacts, general non-affine patches with
//! explicit unresolved regions, and the raw transpose/trace helpers.

use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Coverage, Options, Plane, SurfacePlaneComponent, SurfaceTrace, surface_domain, surface_plane,
    surface_surface, swap_trace, transpose_surface,
};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plane(z: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset: z,
    }
}

fn options() -> Options {
    Options::default()
}

/// Affine XY plate at height `z`.
fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., z]), p([0., 1., z])],
            vec![p([1., 0., z]), p([1., 1., z])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

/// Linear in U, quadratic in V: exercises the transposed section path and a
/// non-affine (curved in V) height law.
fn transposed_patch() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 2,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0.5, 1.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 0.5, 1.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1., 1.], vec![1., 1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

/// Rational ruled patch: quadratic directrix in U, linear in V.
fn ruled_patch() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0., 2.])],
            vec![p([1., 0.5, 1.]), p([1., 0.5, 3.])],
            vec![p([2., 0., 0.]), p([2., 0., 2.])],
        ],
        weights: vec![vec![1., 1.], vec![0.6, 0.6], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn transposed_linear_u_patches_section_on_the_swapped_domains() {
    let patch = transposed_patch();
    let report = surface_plane(&patch, plane(0.5), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(
        !report.components.is_empty() || !report.unresolved.is_empty(),
        "a cut through the middle must retain a trace or a refusal"
    );
    for component in &report.components {
        match component {
            SurfacePlaneComponent::Curve {
                trace,
                parameter_box,
                samples,
                max_sample_residual,
            } => {
                assert!(*max_sample_residual <= 1e-7);
                assert_eq!(parameter_box.len(), 4);
                assert!(!samples.is_empty());
                // The trace must stay on the requested plane.
                let curve = trace.to_curve().unwrap();
                curve.validate().unwrap();
                for step in 0..=8 {
                    let point = curve.evaluate(step as f64 / 8.).unwrap().point;
                    assert!((point[2] - 0.5).abs() <= 1e-7);
                }
            }
            SurfacePlaneComponent::Point(point) => {
                assert!((point.point[2] - 0.5).abs() <= 1e-7);
            }
            SurfacePlaneComponent::Overlap { parameter_box, .. } => {
                assert_eq!(parameter_box.len(), 4);
            }
        }
    }
    for pending in &report.unresolved {
        assert_eq!(pending.parameter_box.len(), 4);
    }
}

#[test]
fn rational_ruled_patches_linear_in_v_retain_procedural_traces() {
    let patch = ruled_patch();
    let report = surface_plane(&patch, plane(1.), options()).unwrap();
    assert!(
        !report.components.is_empty(),
        "the cut must cross the ruled patch"
    );
    for component in &report.components {
        if let SurfacePlaneComponent::Curve {
            trace,
            parameter_box,
            max_sample_residual,
            ..
        } = component
        {
            assert!(*max_sample_residual <= 1e-7);
            assert_eq!(parameter_box.len(), 4);
            let segments = trace.to_curve_segments().unwrap();
            assert!(!segments.is_empty());
            for segment in segments {
                segment.validate().unwrap();
            }
            let curve = trace.to_curve().unwrap();
            let [a, b] = curve.domain();
            for step in 0..=4 {
                let parameter = a + (b - a) * step as f64 / 4.;
                let point = curve.evaluate(parameter).unwrap().point;
                assert!((point[2] - 1.).abs() <= 1e-7);
            }
        }
    }
}

#[test]
fn corner_contact_is_a_retained_point_component() {
    // The plate z = 0 over the unit square meets x + y = 2 only at (1, 1, 0).
    let plate = plate(0.);
    let plane = Plane {
        normal: [1., 1., 0.],
        offset: 2.,
    };
    let report = surface_plane(&plate, plane, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(!report.components.is_empty());
    let mut saw_point = false;
    for component in &report.components {
        if let SurfacePlaneComponent::Point(point) = component {
            saw_point = true;
            assert!((point.point[0] - 1.).abs() <= 1e-7);
            assert!((point.point[1] - 1.).abs() <= 1e-7);
            assert!(point.plane_residual <= 1e-7);
        }
    }
    assert!(saw_point, "a corner contact must be a point component");
}

#[test]
fn general_nonaffine_patches_keep_explicit_unresolved_regions() {
    // z = x^2 + y^2 is not affine; the section module must either exclude the
    // region with Bernstein bounds or retain an explicit unresolved box.
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0.5, 0.25]), p([0., 1., 1.])],
            vec![p([0.5, 0., 0.25]), p([0.5, 0.5, 0.5]), p([0.5, 1., 1.25])],
            vec![p([1., 0., 1.]), p([1., 0.5, 1.25]), p([1., 1., 2.])],
        ],
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    let report = surface_plane(&surface, plane(0.5), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(
        !report.components.is_empty() || !report.unresolved.is_empty(),
        "general patch section must be explicit"
    );
    for pending in &report.unresolved {
        assert_eq!(pending.parameter_box.len(), 4);
        assert!(!pending.parameter_box.iter().any(|value| !value.is_finite()));
    }
    // A far plane misses the patch with a Complete empty or a refusal.
    let far = surface_plane(&surface, plane(10.), options()).unwrap();
    assert!(
        far.components.is_empty()
            || far.coverage != Coverage::Complete
            || matches!(
                far.components.first(),
                Some(SurfacePlaneComponent::Point(_))
            )
    );
}

#[test]
fn transpose_and_trace_helpers_are_exact_involutions() {
    let patch = ruled_patch();
    let domain = surface_domain(&patch);
    assert_eq!(domain[0], 0.);
    assert_eq!(domain[1], 1.);
    let transposed = transpose_surface(&patch);
    transposed.validate().unwrap();
    assert_eq!(transposed.degree_u, patch.degree_v);
    assert_eq!(transposed.degree_v, patch.degree_u);
    assert_eq!(transposed.knots_u, patch.knots_v);
    assert_eq!(transposed.knots_v, patch.knots_u);
    let back = transpose_surface(&transposed);
    assert_eq!(back.control_points, patch.control_points);
    assert_eq!(back.weights, patch.weights);
    // Trace swapping transposes the surface and swaps the UV coordinates.
    let trace = SurfaceTrace::Line {
        surface: patch.clone(),
        plane: plane(1.),
        start: [0.25, 0.5],
        end: [0.75, 0.5],
    };
    let swapped = swap_trace(trace);
    match swapped {
        SurfaceTrace::Line {
            surface,
            start,
            end,
            ..
        } => {
            assert_eq!(surface.degree_u, patch.degree_v);
            assert_eq!(start, [0.5, 0.25]);
            assert_eq!(end, [0.5, 0.75]);
        }
        _ => panic!("line trace must swap to a line trace"),
    }
    // Ruled and RuledU traces swap into each other.
    let ruled = SurfaceTrace::Ruled {
        surface: patch.clone(),
        plane: plane(1.),
        u_interval: [0.2, 0.8],
    };
    match swap_trace(ruled) {
        SurfaceTrace::RuledU { v_interval, .. } => assert_eq!(v_interval, [0.2, 0.8]),
        _ => panic!("ruled trace must swap to a ruled-u trace"),
    }
    let ruled_u = SurfaceTrace::RuledU {
        surface: patch,
        plane: plane(1.),
        v_interval: [0.1, 0.9],
    };
    match swap_trace(ruled_u) {
        SurfaceTrace::Ruled { u_interval, .. } => assert_eq!(u_interval, [0.1, 0.9]),
        _ => panic!("ruled-u trace must swap to a ruled trace"),
    }
}

#[test]
fn surface_section_reports_stay_within_the_uncertified_contract() {
    let first = plate(0.);
    let second = plate(1.);
    // Coplanar overlap and a separated pair.
    let report = surface_surface(&first, &first, options()).unwrap();
    assert!(!report.permits_topology_change());
    let report = surface_surface(&first, &second, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(report.components.is_empty() || report.coverage != Coverage::Complete);
    // Vertical plate crossing the horizontal one.
    let vertical = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0.5, 0., 0.]), p([0.5, 0., 1.])],
            vec![p([0.5, 1., 0.]), p([0.5, 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    vertical.validate().unwrap();
    let report = surface_surface(&first, &vertical, options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(!report.components.is_empty());
    // Invalid option budgets are refused.
    let mut bad = options();
    bad.max_depth = 0;
    assert!(surface_plane(&first, plane(0.), bad).is_err());
    let mut bad = options();
    bad.max_boxes = 0;
    assert!(surface_surface(&first, &vertical, bad).is_err());
}
