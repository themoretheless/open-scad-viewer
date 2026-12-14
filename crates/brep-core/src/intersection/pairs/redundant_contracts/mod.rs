//! Redundant analytic-pair contracts: every reported component is re-checked
//! against both implicit surface equations, not only against the report's own
//! residual field. The same query is repeated through operand order, patch
//! clipping, tangency, miss and unsupported-input paths.
//!
//! The original four plane/sphere and plane/cylinder contracts are extended
//! here to plane/cone, plane/torus, sphere/cylinder, sphere/sphere,
//! cylinder/cylinder, cone/cone, torus/torus and sphere/torus. For every
//! resolved component the 3D curve is sampled at 33 parameters and each
//! sample is re-evaluated on both operands' implicit equations with local
//! residual code (own vector algebra, not the pair module's), so a component
//! cannot pass by trusting `max_sample_residual`.

use super::*;
use crate::intersection::pairs::plane_cylinder::PlaneCylinderComponent;
use crate::intersection::pairs::plane_sphere::PlaneSphereComponent;
use crate::intersection::pairs::plane_sphere::plane_patch;
use crate::intersection::pairs::{
    ConeConeComponent, CylinderCylinderComponent, PlaneConeComponent, PlaneTorusComponent,
    SphereCylinderComponent, SphereSphereComponent, SphereTorusComponent, TorusTorusComponent,
};

fn plane_residual(point: [f64; 3], origin: [f64; 3], normal: [f64; 3]) -> f64 {
    (normal[0] * (point[0] - origin[0])
        + normal[1] * (point[1] - origin[1])
        + normal[2] * (point[2] - origin[2]))
        .abs()
}

fn sphere_residual(point: [f64; 3], radius: f64) -> f64 {
    (point[0] * point[0] + point[1] * point[1] + point[2] * point[2]).sqrt() - radius
}

fn cylinder_side_residual(point: [f64; 3], radius: f64) -> f64 {
    (point[0] * point[0] + point[1] * point[1]).sqrt() - radius
}

fn curve_samples(curve: &Curve, count: usize) -> Vec<[f64; 3]> {
    let [start, end] = curve.domain();
    (0..count)
        .map(|index| {
            let t = start + (end - start) * index as f64 / (count - 1) as f64;
            let point = curve.evaluate(t).unwrap().point;
            [point[0], point[1], point[2]]
        })
        .collect()
}

/// Structural tolerance for the independent closed-form oracles (expected
/// radii, centers and heights). The pair modules certify those exact rational
/// quantities to binary64 rounding; their own unit tests assert them at 1e-12.
const EXACT_TOLERANCE: f64 = 1e-12;

/// Independent implicit-residual tolerance for sampled component points.
/// Exact rational arcs evaluate on-surface to O(1e-15) relative in binary64;
/// re-evaluating the quartic torus equation adds O(1e-13). Allowing 1e-9
/// keeps several orders of margin for those exact curves while still
/// rejecting a guessed or approximately fitted curve, whose implicit
/// residual is many orders larger than this absolute length.
const IMPLICIT_TOLERANCE: f64 = 1e-9;

/// Number of curve samples used by the independent implicit re-checks.
const SAMPLES: usize = 33;

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale3(vector: [f64; 3], factor: f64) -> [f64; 3] {
    vector.map(|coordinate| coordinate * factor)
}

fn length3(vector: [f64; 3]) -> f64 {
    vector[0].hypot(vector[1]).hypot(vector[2])
}

/// Axial coordinate of `point` for a solid whose axis passes through `origin`
/// with unit direction `axis`.
fn axial3(point: [f64; 3], origin: [f64; 3], axis: [f64; 3]) -> f64 {
    dot3(sub3(point, origin), axis)
}

/// Independent sphere equation: | |p - center| - radius |.
fn sphere_center_residual(point: [f64; 3], center: [f64; 3], radius: f64) -> f64 {
    (length3(sub3(point, center)) - radius).abs()
}

/// Independent cylinder side equation (no caps): | |perp(p - center)| - radius |.
fn cylinder_axis_side_residual(
    point: [f64; 3],
    center: [f64; 3],
    axis: [f64; 3],
    radius: f64,
) -> f64 {
    let rel = sub3(point, center);
    let axial = dot3(rel, axis);
    (length3(sub3(rel, scale3(axis, axial))) - radius).abs()
}

/// Independent cone side profile: | |perp(p - bottom)| - (r_bottom + slope t) |
/// with t the axial coordinate measured from the bottom ring plane.
fn cone_side_residual(
    point: [f64; 3],
    bottom: [f64; 3],
    axis: [f64; 3],
    r_bottom: f64,
    slope: f64,
) -> f64 {
    let rel = sub3(point, bottom);
    let axial = dot3(rel, axis);
    (length3(sub3(rel, scale3(axis, axial))) - (r_bottom + slope * axial)).abs()
}

