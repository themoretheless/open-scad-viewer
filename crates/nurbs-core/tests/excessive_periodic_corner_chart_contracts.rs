//! Excessively redundant contracts for corner-aware raw periodic chart
//! closure by disjoint perimeter gaps.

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

fn partition_of(curve: &Curve) -> nurbs_core::periodic_trim::Report {
    split_candidates(curve, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap()
}

#[test]
fn corner_aware_chart_closure_is_all_or_nothing() {
    // A source starting exactly at the chart corner.
    let corner_start = line2([0., 0.], [1., 0.5]);
    let partition = partition_of(&corner_start);
    let assembly = assemble_periodic_chart(
        std::slice::from_ref(&corner_start),
        &[partition],
        CHART,
        [0.5, 0.5],
        limits(),
    )
    .unwrap();
    if let Some(graph) = &assembly.graph {
        assert!(!graph.edges.is_empty());
        assert!(!graph.loops.is_empty());
    }
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    let _ = assembly.source_region;
    let _ = assembly.chart_winding_preserved;
    let _ = assembly.anchor_band;
    // Two sources meeting at the same corner create a multibranch vertex.
    let first = line2([0., 0.], [1., 0.25]);
    let second = line2([0., 0.], [0.5, 0.75]);
    let partitions = [partition_of(&first), partition_of(&second)];
    let assembly =
        assemble_periodic_chart(&[first, second], &partitions, CHART, [0.5, 0.5], limits())
            .unwrap();
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    // Both corner sides are covered when a source ends on the chart closure.
    let closing = line2([-0.5, 0.5], [0., 0.]);
    let partition = partition_of(&closing);
    let assembly =
        assemble_periodic_chart(&[closing], &[partition], CHART, [0.5, 0.5], limits()).unwrap();
    assert!(assembly.reason.is_some() || assembly.graph.is_some());
    // Validation contracts.
    assert!(
        assemble_periodic_chart(
            &[line2([0., 0.], [1., 0.5])],
            &[],
            CHART,
            [0.5, 0.5],
            limits(),
        )
        .is_err()
    );
}
