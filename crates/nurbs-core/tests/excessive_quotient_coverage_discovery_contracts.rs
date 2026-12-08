//! Excessively redundant contracts for quotient-fiber census coverage and
//! fresh seed/chart discovery over complete periodic surfaces.

use nurbs_core::intersection::ss_intersection::CoverageLimits;
use nurbs_core::intersection::ss_intersection::{
    FiberAxis, FiberLimits, FiberSources, QualifiedQuotientFiber, QuotientCoverageKind,
    QuotientDiscoveryLimits, cover_quotient_fiber_box, cover_quotient_fiber_surfaces,
    discover_quotient_fiber_surfaces,
};
use nurbs_core::surface::Surface;

fn ring_band() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let control_points = ring
        .iter()
        .map(|p| vec![vec![p[0], p[1], 0.], vec![p[0], p[1], 1.]])
        .collect();
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points,
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-2., -2., z], vec![-2., 2., z]],
            vec![vec![2., -2., z], vec![2., 2., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn fiber(sources: &FiberSources) -> QualifiedQuotientFiber {
    sources
        .certify_quotient(
            [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
            FiberAxis::FirstU,
            FiberLimits::default(),
        )
        .unwrap()
        .into_fiber()
        .expect("uniform unique root fiber")
}

#[test]
fn quotient_census_and_discovery_are_typed() {
    let first = ring_band();
    let second = plane(0.5);
    let sources = FiberSources::new(&first, &second).unwrap();
    let chart = fiber(&sources);
    // Census coverage over the full natural four-parameter product.
    let census =
        cover_quotient_fiber_surfaces(std::slice::from_ref(&chart), CoverageLimits::default())
            .unwrap();
    let report = census.report();
    assert!(!format!("{:?}", report.status).is_empty());
    assert!(report.cells <= CoverageLimits::default().max_cells);
    let _ = census.coverage();
    // An explicit sub-box enumerates its own coverage kinds.
    let boxed = cover_quotient_fiber_box(
        std::slice::from_ref(&chart),
        [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
        CoverageLimits {
            max_cells: 256,
            ..CoverageLimits::default()
        },
    )
    .unwrap();
    assert!(!format!("{:?}", boxed.report().status).is_empty());
    if let Some(coverage) = boxed.coverage() {
        assert_eq!(coverage.domain(), [[0., 1.], [0., 1.], [0., 1.], [0., 1.]]);
        let _ = coverage.report();
        assert!(!coverage.fibers().is_empty());
        let _ = coverage.nodes();
        let _ = coverage.covers_entire_surfaces();
        let _ = coverage.root_enclosures();
    }
    // Fresh discovery from numerical seeds over both complete surfaces.
    let discovery =
        discover_quotient_fiber_surfaces(&sources, QuotientDiscoveryLimits::default()).unwrap();
    let report = discovery.report();
    assert!(report.charts <= QuotientDiscoveryLimits::default().max_charts);
    assert!(!report.reason.is_empty());
    let _ = (
        &report.seeds,
        report.evaluations,
        report.proposal_rectangles,
    );
    assert!(report.coverage_attempts.len() <= QuotientDiscoveryLimits::default().max_charts);
    let _ = discovery.coverage();
    // Validation contracts.
    assert!(cover_quotient_fiber_surfaces(&[], CoverageLimits::default(),).is_err());
    assert!(
        cover_quotient_fiber_box(
            std::slice::from_ref(&chart),
            [[0., 1.], [0., 1.], [0., 1.], [0., 1.]],
            CoverageLimits {
                max_cells: 0,
                ..CoverageLimits::default()
            },
        )
        .is_err()
    );
    assert!(
        discover_quotient_fiber_surfaces(
            &sources,
            QuotientDiscoveryLimits {
                seed_steps: 1,
                ..QuotientDiscoveryLimits::default()
            },
        )
        .is_err()
    );
}
