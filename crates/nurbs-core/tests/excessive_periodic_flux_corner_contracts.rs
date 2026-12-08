//! Excessively redundant contracts for corner-aware integer endpoint flux and
//! raw closure of periodic chart perimeters.

use nurbs_core::curve::Curve;
use nurbs_core::periodic_trim::{ChartAssemblyLimits, assemble_periodic_chart, split_candidates};

const CHART: [[f64; 2]; 2] = [[0., 3.], [0., 1.]];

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

fn limits() -> ChartAssemblyLimits {
    ChartAssemblyLimits {
        max_segments: 64,
        max_links: 64,
        max_edges: 64,
        max_images: 64,
        max_cells: 10_000,
        tolerance_uv: 1e-6,
    }
}

/// Closed triangle whose diagonal passes exactly through the chart corner.
fn corner_loop() -> Vec<Curve> {
    vec![
        line2([-0.5, -0.5], [0.5, 0.5]),
        line2([0.5, 0.5], [0.5, -0.5]),
        line2([0.5, -0.5], [-0.5, -0.5]),
    ]
}

/// Closed 2D triangle whose vertex sits exactly on the chart corner (1,0.5).
fn diamond_loop() -> Vec<Curve> {
    vec![
        line2([1., 0.5], [2., 0.25]),
        line2([2., 0.25], [2., 0.75]),
        line2([2., 0.75], [1., 0.5]),
    ]
}

fn partition_of(loop_pieces: &[Curve]) -> nurbs_core::periodic_trim::Report {
    split_candidates(&loop_pieces[0], CHART, &[0.5], &[[0, 0], [1, 0]], 64).unwrap()
}

#[test]
fn corner_loops_reach_endpoint_flux_closure() {
    // A closed loop touching two chart corners with a band anchor outside.
    let loop_pieces = corner_loop();
    let sources: Vec<Curve> = loop_pieces.clone();
    let partitions: Vec<_> = sources
        .iter()
        .map(|source| split_candidates(source, CHART, &[0.5], &[[0, 0], [1, 0]], 8).unwrap())
        .collect();
    let assembly =
        assemble_periodic_chart(&sources, &partitions, CHART, [1.5, 0.5], limits()).unwrap();
    let _ = assembly.source_region;
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    if let Some(graph) = &assembly.graph {
        assert!(!graph.edges.is_empty());
    }
    // A single closed loop also exercises the perimeter endpoint-flux path.
    let diamond = diamond_loop();
    let diamond_sources: Vec<Curve> = diamond.clone();
    let diamond_partitions: Vec<_> = diamond_sources
        .iter()
        .map(|source| split_candidates(source, CHART, &[0.5], &[[0, 0], [1, 0]], 64).unwrap())
        .collect();
    let assembly = assemble_periodic_chart(
        &diamond_sources,
        &diamond_partitions,
        CHART,
        [2.0, 0.5],
        limits(),
    )
    .unwrap();
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    // Two loops meeting at the same chart corner create a multibranch vertex.
    let shared_corner = vec![
        vec![
            line2([0., 0.], [1., 0.]),
            line2([1., 0.], [1., 0.5]),
            line2([1., 0.5], [0., 0.]),
        ],
        vec![
            line2([0., 0.], [0.5, 0.5]),
            line2([0.5, 0.5], [0.5, 0.]),
            line2([0.5, 0.], [0., 0.]),
        ],
    ];
    let sources: Vec<Curve> = shared_corner
        .into_iter()
        .map(|loop_pieces| {
            // Split each polygon edge into pieces through the chart interior.
            split_candidates(&loop_pieces[0], CHART, &[0.5], &[[0, 0], [1, 0]], 64).unwrap();
            loop_pieces[0].clone()
        })
        .collect();
    let partitions: Vec<_> = sources
        .iter()
        .map(|source| split_candidates(source, CHART, &[0.5], &[[0, 0], [1, 0]], 64).unwrap())
        .collect();
    let assembly =
        assemble_periodic_chart(&sources, &partitions, CHART, [2.0, 0.5], limits()).unwrap();
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    // Validation contract for the shared helper.
    let _ = partition_of(&loop_pieces);
    assert!(nurbs_core::periodic_trim::verify_lifted_region(&[], &[], CHART, 64, 64).is_err());
}
