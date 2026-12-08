//! Excessively redundant contracts for weighted, coherent and projective
//! periodic chart assemblies with integer boundary multiplicity.

use nurbs_core::curve::Curve;
use nurbs_core::periodic_trim::{
    ApproximateChartLimits, ChartAssemblyLimits, IsotopyLimits, assemble_coherent_weighted_chart,
    assemble_projective_coherent_weighted_chart, assemble_weighted_periodic_chart,
    split_candidates, verify_projective_partition_homotopy,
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

fn assembly_limits() -> ChartAssemblyLimits {
    ChartAssemblyLimits {
        max_segments: 64,
        max_links: 64,
        max_edges: 64,
        max_images: 64,
        max_cells: 10_000,
        tolerance_uv: 1e-6,
    }
}

fn approximate_limits() -> ApproximateChartLimits {
    ApproximateChartLimits {
        isotopy: IsotopyLimits {
            tolerance_uv: 1e-6,
            max_deviation_cells: 10_000,
            max_jet_cells: 256,
            max_pairs: 10_000,
        },
        max_edges: 64,
        max_images: 64,
        max_cells: 10_000,
        max_checks: 10_000,
        tolerance_uv: 1e-6,
    }
}

#[test]
fn weighted_and_coherent_assemblies_are_typed() {
    let first = line2([-0.5, 0.5], [0.5, 0.5]);
    let second = first.clone();
    let first_partition = split_candidates(&first, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let second_partition = split_candidates(&second, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let sources = [first.clone(), second.clone()];
    let partitions = [first_partition.clone(), second_partition.clone()];
    // Exact integer-multiplicity weighted assembly.
    let weighted = assemble_weighted_periodic_chart(
        &sources,
        &partitions,
        CHART,
        [0.5, 0.5],
        assembly_limits(),
    )
    .unwrap();
    let _ = weighted.source_region;
    let _ = weighted.winding_preserved;
    let _ = weighted.calibration;
    assert!(weighted.reason.is_some() || weighted.graph.is_some());
    if let Some(graph) = &weighted.graph {
        assert!(graph.original_edges >= 1);
        assert!(graph.expanded_edges >= graph.original_edges);
    }
    // Coherent copy-identity assembly shares the same typed contract.
    let coherent = assemble_coherent_weighted_chart(
        &sources,
        &partitions,
        CHART,
        [0.5, 0.5],
        approximate_limits(),
    )
    .unwrap();
    assert!(
        coherent.reason.is_some()
            || coherent.graph.is_some()
            || coherent.candidate_winding_preserved
    );
    // Validation contracts.
    assert!(
        assemble_weighted_periodic_chart(
            &sources,
            &partitions[..1],
            CHART,
            [0.5, 0.5],
            assembly_limits(),
        )
        .is_err()
    );
}

#[test]
fn projective_coherent_assembly_replays_aliases() {
    let first = line2([-0.5, 0.5], [0.5, 0.5]);
    let second = first.clone();
    let first_partition = split_candidates(&first, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let second_partition = split_candidates(&second, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let homotopy = verify_projective_partition_homotopy(
        &first,
        &second,
        &first_partition,
        &second_partition,
        [1., 1.],
        false,
        1_000_000,
    )
    .unwrap();
    if let Some(homotopy) = homotopy {
        let sources = [first, second];
        let partitions = [first_partition, second_partition];
        let projective = assemble_projective_coherent_weighted_chart(
            &sources,
            &partitions,
            &[homotopy],
            CHART,
            [0.5, 0.5],
            approximate_limits(),
            1_000_000,
        )
        .unwrap();
        assert_eq!(projective.correspondence.correspondences().len(), 1);
        assert!(projective.correspondence.correspondence_work() > 0);
        assert!(
            projective.assembly.reason.is_some()
                || projective.assembly.graph.is_some()
                || projective.assembly.candidate_winding_preserved
        );
    }
}
