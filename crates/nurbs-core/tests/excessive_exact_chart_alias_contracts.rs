//! Excessively redundant contracts for exact source-chart assembly and
//! caller-proposed image alias compaction.

use nurbs_core::curve::Curve;
use nurbs_core::periodic_trim::{
    CandidateImageAlias, ChartAssemblyLimits, ChartBoundaryGraph, ChartEdge,
    assemble_exact_source_chart, compact_image_alias_candidates, split_candidates,
    verify_exact_partition_identity,
};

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

fn square_graph() -> ChartBoundaryGraph {
    let points = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let edges = (0..4)
        .map(|i| ChartEdge {
            curve: line2(points[i], points[(i + 1) % 4]),
            source: Some([0, i]),
        })
        .collect();
    ChartBoundaryGraph {
        edges,
        loops: vec![vec![0, 1, 2, 3]],
        connector_pairs: vec![],
    }
}

#[test]
fn exact_source_chart_assembly_is_all_or_nothing() {
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let partition = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let identity = verify_exact_partition_identity(&source, &partition, 1_000_000).unwrap();
    assert!(identity.is_some());
    let sources = [source];
    let partitions = [partition];
    // Zero windings preserve the exact partition identity without graph admission.
    let chart = assemble_exact_source_chart(
        &sources,
        &partitions,
        &[[0, 0]],
        CHART,
        [0.5, 0.5],
        limits(),
        1_000_000,
    )
    .unwrap();
    assert_eq!(chart.identities().len(), 1);
    assert_eq!(chart.chart(), CHART);
    assert!(chart.graph().is_none() || chart.reason().is_none());
    assert!(chart.reason().is_some() || chart.materialized_graph().is_some());
    // Nonzero source homology is refused before any graph publication.
    for windings in [[[1, 1]], [[1, -1]], [[-1, -1]]] {
        let refused = assemble_exact_source_chart(
            &sources,
            &partitions,
            &windings,
            CHART,
            [0.5, 0.5],
            limits(),
            1_000_000,
        )
        .unwrap();
        assert_eq!(refused.reason(), Some("nonzero-total-source-homology"));
        assert!(refused.graph().is_none());
        assert!(refused.identities().is_empty());
    }
    // Validation contracts.
    assert!(
        assemble_exact_source_chart(
            &sources,
            &partitions,
            &[[0, 0]],
            [[1., 0.], [0., 1.]],
            [0.5, 0.5],
            limits(),
            1_000_000,
        )
        .is_err()
    );
    let mut invalid = limits();
    invalid.max_edges = 0;
    assert!(
        assemble_exact_source_chart(
            &sources,
            &partitions,
            &[[0, 0]],
            CHART,
            [0.5, 0.5],
            invalid,
            1_000_000,
        )
        .is_err()
    );
    match assemble_exact_source_chart(
        &sources,
        &partitions,
        &[[0, 0]],
        CHART,
        [0.5, 0.5],
        limits(),
        0,
    ) {
        Ok(chart) => assert!(chart.graph().is_none()),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}

#[test]
fn image_alias_compaction_is_typed() {
    let graph = square_graph();
    // No aliases keeps the candidate geometry untouched or refuses explicitly.
    let compacted = compact_image_alias_candidates(&graph, &[]).unwrap();
    if let Some(compacted) = &compacted {
        assert!(!compacted.edges.is_empty());
        assert_eq!(compacted.original_edges, graph.edges.len());
        assert!(compacted.expanded_edges >= compacted.original_edges);
    }
    // A proposed image alias either compacts or refuses as data.
    for aliases in [
        vec![CandidateImageAlias {
            edges: [0, 1],
            orientation: 1,
        }],
        vec![CandidateImageAlias {
            edges: [0, 2],
            orientation: -1,
        }],
    ] {
        let result = compact_image_alias_candidates(&graph, &aliases).unwrap();
        if let Some(compacted) = result {
            assert!(!compacted.edges.is_empty());
            assert!(!compacted.loops.is_empty());
        }
    }
    // Out-of-range aliases are typed errors.
    assert!(
        compact_image_alias_candidates(
            &graph,
            &[CandidateImageAlias {
                edges: [0, 9],
                orientation: 1,
            }],
        )
        .is_err()
    );
    assert!(
        compact_image_alias_candidates(
            &graph,
            &[CandidateImageAlias {
                edges: [3, 3],
                orientation: 1,
            }],
        )
        .is_err()
    );
}
