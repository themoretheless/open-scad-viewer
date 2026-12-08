//! Excessively redundant contracts for trace-driven and pcurve-mapped corner
//! blends: partial in-surface traces, compact candidates and mapped collars.

use nurbs_core::core::curve::Curve;
use nurbs_core::join::corner_blend::{self, Options, Trace, mapped};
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

fn natural_traces(supports: [&Surface; 4]) -> [Trace; 4] {
    std::array::from_fn(|i| {
        let boundary = options().boundaries[i];
        let s = supports[i];
        let d = [
            [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
            [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
        ];
        let cross = usize::from(matches!(boundary, Boundary::VStart | Boundary::VEnd));
        let end = matches!(boundary, Boundary::UEnd | Boundary::VEnd);
        Trace {
            at: d[cross][usize::from(end)],
            along: d[1 - cross],
        }
    })
}

fn uv_line(a: [f64; 2], b: [f64; 2]) -> Curve {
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

#[test]
fn trace_driven_and_compact_corners_are_typed() {
    let east = plate(0., 1., 0., 1.);
    let west = plate(-1., 0., 0., 1.);
    let north = plate(0., 1., -1., 0.);
    let south = plate(-1., 0., -1., 0.);
    let supports = [&east, &west, &north, &south];
    let traces = natural_traces(supports);
    let tolerances = [1e-6, 1e-6, 1e-6];
    for outcome in [
        corner_blend::g2_traces(supports, traces, options(), tolerances, 10_000, 1_000_000),
        corner_blend::g2_traces_compact(supports, traces, options(), tolerances, 10_000, 1_000_000),
    ] {
        match outcome {
            Ok(report) => {
                report.surface.validate().unwrap();
                assert_eq!(report.seams.len(), 4);
                if report.admitted {
                    assert!(report.within_tolerance && report.complete);
                }
            }
            Err(error) => assert!(matches!(
                error.code,
                "NURBS_CONSTRAINT_REFUSED"
                    | "NURBS_INVALID_INPUT"
                    | "NURBS_RESOURCE_LIMIT"
                    | "NURBS_SURFACE_G2_UNPROVEN"
            )),
        }
    }
    // Invalid exact budgets are refused before construction.
    assert!(corner_blend::g2_traces(supports, traces, options(), tolerances, 10_000, 0).is_err());
    assert!(
        corner_blend::g2_traces_compact(supports, traces, options(), tolerances, 0, 1_000_000)
            .is_err()
    );
}

#[test]
fn mapped_pcurve_corners_are_typed() {
    let east = plate(0., 1., 0., 1.);
    let west = plate(-1., 0., 0., 1.);
    let north = plate(0., 1., -1., 0.);
    let south = plate(-1., 0., -1., 0.);
    // Mapped supports need original pcurves plus an inward retained direction.
    let rails = [
        uv_line([0., 0.5], [1., 0.5]),
        uv_line([0., 0.5], [1., 0.5]),
        uv_line([0.5, 0.], [0.5, 1.]),
        uv_line([0.5, 0.], [0.5, 1.]),
    ];
    let directions = [[0., 0.25], [0., 0.25], [0.25, 0.], [0.25, 0.]];
    let supports = [
        mapped::Support {
            surface: &east,
            pcurve: &rails[0],
            direction: directions[0],
        },
        mapped::Support {
            surface: &west,
            pcurve: &rails[1],
            direction: directions[1],
        },
        mapped::Support {
            surface: &north,
            pcurve: &rails[2],
            direction: directions[2],
        },
        mapped::Support {
            surface: &south,
            pcurve: &rails[3],
            direction: directions[3],
        },
    ];
    let tolerances = [1e-6, 1e-6, 1e-6];
    match mapped::g2(
        supports,
        options(),
        tolerances,
        10_000,
        1_000_000,
        1_000_000,
    ) {
        Ok(report) => {
            report.corner.surface.validate().unwrap();
            assert_eq!(report.corner.seams.len(), 4);
            assert_eq!(report.original_seams.len(), 4);
            if report.admitted {
                assert!(report.corner.admitted);
            }
            for collar in &report.collars {
                collar.validate().unwrap();
            }
        }
        Err(error) => assert!(matches!(
            error.code,
            "NURBS_CONSTRAINT_REFUSED"
                | "NURBS_INVALID_INPUT"
                | "NURBS_RESOURCE_LIMIT"
                | "NURBS_SURFACE_G2_UNPROVEN"
        )),
    }
    // A pcurve outside the support chart cannot even be constructed.
    let outside = uv_line([0., 5.], [1., 5.]);
    let invalid = [
        mapped::Support {
            surface: &east,
            pcurve: &outside,
            direction: [0., 0.25],
        },
        supports[1],
        supports[2],
        supports[3],
    ];
    let result = mapped::g2(invalid, options(), tolerances, 10_000, 1_000_000, 1_000_000);
    assert!(result.is_err());
}