/// Independent torus implicit equation, scaled to a length:
/// |(|p - c|^2 + R^2 - r^2)^2 - 4 R^2 rho^2| / (4 (R + r)^3).
fn torus_implicit_residual(
    point: [f64; 3],
    center: [f64; 3],
    axis: [f64; 3],
    major: f64,
    minor: f64,
) -> f64 {
    let rel = sub3(point, center);
    let axial = dot3(rel, axis);
    let perp = sub3(rel, scale3(axis, axial));
    let rho2 = dot3(perp, perp);
    let total = dot3(rel, rel);
    let base = total + major * major - minor * minor;
    let quartic = base * base - 4. * major * major * rho2;
    quartic.abs() / (4. * (major + minor).powi(3))
}

/// Exact rigid translation of a retained model, used to build the canonical
/// off-origin configurations.
fn translated(model: &crate::Model, offset: [f64; 3]) -> crate::Model {
    crate::transform::affine(
        model,
        [
            [1., 0., 0., offset[0]],
            [0., 1., 0., offset[1]],
            [0., 0., 1., offset[2]],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

/// Samples the exact component curve over its knot domain and asserts a
/// caller-supplied independent implicit residual on every sample.
fn assert_curve_implicit(curve: &Curve, tolerance: f64, residual: impl Fn([f64; 3]) -> f64) {
    for point in curve_samples(curve, SAMPLES) {
        let value = residual(point);
        assert!(
            value <= tolerance,
            "implicit residual {value} > {tolerance} at {point:?}"
        );
    }
}

/// A resolved report: no unresolved regions, the expected component count, a
/// numerically resolved coverage and no topology-change authorization.
fn assert_resolved<T: std::fmt::Debug>(report: &Report<T>, expected_components: usize) {
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.components.len(), expected_components, "{report:?}");
    assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
    assert!(!report.permits_topology_change(), "{report:?}");
}

/// A typed unresolved region: no guessed components, incomplete coverage, the
/// exact reason and the full parameter box.
fn assert_typed_unresolved<T: std::fmt::Debug>(report: &Report<T>, reason: UnresolvedReason) {
    assert!(report.components.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::Incomplete, "{report:?}");
    assert_eq!(report.unresolved.len(), 1, "{report:?}");
    assert_eq!(report.unresolved[0].reason, reason, "{report:?}");
    assert_eq!(
        report.unresolved[0].parameter_box,
        vec![0., 1., 0., 1., 0., 1., 0., 1.],
        "{report:?}"
    );
    assert!(!report.permits_topology_change(), "{report:?}");
}

/// A provable miss: empty report with numerically resolved coverage and no
/// unresolved region.
fn assert_empty_resolved<T: std::fmt::Debug>(report: &Report<T>) {
    assert!(report.components.is_empty(), "{report:?}");
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.coverage, Coverage::NumericallyResolved, "{report:?}");
    assert!(!report.permits_topology_change(), "{report:?}");
}

/// Two runs of the same query must be bit-for-bit identical through `Debug`.
fn assert_reports_equal<T: std::fmt::Debug>(first: &Report<T>, second: &Report<T>) {
    assert_eq!(format!("{first:?}"), format!("{second:?}"));
}

#[allow(irrefutable_let_patterns, clippy::let_and_return)]
fn assert_plane_sphere_circle(
    report: &Report<PlaneSphereComponent>,
    expected_components: usize,
    normal: [f64; 3],
    origin: [f64; 3],
    radius: f64,
) -> (f64, bool) {
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.components.len(), expected_components, "{report:?}");
    let expected_radius = (radius * radius
        - (normal[0] * origin[0] + normal[1] * origin[1] + normal[2] * origin[2]).powi(2))
    .sqrt();
    let mut measured_radius = 0.;
    let mut full = true;
    for component in &report.components {
        let PlaneSphereComponent::Circle {
            curve,
            center: _,
            radius: circle_radius,
            normal: measured_normal,
            full: component_full,
            max_sample_residual,
            ..
        } = component else { panic!("expected a circle") };
        assert!(
            (*circle_radius - expected_radius).abs() <= 1e-9,
            "{circle_radius} vs {expected_radius}"
        );
        assert!(
            (measured_normal[0] - normal[0]).abs() < 1e-12
                && (measured_normal[1] - normal[1]).abs() < 1e-12
                && (measured_normal[2] - normal[2]).abs() < 1e-12,
            "{measured_normal:?} vs {normal:?}"
        );
        for point in curve_samples(curve, 17) {
            assert!(plane_residual(point, origin, normal) <= 1e-9, "{point:?}");
            assert!(sphere_residual(point, radius).abs() <= 1e-9, "{point:?}");
        }
        assert!(*max_sample_residual <= 1e-9, "{max_sample_residual}");
        measured_radius = *circle_radius;
        full &= *component_full;
    }
    assert!(!report.permits_topology_change());
    (measured_radius, full)
}

