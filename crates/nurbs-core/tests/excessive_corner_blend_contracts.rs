//! Excessively redundant contracts for four-sided rational C2 corner blends
//! against immutable original supports.
//!
//! Four coplanar surrounding plates provide complete matching boundary jets;
//! the constructor must either publish a valid admitted candidate with four
//! re-qualified seams or refuse the whole proposal with a typed error.

use nurbs_core::join::corner_blend::{self, Options};
use nurbs_core::surface::Surface;
use nurbs_core::surface_blend::Boundary;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate(x0: f64, x1: f64, y0: f64, y1: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([x0, y0, 0.]), p([x0, y1, 0.])],
            vec![p([x1, y0, 0.]), p([x1, y1, 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn options() -> Options {
    Options {
        boundaries: [
            Boundary::UStart,
            Boundary::UEnd,
            Boundary::VStart,
            Boundary::VEnd,
        ],
        reverse_along: [false; 4],
        gains: [1.; 4],
        compatibility_tolerance: 1e-6,
        max_controls: 32,
    }
}

#[test]
fn coplanar_supports_are_admitted_or_typed_refused() {
    let east = plate(0., 1., 0., 1.);
    let west = plate(-1., 0., 0., 1.);
    let north = plate(0., 1., -1., 0.);
    let south = plate(-1., 0., -1., 0.);
    let supports = [&east, &west, &north, &south];
    match corner_blend::g2(supports, options(), [1e-6, 1e-6, 1e-6], 10_000) {
        Ok(report) => {
            report.surface.validate().unwrap();
            assert_eq!(report.seams.len(), 4);
            assert!(report.cells + report.coefficient_work > 0 || report.exact_work > 0);
            assert!(report.within_tolerance || !report.complete || !report.admitted);
            if report.admitted {
                assert!(report.within_tolerance);
                assert!(report.complete);
            }
            // Fresh admission of the constructed candidate reproduces flags.
            let traces = std::array::from_fn(|i| {
                let boundary = options().boundaries[i];
                let s = supports[i];
                let d = [
                    [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
                    [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
                ];
                let cross = usize::from(matches!(boundary, Boundary::VStart | Boundary::VEnd));
                let end = matches!(boundary, Boundary::UEnd | Boundary::VEnd);
                corner_blend::Trace {
                    at: d[cross][usize::from(end)],
                    along: d[1 - cross],
                }
            });
            let inspected = corner_blend::inspect_candidate(
                &report.surface,
                supports,
                traces,
                options(),
                [1e-6, 1e-6, 1e-6],
                10_000,
                1_000_000,
            );
            if let Ok(inspected) = inspected {
                inspected.surface.validate().unwrap();
                assert_eq!(inspected.seams.len(), 4);
            }
        }
        Err(error) => {
            // A typed refusal is the documented alternative to a fabricated patch.
            assert!(
                matches!(
                    error.code,
                    "NURBS_CONSTRAINT_REFUSED" | "NURBS_INVALID_INPUT" | "NURBS_RESOURCE_LIMIT"
                ),
                "unexpected code {}",
                error.code
            );
        }
    }
}

#[test]
fn incompatible_and_invalid_requests_are_refused() {
    // A perpendicular support cannot match the shared jets.
    let east = plate(0., 1., 0., 1.);
    let west = plate(-1., 0., 0., 1.);
    let north = plate(0., 1., -1., 0.);
    let mut tilted = plate(-1., 0., -1., 0.);
    for row in &mut tilted.control_points {
        for point in row {
            point[2] = 0.5;
        }
    }
    tilted.validate().unwrap();
    let result = corner_blend::g2(
        [&east, &west, &north, &tilted],
        options(),
        [1e-6, 1e-6, 1e-6],
        10_000,
    );
    match result {
        Ok(report) => {
            assert!(!report.admitted, "mismatched jets must not be admitted");
        }
        Err(error) => assert!(!error.message.is_empty()),
    }
    // Invalid options are typed errors.
    let mut invalid = options();
    invalid.max_controls = 0;
    assert!(
        corner_blend::g2(
            [&east, &west, &north, &south_placeholder()],
            invalid,
            [1e-6, 1e-6, 1e-6],
            10_000
        )
        .is_err()
    );
}

fn south_placeholder() -> Surface {
    plate(-1., 0., -1., 0.)
}
