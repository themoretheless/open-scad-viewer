//! Excessively redundant contracts for weighted periodic chart assembly from
//! lifted UV sources and their seam partitions, plus weighted winding reports.
//!
//! The assembly either publishes a weighted graph/calibration with preserved
//! winding and a winding report for a query point, or refuses atomically with
//! an explicit reason; it never emits a partial graph.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{
    ChartAssemblyLimits, assemble_weighted_periodic_chart, inspect_weighted_winding,
    split_candidates,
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

#[test]
fn weighted_assembly_is_atomic_and_winding_is_reportable() {
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let partition = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    assert_eq!(partition.pieces.len(), 2);
    let sources = [source.clone()];
    let partitions = [partition];
    let assembly =
        assemble_weighted_periodic_chart(&sources, &partitions, CHART, [0.5, 0.5], limits())
            .unwrap();
    assert!(!assembly.winding_preserved || assembly.graph.is_some() || assembly.reason.is_some());
    if let Some(graph) = &assembly.graph {
        assert!(!graph.edges.is_empty());
        let report = inspect_weighted_winding(graph, CHART, [0.5, 0.5], 1e-6, 64, 10_000).unwrap();
        assert!(!report.images.is_empty());
        assert!(
            report.reason != nurbs_core::periodic_trim::PeriodicWindingReason::ImageBudget
                || report.required_images.is_some()
        );
        if let Some(winding) = report.winding {
            assert!(winding.abs() <= 8, "winding {winding}");
        }
    } else {
        assert!(assembly.reason.is_some());
    }
    // Invalid limits and out-of-chart queries are typed errors.
    let invalid = ChartAssemblyLimits {
        max_segments: 0,
        ..limits()
    };
    assert!(
        assemble_weighted_periodic_chart(&sources, &partitions, CHART, [0.5, 0.5], invalid)
            .is_err()
    );
    // A partition with a mismatched count is refused.
    let empty: [nurbs_core::periodic_trim::Report; 0] = [];
    let err = assemble_weighted_periodic_chart(&sources, &empty, CHART, [0.5, 0.5], limits());
    assert!(err.is_err() || err.unwrap().reason.is_some());
}
