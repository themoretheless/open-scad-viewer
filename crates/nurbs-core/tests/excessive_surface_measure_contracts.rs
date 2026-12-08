//! Excessively redundant contracts for the certified surface measure lane:
//! untrimmed area enclosures, trimmed area/centroid/inertia, principal moments
//! and assembly mass-property combination.
//!
//! Areas are checked against closed-form planar values (unit square, slope
//! sqrt(2)) and a dense numerical quadrature for the paraboloid; trimmed
//! quantities against the analytic unit-plate centroid and inertia tensors;
//! assembly bounds against exact sums of disjoint pieces.

use nurbs_core::analysis::surface_measure::{
    self, SurfaceMassPropertiesBounds, combine_surface_mass_properties,
    combine_surface_mass_properties_with_density,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_core::trim::trim_domain::TrimDomain;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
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

fn slope() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 1.]), p([1., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn paraboloid() -> Surface {
    nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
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

fn unit_square_trim() -> TrimDomain {
    let loops = vec![vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]];
    TrimDomain::new(&loops, 1e-6).unwrap()
}

fn plate_central_inertia() -> [[[f64; 2]; 3]; 3] {
    let mut tensor = [[[0., 0.]; 3]; 3];
    tensor[0][0] = [1. / 12., 1. / 12.];
    tensor[1][1] = [1. / 12., 1. / 12.];
    tensor[2][2] = [1. / 6., 1. / 6.];
    tensor
}

fn assert_contains(interval: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        interval[0] <= expected + tolerance && expected - tolerance <= interval[1],
        "{what}: {expected} not in {interval:?}"
    );
}

#[test]
fn untrimmed_area_enclosures_match_closed_forms() {
    // Unit square plate: area exactly one.
    let report = surface_measure::area(&plate(), 1e-9, 100_000).unwrap();
    assert_contains(report.bounds, 1., 1e-9, "plate area");
    assert!((report.value - 1.).abs() <= 1e-6);
    assert!(report.within_tolerance);
    assert_eq!(
        report.stop_reason,
        nurbs_core::analysis::surface_measure::StopReason::Tolerance
    );
    assert!(report.cells > 0);
    // Slope patch: area is sqrt(2).
    let report = surface_measure::area(&slope(), 1e-9, 100_000).unwrap();
    assert_contains(report.bounds, 2_f64.sqrt(), 1e-9, "slope area");
    // Paraboloid: compare with dense midpoint quadrature of |Su x Sv|.
    let surface = paraboloid();
    let samples = 40;
    let mut numeric = 0.;
    for i in 0..samples {
        for j in 0..samples {
            let u = (i as f64 + 0.5) / samples as f64;
            let v = (j as f64 + 0.5) / samples as f64;
            // z = x^2 + y^2 with u=x, v=y: |Su x Sv| = sqrt(1 + 4u^2 + 4v^2).
            let norm = (1. + 4. * u * u + 4. * v * v).sqrt();
            numeric += norm / (samples * samples) as f64;
        }
    }
    let report = surface_measure::area(&surface, 1e-3, 20_000).unwrap();
    assert_contains(report.bounds, numeric, 5e-2, "paraboloid area quadrature");
    assert!((report.value - numeric).abs() <= 5e-2);
    // Refusals: invalid tolerance and budgets.
    assert!(surface_measure::area(&plate(), 0., 100).is_err());
    assert!(surface_measure::area(&plate(), f64::NAN, 100).is_err());
    assert!(surface_measure::area(&plate(), 1e-9, 0).is_err());
    let mut invalid = plate();
    invalid.weights[0][0] = -1.;
    assert!(surface_measure::area(&invalid, 1e-9, 100).is_err());
}

#[test]
fn trimmed_area_centroid_and_inertia_match_the_unit_plate() {
    let surface = plate();
    let trim = unit_square_trim();
    let area = surface_measure::trimmed_surface_area(&surface, &trim, 1e-2, 5_000, 5_000).unwrap();
    let report = area.area.expect("positive trimmed area");
    assert_contains(report.bounds, 1., 2e-2, "trimmed area");
    assert!(report.bounds[0] > 0.);
    let centroid =
        surface_measure::trimmed_surface_centroid(&surface, &trim, 1e-2, 5_000, 5_000).unwrap();
    let centroid_bounds = centroid.centroid_bounds.expect("centroid bounds");
    for (axis, expected) in [0.5, 0.5, 0.0].into_iter().enumerate() {
        assert_contains(centroid_bounds[axis], expected, 2e-2, "centroid axis");
    }
    // Inertia about the origin for a unit areal plate at z=0:
    // Ixx = Iyy = 1/3, Izz = 2/3.
    let inertia = surface_measure::trimmed_surface_area_inertia(
        &surface,
        &trim,
        [0., 0., 0.],
        1e-2,
        2_000,
        2_000,
    )
    .unwrap();
    let tensor = inertia.inertia_bounds.expect("inertia bounds");
    assert_contains(tensor[0][0], 1. / 3., 2e-2, "Ixx");
    assert_contains(tensor[1][1], 1. / 3., 2e-2, "Iyy");
    assert_contains(tensor[2][2], 2. / 3., 2e-2, "Izz");
    assert_contains(tensor[0][1], -0.25, 2e-2, "Ixy");
    assert_contains(tensor[0][2], 0., 2e-2, "Ixz");
    // Central inertia: Ixx = Iyy = 1/12, Izz = 1/6.
    let central =
        surface_measure::trimmed_surface_central_inertia(&surface, &trim, 1e-2, 2_000, 2_000)
            .unwrap();
    let tensor = central.central_inertia_bounds.expect("central inertia");
    assert_contains(tensor[0][0], 1. / 12., 2e-2, "central Ixx");
    assert_contains(tensor[1][1], 1. / 12., 2e-2, "central Iyy");
    assert_contains(tensor[2][2], 1. / 6., 2e-2, "central Izz");
    // Principal moments in increasing order include the repeated 1/12 pair.
    let principal = central.bound_principal_moments(1e-2).unwrap();
    let moments = principal.principal_bounds.expect("principal bounds");
    assert_contains(moments[0], 1. / 12., 2e-2, "principal 0");
    assert_contains(moments[1], 1. / 12., 2e-2, "principal 1");
    assert_contains(moments[2], 1. / 6., 2e-2, "principal 2");
    // A window over half the square halves the trimmed area.
    let window = surface_measure::trimmed_surface_area_in_window(
        &surface,
        &trim,
        [[0., 0.5], [0., 1.]],
        1e-2,
        5_000,
        5_000,
    )
    .unwrap();
    let window_report = window.area.expect("window area");
    assert_contains(window_report.bounds, 0.5, 2e-2, "window area");
    // Refusals inside the trimmed lane are absent for this valid chart; the
    // public wrapper validates its tolerances.
    assert!(surface_measure::trimmed_surface_area(&surface, &trim, 0., 100, 100).is_err());
}

#[test]
fn assembly_mass_properties_add_disjoint_pieces() {
    // Two unit plates centred at x=0.5 and x=1.5 in the same frame.
    let left = SurfaceMassPropertiesBounds {
        area_bounds: [1., 1.],
        centroid_bounds: [[0.5, 0.5], [0.5, 0.5], [0., 0.]],
        central_inertia_bounds: plate_central_inertia(),
    };
    let right = SurfaceMassPropertiesBounds {
        area_bounds: [1., 1.],
        centroid_bounds: [[1.5, 1.5], [0.5, 0.5], [0., 0.]],
        central_inertia_bounds: plate_central_inertia(),
    };
    let combined = combine_surface_mass_properties(&[left, right]).unwrap();
    assert_contains(combined.area_bounds, 2., 1e-12, "combined area");
    assert_contains(
        combined.centroid_bounds[0],
        1.,
        1e-12,
        "combined x centroid",
    );
    assert_contains(
        combined.centroid_bounds[1],
        0.5,
        1e-12,
        "combined y centroid",
    );
    assert_contains(
        combined.centroid_bounds[2],
        0.,
        1e-12,
        "combined z centroid",
    );
    // Parallel-axis contributions about the combined centroid (1, 0.5, 0):
    // Ixx = 2*(1/12) = 1/6, Iyy = 2*(1/12 + 1*0.25) = 2/3,
    // Izz = 2*(1/6 + 1*0.25) = 5/6.
    assert_contains(
        combined.central_inertia_bounds[0][0],
        1. / 6.,
        1e-9,
        "assembly Ixx",
    );
    assert_contains(
        combined.central_inertia_bounds[1][1],
        2. / 3.,
        1e-9,
        "assembly Iyy",
    );
    assert_contains(
        combined.central_inertia_bounds[2][2],
        5. / 6.,
        1e-9,
        "assembly Izz",
    );
    // Density scaling multiplies mass while centroid stays fixed.
    let assembly =
        combine_surface_mass_properties_with_density(&[(left, [2., 2.]), (right, [2., 2.])])
            .unwrap();
    assert_contains(assembly.mass_bounds, 4., 1e-12, "density mass");
    assert_contains(assembly.centroid_bounds[0], 1., 1e-12, "density centroid");
    // A zero-area piece is refused.
    let zero = SurfaceMassPropertiesBounds {
        area_bounds: [0., 0.],
        ..left
    };
    assert!(combine_surface_mass_properties(&[zero]).is_err());
    // An empty assembly has no defined centroid and must refuse.
    assert!(combine_surface_mass_properties(&[]).is_err());
}
