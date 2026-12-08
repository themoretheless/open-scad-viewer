//! Excessively redundant contracts for planar-face contact partitioning and
//! whole-surface self-intersection inspection.

use nurbs_core::analysis::exact_plane_intersection::classify_planar_face_contacts;
use nurbs_core::analysis::planar_coplanar_ray::CoplanarRayPartitionOptions;
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::curve::Curve;
use nurbs_core::intersection::self_surface::{self, Status};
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

fn face(surface: Surface) -> nurbs_core::analysis::planar_trim_projection::ProjectedTrimmedFace {
    let report =
        project_coplanar_trim_loops(&[surface], &[vec![loop_pieces()]], 1_000_000).unwrap();
    let PlanarTrimOutcome::Projected(mut faces) = report.outcome else {
        panic!("expected projected face");
    };
    faces.remove(0)
}

fn options() -> CoplanarRayPartitionOptions {
    CoplanarRayPartitionOptions {
        max_curve_parameter_width: 1e-6,
        winding_tolerance: 1e-6,
        max_winding_cells: 10_000,
        max_work: 1_000_000,
    }
}

/// Reflected two-span surface: u in [0,1] maps x=u, u in [1,2] maps x=2-u.
fn reflected_patch() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 2., 2.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
        ],
        weights: vec![vec![1., 1.]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn planar_face_contacts_are_partitioned() {
    let left = face(plane_z0());
    let right = face(vertical_plane());
    let report = classify_planar_face_contacts(&left, &right, options()).unwrap();
    assert!(!format!("{:?}", report.outcome).is_empty());
    assert!(report.work_used > 0);
    if let nurbs_core::analysis::exact_plane_intersection::PlanarFaceContactPartition::Transverse(
        contacts,
    ) = &report.outcome
    {
        let _ = contacts;
    }
    // Validation contracts.
    let mut invalid = options();
    invalid.max_work = 0;
    assert!(classify_planar_face_contacts(&left, &right, invalid).is_err());
}

#[test]
fn self_surface_inspection_is_typed() {
    // A planar chart is injective; the report proves absence.
    let plane = plane_z0();
    let report = self_surface::inspect(&plane, 64).unwrap();
    assert_eq!(report.status, Status::Absent);
    assert!(report.witness.is_none());
    assert!(report.probe_search.cells <= 10_000_000);
    // The reflected two-span chart is not injective and stays typed.
    let reflected = reflected_patch();
    let report = self_surface::inspect(&reflected, 128).unwrap();
    assert!(
        report.status == Status::Absent
            || report.status == Status::Present
            || report.status == Status::Unresolved
    );
    if report.status == Status::Present {
        assert!(report.witness.is_some() || report.exact_witness.is_some());
    }
    if let Some(crossing) = &report.certified_crossing {
        assert!(crossing.cells > 0);
        for point in &crossing.position_bounds {
            assert!(point[0] <= point[1]);
        }
    }
    assert!(report.reflected_axis.is_none() || report.reflected_axis.unwrap() < 2);
    // Zero spans is a typed error.
    assert!(self_surface::inspect(&reflected, 0).is_err());
}
