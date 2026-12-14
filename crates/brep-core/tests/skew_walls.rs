//! Finite wall sections are distinct from intersections of infinite quadrics.
//! The smaller solid crosses the larger one twice without touching any cap.
use brep_core::{
    Model, analysis::mass_properties, analytic, boolean,
    intersection::pairs::intersect_revolution_walls, transform,
};
use nurbs_intersect::{Coverage, Options, UnresolvedReason};

fn tilted(m: &Model, x: f64, z: f64) -> Model {
    transform::affine(
        m,
        [
            [1., 0., 0., x],
            [0., 0.28, -0.96, 0.96 * 8. + 0.12],
            [0., 0.96, 0.28, z - 0.28 * 8.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn drum() -> Model {
    analytic::cylinder(2., 16.).unwrap()
}

fn bore() -> Model {
    tilted(&analytic::cylinder(1.2, 16.).unwrap(), 0.3, 8.13)
}

fn limits(max_boxes: usize) -> Options {
    Options {
        distance_tolerance: 1e-7,
        max_boxes,
        ..Options::default()
    }
}

#[test]
fn both_directions_cover_both_closed_sections_and_seam_lifts() {
    let (a, b) = (drum(), bore());
    for (x, y) in [(&a, &b), (&b, &a)] {
        let r = intersect_revolution_walls(x, y, limits(8192)).unwrap();
        assert_eq!(
            r.coverage,
            Coverage::NumericallyResolved,
            "{:?}",
            r.unresolved
        );
        assert!(!r.permits_topology_change());
        assert!(r.unresolved.is_empty());
        assert_eq!(r.components.len(), 2);
        assert!(r.bernstein_excluded > 0 && r.bernstein_excluded < r.boxes_visited);
        assert!(r.boxes_visited <= 8192);
        let mut spans = 0;
        for c in r.components {
            assert!(c.spans > 0 && c.distance_bound <= 1e-7);
            assert!(c.lift_deviation.is_finite() && c.lift_deviation <= 1e-6);
            spans += c.spans;
            let n = c.pieces.len();
            assert!(n > 0);
            for i in 0..n {
                let p = c.pieces[i].control_points.last().unwrap();
                let q = c.pieces[(i + 1) % n].control_points.first().unwrap();
                assert_eq!(p, q);
            }
            for (m, group) in [(x, c.first_uv), (y, c.second_uv)] {
                assert!(group.len() >= 2);
                for (index, arcs) in group {
                    assert!(index < m.faces.len() && !arcs.is_empty());
                    assert!(
                        arcs.iter()
                            .all(|arc| arc.control_points.iter().all(|p| p.len() == 2))
                    );
                }
            }
        }
        assert!(spans < r.boxes_visited);
    }
}

#[test]
fn chart_and_fit_budgets_cannot_publish_partial_components() {
    let (a, b) = (drum(), bore());
    for opt in [
        limits(1),
        limits(128),
        Options {
            max_depth: 1,
            ..limits(8192)
        },
    ] {
        let r = intersect_revolution_walls(&a, &b, opt).unwrap();
        assert_eq!(r.coverage, Coverage::Incomplete);
        assert!(!r.permits_topology_change());
        assert!(r.components.is_empty());
        assert_eq!(r.unresolved.len(), 1);
        assert_eq!(r.unresolved[0].reason, UnresolvedReason::BudgetExceeded);
        assert!(r.boxes_visited <= opt.max_boxes);
        if opt.max_boxes == 128 {
            assert_eq!(r.boxes_visited, 128);
        }
    }
    assert!(intersect_revolution_walls(&a, &b, limits(0)).is_err());
}

#[test]
fn cap_contacts_parallel_surfaces_and_grazing_do_not_turn_into_empty_successes() {
    let a = drum();
    let tool = analytic::cylinder(1.2, 16.).unwrap();
    let rim = tilted(&tool, 0.3, 0.1);
    let tangent = tilted(&tool, 3.2, 8.13);
    for b in [&rim, &tool, &tangent] {
        let r = intersect_revolution_walls(&a, b, limits(8192)).unwrap();
        assert_eq!(r.coverage, Coverage::Incomplete);
        assert!(
            r.components.is_empty() && !r.unresolved.is_empty() && !r.permits_topology_change()
        );
        if std::ptr::eq(b, &rim) {
            assert_eq!(r.unresolved[0].reason, UnresolvedReason::BoundaryCrossing);
        }
    }
}

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-5, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn skew_frusta_share_one_network_and_preserve_both_material_balances() {
    let a = analytic::frustum(2.5, 1.5, 16.).unwrap();
    let b = tilted(&analytic::frustum(1.45, 0.95, 16.).unwrap(), 0.3, 8.13);
    let run = |x: &Model, y: &Model, operation: &str, bodies: usize| {
        let m = boolean(x, y, operation).unwrap();
        m.validate_continuous(100_000).unwrap();
        assert_eq!(m.bodies.len(), bodies);
        assert!(m.shells.iter().all(|s| s.closed));
        assert!(m.tolerance_mm <= 1e-6);
        volume(&m)
    };
    let common = run(&a, &b, "intersection", 1);
    let whole = run(&a, &b, "union", 1);
    let (a_only, b_only) = (run(&a, &b, "difference", 1), run(&b, &a, "difference", 2));
    let xor = boolean(&a, &b, "xor").unwrap();
    assert_eq!(xor.bodies.len(), 3);
    assert!(xor.shells.iter().all(|s| s.closed));
    xor.validate_continuous(100_000).unwrap();
    let material = mass_properties(&xor, 1e-5, 1_000_000).unwrap();
    assert!((material.signed_volume_mm3 - a_only - b_only).abs() < 5e-5);
    assert!(common > 0. && a_only > 0. && b_only > 0.);
    assert!((a_only + common - volume(&a)).abs() < 5e-5);
    assert!((b_only + common - volume(&b)).abs() < 5e-5);
    assert!((a_only + b_only + common - whole).abs() < 5e-5);
}
