use nurbs_core::ss_intersection::{
    self as ss, CoverageLimits, FiberCoverageStatus, FiberDiscoveryLimits, FiberSources,
};
#[path = "support/ss_discovered_sources.rs"]
mod fixture;
use fixture::sources;

#[test]
fn automatic_original_fiber_needs_no_authored_seed_or_chart_in_either_order() {
    let source = sources(&[-0.25, 0.75], 0.);
    for source in [
        source.clone(),
        FiberSources::new(source.second(), source.first()).unwrap(),
    ] {
        let r = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits::default()).unwrap();
        assert_eq!(
            r.report().status,
            FiberCoverageStatus::Complete,
            "{:?}",
            r.report()
        );
        let a = r.into_atlas().unwrap();
        assert!(a.covers_entire_surfaces());
        assert!(!a.fibers().is_empty());
        a.reverify().unwrap();
        assert!(
            a.fibers()
                .iter()
                .all(|f| f.report().support_regularity_proven == [true, true])
        );
    }
}
#[test]
fn automatic_empty_set_has_a_complete_source_owned_exclusion_partition() {
    let r = ss::discover_fiber_surfaces(
        &sources(&[-0.25, 0.75], 2.),
        FiberDiscoveryLimits::default(),
    )
    .unwrap();
    assert_eq!(r.report().status, FiberCoverageStatus::Complete);
    let a = r.into_atlas().unwrap();
    assert!(a.fibers().is_empty());
    assert_eq!(a.nodes().len(), 1);
    a.reverify().unwrap();
}
#[test]
fn discovery_replays_exclusion_from_a_different_free_axis() {
    use nurbs_core::surface::Surface;
    let planar = |map: fn(f64, f64) -> Vec<f64>| Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: [0., 1.].map(|u| [0., 1.].map(|v| map(u, v)).to_vec()).to_vec(),
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let a = planar(|u, v| vec![u + v, u - v, 0.]);
    let b = planar(|u, v| vec![1. + u, 1.5 - u, v - 0.5]);
    let source = FiberSources::new(&a, &b).unwrap();
    let result = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits {
        coverage: CoverageLimits { max_cells: 1, ..Default::default() },
        ..Default::default()
    }).unwrap();
    let atlas = result.atlas().unwrap_or_else(|| panic!("{:?}", result.report()));
    assert!(matches!(
        atlas.nodes()[0].kind(),
        Some(ss::FiberDiscoveryKind::Excluded(_))
    ));
    assert_eq!(atlas.nodes()[0].exclusion_axis(), Some(ss::FiberAxis::FirstV));
    assert!(atlas.fibers().is_empty());
    atlas.reverify().unwrap();
}
#[test]
fn automatic_two_components_cover_both_exact_roots_and_shared_cell_faces() {
    let source = sources(&[0.1875, -0.3125, 0.1875], 0.);
    let r = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits::default()).unwrap();
    assert_eq!(
        r.report().status,
        FiberCoverageStatus::Complete,
        "{:?}",
        r.report()
    );
    let a = r.into_atlas().unwrap();
    a.reverify().unwrap();
    assert!(a.fibers().len() >= 2);
    // Independent polynomial oracle: v^2-v+3/16 has precisely these two roots.
    for v in [0.25, 0.75] {
        for u in [0., 0.125, 0.5, 0.875, 1.] {
            let p = [u, v, 0.25 + 0.25 * u, v];
            assert!(
                a.fibers()
                    .iter()
                    .any(|f| (0..4).all(|k| f.domain()[k][0] <= p[k] && p[k] <= f.domain()[k][1]))
            );
            assert!(
                source
                    .first()
                    .evaluate(u, v)
                    .unwrap()
                    .point
                    .iter()
                    .zip(source.second().evaluate(p[2], p[3]).unwrap().point)
                    .all(|(x, y)| (x - y).abs() < 1e-13)
            );
        }
    }
}
#[test]
fn automatic_atlas_splits_at_the_native_knot_between_two_branches() {
    let source = fixture::two_spans();
    let r = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits::default()).unwrap();
    let atlas = r.atlas().unwrap_or_else(|| panic!("{:?}", r.report()));
    let Some(ss::FiberDiscoveryKind::Split { axis, parameter, children }) = atlas.nodes()[0].kind()
        else { panic!("expected the source knot at the first split"); };
    assert_eq!((*axis, *parameter), (1, 0.25));
    assert_eq!(atlas.nodes()[children[0]].domain()[1][1], 0.25);
    assert_eq!(atlas.nodes()[children[1]].domain()[1][0], 0.25);
    for v in [0.125, 0.625] {
        for u in [0., 0.5, 1.] {
            let point = [u, v, 0.25 + 0.25 * u, v];
            assert!(atlas.fibers().iter().any(|fiber| fiber.domain().iter().zip(point)
                .all(|([lo, hi], t)| *lo <= t && t <= *hi)));
        }
    }
    atlas.reverify().unwrap();
}
#[test]
fn discovery_budget_or_tangency_never_authorizes_a_partial_atlas() {
    let source = sources(&[0.1875, -0.3125, 0.1875], 0.);
    for limits in [
        FiberDiscoveryLimits {
            coverage: CoverageLimits {
                max_rectangles: 1,
                ..Default::default()
            },
            ..Default::default()
        },
        FiberDiscoveryLimits {
            coverage: CoverageLimits {
                max_cells: 1,
                ..Default::default()
            },
            ..Default::default()
        },
        FiberDiscoveryLimits {
            coverage: CoverageLimits {
                max_depth: 0,
                ..Default::default()
            },
            ..Default::default()
        },
        FiberDiscoveryLimits {
            max_fibers: 1,
            ..Default::default()
        },
    ] {
        let r = ss::discover_fiber_surfaces(&source, limits).unwrap();
        assert!(r.atlas().is_none(), "{:?}", r.report());
        assert_ne!(r.report().status, FiberCoverageStatus::Complete);
        assert!(r.report().rectangles <= limits.coverage.max_rectangles);
    }
    let tangent = sources(&[0.25, -0.25, 0.25], 0.);
    let r = ss::discover_fiber_surfaces(
        &tangent,
        FiberDiscoveryLimits {
            coverage: CoverageLimits {
                max_cells: 127,
                max_depth: 8,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(r.atlas().is_none());
    assert_ne!(r.report().status, FiberCoverageStatus::Complete);
}
#[path = "support/ss_mixed_fiber.rs"]
mod mixed;
#[test]
fn automatic_nonlinear_original_graph_discovers_its_own_overlapping_charts() {
    let source = mixed::sources();
    let r = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits::default()).unwrap();
    assert_eq!(
        r.report().status,
        FiberCoverageStatus::Complete,
        "{:?}",
        r.report()
    );
    let atlas = r.into_atlas().unwrap();
    atlas.reverify().unwrap();
    // Reuse in the existing independently replayed mixed-family coverage API.
    let second = ss::cover_mixed_fiber_surfaces(atlas.fibers(), CoverageLimits::default()).unwrap();
    assert_eq!(
        second.report().status,
        FiberCoverageStatus::Complete,
        "{:?}",
        second.report()
    );
    second.coverage().unwrap().reverify().unwrap();
}

#[test]
fn discovery_covers_a_transverse_line_on_a_creased_carrier() {
    use nurbs_core::surface::Surface;

    let creased = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 0.5, 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: [(0., 0.), (0.5, 0.25), (1., 0.)]
            .map(|(x, z)| vec![vec![x, 0., z], vec![x, 0., z + 1.]])
            .to_vec(),
        weights: vec![vec![1.; 2]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    let plane = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: [-0.25, 1.25]
            .map(|y| vec![vec![0.75, y, 0.5], vec![0.75, y, 1.5]])
            .to_vec(),
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let source = FiberSources::new(&creased, &plane).unwrap();
    let result = ss::discover_fiber_surfaces(&source, FiberDiscoveryLimits::default()).unwrap();
    let atlas = result.atlas().unwrap_or_else(|| panic!("{:?}", result.report()));
    atlas.reverify().unwrap();
    let components = ss::connect_discovered_fiber_atlas(
        std::sync::Arc::new(atlas.clone()),
        Default::default(),
    ).unwrap().into_components().expect("complete parameter components");
    assert_eq!(components.components().len(), 1);
    assert!(components.boundary_ports(0, 1).is_err());
    let ports = components.boundary_ports(0, 10_000).unwrap();
    assert_eq!(ports.len(), 2);
    assert!(ports.iter().any(|port| port.point.free_axis() == ss::FiberAxis::FirstV
        && port.point.domain()[1] == [1.; 2]));
    assert!(ports.iter().any(|port| port.point.free_axis() == ss::FiberAxis::SecondV
        && port.point.domain()[3] == [0.; 2]));
    let continuations = components.endpoint_continuations(0, 10_000).unwrap();
    assert!(!continuations.is_empty());
    for continuation in continuations {
        assert_ne!(continuation.chart, continuation.next);
        continuation.point.reverify().unwrap();
    }
    let edges = ss::order_discovered_open_fiber_arc(&components, 0, 10_000, Default::default()).unwrap();
    assert!(edges.windows(2).any(|pair| pair[0].curve().free_axis() != pair[1].curve().free_axis()));
    for adjacent in edges.windows(2) {
        assert!(adjacent[0].end().point().same_selector(adjacent[1].start().point()));
    }
    for edge in edges {
        edge.reverify().unwrap();
    }
    for port in ports {
        port.point.reverify().unwrap();
    }
}
