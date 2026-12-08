//! Excessively redundant contracts for periodic chart winding admission:
//! anchor transfer, tolerance-qualified approximated chart assembly and
//! supporting-surface admission.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{
    AnchorLimits, ApproximateChartLimits, ChartAssemblyLimits, IsotopyLimits, SurfaceChartLimits,
    SurfaceCorrespondenceLimits, SurfaceUvLimits, assemble_approximated_chart, assemble_on_surface,
    inspect_connectivity, split_candidates, verify_anchor_winding,
};
use nurbs_core::surface::Surface;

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

fn periodic_sheet() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 4],
        control_points: [[0., 0.], [1., 0.], [0., 1.], [0., 0.]]
            .into_iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn isotopy_limits() -> IsotopyLimits {
    IsotopyLimits {
        tolerance_uv: 1e-6,
        max_deviation_cells: 10_000,
        max_jet_cells: 256,
        max_pairs: 10_000,
    }
}

#[test]
fn anchor_transfer_and_approximate_assembly_are_all_or_nothing() {
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let partition = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let sources = [source];
    let partitions = [partition];
    let anchor = [0.5, 0.5];
    // Anchor winding admission either certifies or refuses explicitly.
    let transfer = verify_anchor_winding(
        &sources,
        &partitions,
        CHART,
        anchor,
        AnchorLimits {
            isotopy: isotopy_limits(),
            tolerance_uv: 1e-6,
            max_images: 64,
            max_cells: 10_000,
            max_checks: 10_000,
        },
    )
    .unwrap();
    assert!(
        transfer.winding.is_some()
            || transfer.reason.is_some()
            || !transfer.isotopy.periodic_isotopy_preserved
    );
    // Approximate assembly publishes a graph only after all checks.
    let assembly = assemble_approximated_chart(
        &sources,
        &partitions,
        CHART,
        anchor,
        ApproximateChartLimits {
            isotopy: isotopy_limits(),
            max_edges: 64,
            max_images: 64,
            max_cells: 10_000,
            max_checks: 10_000,
            tolerance_uv: 1e-6,
        },
    )
    .unwrap();
    if assembly.graph.is_none() {
        assert!(assembly.reason.is_some());
    }
    if assembly.candidate_winding_preserved {
        assert!(assembly.reason.is_none());
    }
    // Connectivity inspection over the same partition window.
    let report = inspect_connectivity(&partitions[0], CHART, Some([0, 0]), 256).unwrap();
    assert_eq!(report.links.len(), report.expected_links);
}

#[test]
fn surface_chart_admission_is_typed() {
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let partition = split_candidates(&source, CHART, &[0.5], &[[0, 0], [1, 0]], 4).unwrap();
    let surface = periodic_sheet();
    let sources = [source];
    let partitions = [partition];
    let assembly = assemble_on_surface(
        &surface,
        &sources,
        &partitions,
        CHART,
        [true, false],
        [0.5, 0.5],
        SurfaceChartLimits {
            correspondence: SurfaceCorrespondenceLimits {
                tolerance_uv: 1e-6,
                tolerance_world: 1e-6,
                max_rectangles: 256,
                max_deviation_cells: 10_000,
            },
            uv: SurfaceUvLimits::Exact(ChartAssemblyLimits {
                max_segments: 64,
                max_links: 64,
                max_edges: 64,
                max_images: 64,
                max_cells: 10_000,
                tolerance_uv: 1e-6,
            }),
        },
    )
    .unwrap();
    assert!(
        assembly.status == nurbs_core::periodic_trim::SurfaceChartStatus::Admitted
            || assembly.reason.is_some()
    );
    if assembly.graph().is_some() {
        assert_eq!(
            assembly.status,
            nurbs_core::periodic_trim::SurfaceChartStatus::Admitted
        );
    }
    // A nonwrapped axis request must not be admitted.
    let assembly = assemble_on_surface(
        &surface,
        &sources,
        &partitions,
        CHART,
        [false, false],
        [0.5, 0.5],
        SurfaceChartLimits {
            correspondence: SurfaceCorrespondenceLimits {
                tolerance_uv: 1e-6,
                tolerance_world: 1e-6,
                max_rectangles: 256,
                max_deviation_cells: 10_000,
            },
            uv: SurfaceUvLimits::Exact(ChartAssemblyLimits {
                max_segments: 64,
                max_links: 64,
                max_edges: 64,
                max_images: 64,
                max_cells: 10_000,
                tolerance_uv: 1e-6,
            }),
        },
    )
    .unwrap();
    assert_ne!(
        assembly.status,
        nurbs_core::periodic_trim::SurfaceChartStatus::Admitted
    );
}