#[test]
fn plane_sphere_radius_family_matches_the_pythagorean_oracle() {
    let sphere_radius = 2.;
    let sphere = crate::analytic::sphere(sphere_radius).unwrap();
    for height in [-1.9, -1.5, -0.5, 0., 0.75, 1.4, 1.9] {
        let plane = plane_patch([-6., -6., height], [12., 0., 0.], [0., 12., 0.]);
        let report = intersect_plane_sphere(&plane, &sphere, Options::default()).unwrap();
        let (radius, full) =
            assert_plane_sphere_circle(&report, 1, [0., 0., 1.], [0., 0., height], sphere_radius);
        assert!(full, "height={height} radius={radius}");
        assert_eq!(report.coverage, Coverage::NumericallyResolved);
        assert_eq!(report.boxes_visited, 1);
        assert!(!report.permits_topology_change());
    }
}

#[test]
fn plane_sphere_clipping_tangency_miss_and_unsupported_operands_are_explicit() {
    let sphere_radius = 2.;
    let sphere = crate::analytic::sphere(sphere_radius).unwrap();

    // A narrow patch turns the circle into two clipped arcs.
    let clipped_plane = plane_patch([-0.25, -6., 1.5], [0.5, 0., 0.], [0., 12., 0.]);
    let report = intersect_plane_sphere(&clipped_plane, &sphere, Options::default()).unwrap();
    let (radius, full) =
        assert_plane_sphere_circle(&report, 2, [0., 0., 1.], [0., 0., 1.5], sphere_radius);
    assert!(!full);
    assert!(radius > 1.);
    assert_eq!(report.coverage, Coverage::NumericallyResolved);

    let tangent_plane = plane_patch([-6., -6., 2.], [12., 0., 0.], [0., 12., 0.]);
    let report = intersect_plane_sphere(&tangent_plane, &sphere, Options::default()).unwrap();
    let [PlaneSphereComponent::Point{point,plane_uv,sphere_uv,multiplicity,..}]=&report.components[..] else {panic!("{report:?}")};
    assert_eq!(*point,[0.,0.,2.]);
    assert_eq!(*plane_uv,[0.5,0.5]);
    assert_eq!(sphere_uv.len(),4);
    assert_eq!(*multiplicity,2);
    assert!(report.unresolved.is_empty());
    assert!(!report.permits_topology_change());

    // A clearly missing plane is a clean empty report, not an unresolved one.
    let miss_plane = plane_patch([-6., -6., 2.5], [12., 0., 0.], [0., 12., 0.]);
    let report = intersect_plane_sphere(&miss_plane, &sphere, Options::default()).unwrap();
    assert!(report.components.is_empty(), "{report:?}");
    assert!(report.unresolved.is_empty(), "{report:?}");

    // Operand order/types are explicit: a sphere as the planar operand is
    // UnsupportedSurface, not a numerical fallback.
    let report = intersect_plane_sphere(&sphere, &sphere, Options::default()).unwrap();
    assert!(report.components.is_empty());
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::UnsupportedSurface
    );
    let cylinder = crate::analytic::cylinder(1., 2.).unwrap();
    let report = intersect_plane_sphere(&clipped_plane, &cylinder, Options::default()).unwrap();
    assert!(report.components.is_empty());
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::UnsupportedSurface
    );
}

