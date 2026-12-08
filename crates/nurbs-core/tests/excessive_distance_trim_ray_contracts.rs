//! Excessively redundant contracts for the trimmed surface distance and the
//! complete-domain ray/surface root isolator.
//!
//! Distance enclosures are checked against analytic offsets of parallel plates
//! (exactly one unit apart), curve-to-face offsets and swept-ball margins; ray
//! roots against the analytic single hit of a normal ray through a plane patch,
//! including finite/infinite line box exclusion.

use nurbs_core::analysis::ray_surface;
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_core::trim::trim_domain::TrimDomain;
use nurbs_core::trim::trimmed_surface_distance;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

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

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn unit_domain() -> TrimDomain {
    let loops = vec![vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]];
    TrimDomain::new(&loops, 1e-9).unwrap()
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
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

fn assert_bounds_contain(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected <= bounds[1] + tolerance,
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn trimmed_distance_encloses_parallel_plates_and_swept_margins() {
    let lower_plate = plate(0.);
    let upper_plate = plate(1.);
    let domain = unit_domain();
    let report = trimmed_surface_distance::distance(
        &lower_plate,
        &domain,
        &upper_plate,
        &domain,
        1e-6,
        100_000,
        100_000,
    )
    .unwrap();
    assert_bounds_contain(
        [
            report.lower_bound_mm,
            report.upper_bound_mm.expect("upper witness"),
        ],
        1.,
        1e-6,
        "plate distance",
    );
    assert!(report.converged);
    assert!(report.parameters.is_some());
    assert!(report.points.is_some());
    assert!(report.cells > 0);
    // A curve three units above the plate.
    let curve = line3([0.2, 0.5, 3.], [0.8, 0.5, 3.]);
    let report = trimmed_surface_distance::curve_distance(
        &curve,
        &lower_plate,
        &domain,
        1e-6,
        100_000,
        100_000,
    )
    .unwrap();
    assert_bounds_contain(
        [
            report.lower_bound_mm,
            report.upper_bound_mm.expect("curve upper"),
        ],
        3.,
        1e-6,
        "curve-face distance",
    );
    // Ball of radius 0.5 at distance 3 has margin 2.5.
    let clearance = trimmed_surface_distance::swept_ball_clearance(
        &curve,
        0.5,
        &lower_plate,
        &domain,
        1e-6,
        100_000,
        100_000,
    )
    .unwrap();
    let margin = clearance.signed_margin_mm.expect("signed margin");
    assert_bounds_contain(margin, 2.5, 1e-6, "swept margin");
    // A penetrating ball reports a negative margin interval.
    let penetration = trimmed_surface_distance::swept_ball_clearance(
        &curve,
        5.0,
        &lower_plate,
        &domain,
        1e-6,
        100_000,
        100_000,
    )
    .unwrap();
    let margin = penetration.signed_margin_mm.expect("penetration margin");
    assert!(margin[0] <= -1.);
    assert_bounds_contain(margin, -2., 1e-6, "penetration margin");
    // Refusals: tolerance, budgets and dimensional mismatch.
    assert!(
        trimmed_surface_distance::distance(
            &lower_plate,
            &domain,
            &upper_plate,
            &domain,
            0.,
            100,
            100
        )
        .is_err()
    );
    assert!(
        trimmed_surface_distance::distance(
            &lower_plate,
            &domain,
            &upper_plate,
            &domain,
            1e-6,
            0,
            100
        )
        .is_err()
    );
    let planar = line2([0., 0.], [1., 1.]);
    assert!(
        trimmed_surface_distance::curve_distance(&planar, &lower_plate, &domain, 1e-6, 100, 100)
            .is_err()
    );
}

#[test]
fn ray_surface_isolates_analytic_line_roots() {
    let surface = plate(0.);
    let report =
        ray_surface::intersections(&surface, [0.5, 0.5, 1.], [0., 0., -1.], 1e-9, 100_000).unwrap();
    assert!(report.complete, "unresolved {:?}", report.unresolved);
    assert_eq!(report.roots.len(), 1);
    let root = &report.roots[0];
    assert!(root.uv[0][0] <= 0.5 && 0.5 <= root.uv[0][1]);
    assert!(root.uv[1][0] <= 0.5 && 0.5 <= root.uv[1][1]);
    assert!(root.parameter[0] <= 1. && 1. <= root.parameter[1]);
    assert!(report.cells > 0);
    // A ray missing the patch is complete with no roots.
    let report =
        ray_surface::intersections(&surface, [2., 2., 1.], [0., 0., -1.], 1e-9, 100_000).unwrap();
    assert!(report.complete);
    assert!(report.roots.is_empty());
    // Forward half-line: a ray pointing away publishes no roots.
    let report =
        ray_surface::ray_intersections(&surface, [0.5, 0.5, 1.], [0., 0., 1.], 1e-9, 100_000)
            .unwrap();
    assert!(report.roots.is_empty());
    // A ray from below through the patch hits at t = 1.
    let report =
        ray_surface::ray_intersections(&surface, [0.5, 0.5, -1.], [0., 0., 1.], 1e-9, 100_000)
            .unwrap();
    assert_eq!(report.roots.len(), 1);
    // Parameter bounds for a plate window contain the root parameter.
    let bounds = ray_surface::parameter_bounds(
        &surface,
        [[0.25, 0.75], [0.25, 0.75]],
        [0.5, 0.5, 1.],
        [0., 0., -1.],
    )
    .unwrap();
    assert_bounds_contain(bounds, 1., 1e-9, "parameter bounds");
    // Finite/infinite line box exclusion.
    let box_bounds = [[-0.1, 0.1], [-0.1, 0.1], [-0.1, 0.1]];
    let finite =
        ray_surface::finite_line_enclosure_parameters(box_bounds, [0., 0., 1.], [0., 0., -1.])
            .unwrap()
            .expect("finite line meets the box");
    assert_bounds_contain(finite, 1., 1e-9, "finite line parameter");
    let miss =
        ray_surface::finite_line_enclosure_parameters(box_bounds, [0., 0., 1.], [0., 0., 1.])
            .unwrap();
    assert!(miss.is_none());
    let infinite =
        ray_surface::infinite_line_enclosure_parameters(box_bounds, [0., 0., 1.], [0., 0., 1.])
            .unwrap()
            .expect("infinite line reaches the box behind the origin");
    assert_bounds_contain(infinite, -1., 1e-9, "infinite line parameter");
    // Refusals: invalid directions, tolerances and budgets.
    assert!(ray_surface::intersections(&surface, [0., 0., 1.], [0., 0., 0.], 1e-9, 100).is_err());
    assert!(ray_surface::intersections(&surface, [0., 0., 1.], [0., 0., -1.], 0., 100).is_err());
    assert!(ray_surface::intersections(&surface, [0., 0., 1.], [0., 0., -1.], 1e-9, 0).is_err());
    assert!(
        ray_surface::finite_line_enclosure_parameters(box_bounds, [0., 0., 0.], [0., 0., 0.])
            .is_err()
    );
}
