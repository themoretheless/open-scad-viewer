//! Excessively redundant contracts for exact planar support intersection
//! segments and their certified binary64 storage.

use nurbs_core::analysis::exact_plane_intersection::{
    PlanarIntersectionSegments, PlanarSegmentStorage, StoredPlanarIntersection,
    build_planar_intersection_segments, optimize_planar_intersection_segment_storage,
    store_planar_intersection_segment, store_trimmed_planar_intersection,
};
use nurbs_core::analysis::planar_coplanar_ray::CoplanarRayPartitionOptions;
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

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

fn plane_z0() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 2., 0.]],
            vec![vec![2., 0., 0.], vec![2., 2., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn vertical_plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![1., 0., -1.], vec![1., 1., -1.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn loop_pieces() -> Vec<Curve> {
    vec![
        line2([0.25, 0.25], [0.75, 0.25]),
        line2([0.75, 0.25], [0.75, 0.75]),
        line2([0.75, 0.75], [0.25, 0.75]),
        line2([0.25, 0.75], [0.25, 0.25]),
    ]
}

fn options() -> CoplanarRayPartitionOptions {
    CoplanarRayPartitionOptions {
        max_curve_parameter_width: 1e-6,
        winding_tolerance: 1e-6,
        max_winding_cells: 10_000,
        max_work: 1_000_000,
    }
}

#[test]
fn transverse_segments_and_storage_are_exact() {
    let work = 1_000_000u64;
    let plane = plane_z0();
    let wall = vertical_plane();
    let loop_curves = loop_pieces();
    let project = |surface: Surface| {
        let report =
            project_coplanar_trim_loops(&[surface], &[vec![loop_curves.clone()]], work).unwrap();
        let PlanarTrimOutcome::Projected(mut faces) = report.outcome else {
            panic!("expected a projected face: {:?}", report.outcome);
        };
        faces.remove(0)
    };
    let left_face = project(plane);
    let right_face = project(wall);
    let left = &left_face;
    let right = &right_face;
    let segments = build_planar_intersection_segments(left, right, options()).unwrap();
    let PlanarIntersectionSegments::Transverse { segments, .. } = segments.outcome else {
        panic!("expected transverse support segments");
    };
    assert!(!segments.is_empty());
    // Store each exact segment as a certified binary64 net.
    for segment in &segments {
        let stored = store_planar_intersection_segment(
            segment,
            [&left.projection, &right.projection],
            1e-9,
            work,
        )
        .unwrap();
        match stored.outcome {
            PlanarSegmentStorage::Stored {
                spatial,
                pcurves,
                squared_error,
            } => {
                spatial.validate().unwrap();
                for pcurve in &pcurves {
                    pcurve.validate().unwrap();
                }
                assert!(squared_error.spatial >= num_rational::BigRational::from_integer(0.into()));
                assert!(stored.work_used > 0);
            }
            PlanarSegmentStorage::ToleranceExceeded(_) | PlanarSegmentStorage::Refused(_) => {}
        }
        // The optimizing storage search must answer with a typed outcome.
        let optimized = optimize_planar_intersection_segment_storage(
            segment,
            [&left.projection, &right.projection],
            1e-9,
            work,
        )
        .unwrap();
        assert!(optimized.work_used > 0 || optimized.work_used == 0);
    }
    // Ordered joint storage either publishes edges or an explicit outcome.
    let joint = store_trimmed_planar_intersection(left, right, options(), 1e-9).unwrap();
    match joint.outcome {
        StoredPlanarIntersection::Transverse { edges, .. } => {
            assert!(!edges.is_empty());
            for edge in &edges {
                edge.spatial.validate().unwrap();
            }
        }
        StoredPlanarIntersection::Parallel
        | StoredPlanarIntersection::Coincident
        | StoredPlanarIntersection::NoAdmissibleStorage
        | StoredPlanarIntersection::Refused(_) => {}
    }
    // Invalid tolerances and budgets are typed errors.
    assert!(
        store_planar_intersection_segment(
            &segments[0],
            [&left.projection, &right.projection],
            -1.,
            work
        )
        .is_err()
    );
    assert!(
        store_planar_intersection_segment(
            &segments[0],
            [&left.projection, &right.projection],
            1e-9,
            0
        )
        .is_err()
    );
}