#[test]
fn plane_cylinder_circle_line_and_ellipse_components_satisfy_both_surfaces() {
    let cylinder_radius = 2.;
    let cylinder_half_height = 2.;
    let cylinder =
        crate::analytic::cylinder(cylinder_radius, 2. * cylinder_half_height).unwrap();

    // Perpendicular plane: exact circle of radius R.
    let circle_plane = plane_patch([-5., -5., 0.5], [10., 0., 0.], [0., 10., 0.]);
    let report = intersect_plane_cylinder(&circle_plane, &cylinder, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.components.len(), 1);
    let PlaneCylinderComponent::Circle {
        curve,
        radius,
        center,
        full,
        max_sample_residual,
        ..
    } = &report.components[0]
    else {
        panic!("expected circle: {report:?}");
    };
    assert!((*radius - cylinder_radius).abs() <= 1e-9);
    assert!((center[2] - 0.5).abs() <= 1e-9);
    assert!(*full);
    assert!(*max_sample_residual <= 1e-9);
    for point in curve_samples(curve, 17) {
        assert!((point[2] - 0.5).abs() <= 1e-9, "{point:?}");
        assert!(cylinder_side_residual(point, cylinder_radius).abs() <= 1e-9);
        assert!((0.0..=2. * cylinder_half_height).contains(&point[2]));
    }

    // Plane parallel to the axis: an exact ruling segment on the wall.
    let line_plane = plane_patch([-1., -5., 0.], [0., 10., 0.], [0., 0., 4.]);
    let report = intersect_plane_cylinder(&line_plane, &cylinder, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{report:?}");
    // A plane through the axis meets the side wall in two rulings.
    assert_eq!(report.components.len(), 2, "{report:?}");
    let mut line_side_signs = Vec::new();
    for component in &report.components {
        let PlaneCylinderComponent::Line {
            curve,
            direction,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected line: {report:?}");
        };
        assert!((direction[2].abs() - 1.).abs() <= 1e-9, "{direction:?}");
        assert!(*max_sample_residual <= 1e-9);
        for point in curve_samples(curve, 17) {
            assert!((point[0] + 1.).abs() <= 1e-9, "{point:?}");
            assert!(cylinder_side_residual(point, cylinder_radius).abs() <= 1e-9);
            assert!((-1e-9..=2. * cylinder_half_height + 1e-9).contains(&point[2]));
        }
        line_side_signs.push(curve.control_points[0][1].signum());
    }
    assert_ne!(line_side_signs[0], line_side_signs[1]);

    // Oblique plane through the axis: exact ellipse with semi-minor R and
    // semi-major R / cos(tilt).
    let tilt = 0.5_f64;
    let (sin, cos) = tilt.sin_cos();
    let oblique_plane = plane_patch(
        [-6., -6. * cos, 2. - 6. * sin],
        [12., 0., 0.],
        [0., 12. * cos, 12. * sin],
    );
    let report = intersect_plane_cylinder(&oblique_plane, &cylinder, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.components.len(), 1);
    let PlaneCylinderComponent::Ellipse {
        curve,
        semi_major,
        semi_minor,
        major,
        minor,
        normal,
        full,
        max_sample_residual,
        ..
    } = &report.components[0]
    else {
        panic!("expected ellipse: {report:?}");
    };
    assert!((*semi_minor - cylinder_radius).abs() <= 1e-9);
    assert!((*semi_major - cylinder_radius / cos).abs() <= 1e-9);
    let norm = |vector: &[f64; 3]| vector.iter().map(|x| x * x).sum::<f64>().sqrt();
    let dot = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    assert!((norm(major) - 1.).abs() <= 1e-9);
    assert!((norm(minor) - 1.).abs() <= 1e-9);
    assert!(dot(major, minor).abs() <= 1e-9);
    assert!((dot(major, normal).abs() <= 1e-9));
    assert!((dot(minor, normal).abs() <= 1e-9));
    assert!(*full);
    assert!(*max_sample_residual <= 1e-9);
    for point in curve_samples(curve, 17) {
        assert!(cylinder_side_residual(point, cylinder_radius).abs() <= 1e-9);
        assert!(plane_residual(point, [0., 0., 2.], [0., -sin, cos]) <= 1e-9);
        assert!((-1e-9..=2. * cylinder_half_height + 1e-9).contains(&point[2]));
    }
    assert!(!report.permits_topology_change());
}

#[test]
fn pair_queries_are_deterministic_and_validate_options() {
    let plane = plane_patch([-6., -6., 1.], [12., 0., 0.], [0., 12., 0.]);
    let sphere = crate::analytic::sphere(2.).unwrap();
    let first = intersect_plane_sphere(&plane, &sphere, Options::default()).unwrap();
    let second = intersect_plane_sphere(&plane, &sphere, Options::default()).unwrap();
    assert_eq!(format!("{first:?}"), format!("{second:?}"));

    let cylinder = crate::analytic::cylinder(2., 4.).unwrap();
    let first = intersect_plane_cylinder(&plane, &cylinder, Options::default()).unwrap();
    let second = intersect_plane_cylinder(&plane, &cylinder, Options::default()).unwrap();
    assert_eq!(format!("{first:?}"), format!("{second:?}"));

    let invalid = Options {
        distance_tolerance: 0.,
        ..Options::default()
    };
    assert!(intersect_plane_sphere(&plane, &sphere, invalid).is_err());
    assert!(intersect_plane_cylinder(&plane, &cylinder, invalid).is_err());
    let invalid = Options {
        max_depth: 0,
        ..Options::default()
    };
    assert!(intersect_plane_sphere(&plane, &sphere, invalid).is_err());
    let invalid = Options {
        max_boxes: 0,
        ..Options::default()
    };
    assert!(intersect_plane_cylinder(&plane, &cylinder, invalid).is_err());
}

#[cfg(test)]
mod curved_pairs;
#[cfg(test)]
mod mismatch_options;
#[cfg(test)]
mod plane_pairs;
