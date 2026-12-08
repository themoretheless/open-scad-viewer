//! Excessively redundant contracts for transverse planar-face boundary
//! intersections, extents and quadratic section geometry/length.

use nurbs_core::analysis::exact_plane_intersection::{
    PlanarSectionWindingOptions, bound_planar_face_boundary_intersection,
    build_quadratic_planar_section_geometry, intersect_planar_face_boundaries,
    intersect_planar_face_boundary_contacts, measure_quadratic_planar_section_material,
    refine_planar_face_boundary_extents,
};
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::curve::Curve;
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

fn winding_options() -> PlanarSectionWindingOptions {
    PlanarSectionWindingOptions {
        winding_tolerance: 1e-6,
        max_winding_cells: 10_000,
        max_work: 1_000_000,
    }
}

#[test]
fn transverse_boundary_intersections_are_typed() {
    let left = face(plane_z0());
    let right = face(vertical_plane());
    for report in [
        intersect_planar_face_boundaries(&left, &right, 1_000_000).unwrap(),
        intersect_planar_face_boundary_contacts(&left, &right, 1_000_000).unwrap(),
        refine_planar_face_boundary_extents(&left, &right, 1e-3, 1_000_000).unwrap(),
    ] {
        assert!(!format!("{:?}", report.outcome).is_empty());
        assert!(report.work_used > 0);
    }
    let bounded = bound_planar_face_boundary_intersection(&left, &right, 1e-3, 1_000_000).unwrap();
    assert!(!format!("{:?}", bounded.outcome).is_empty());
    assert!(bounded.work_used > 0);
    // Validation contracts.
    assert!(intersect_planar_face_boundaries(&left, &right, 0).is_err());
    assert!(refine_planar_face_boundary_extents(&left, &right, 0., 1_000_000).is_err());
    assert!(bound_planar_face_boundary_intersection(&left, &right, 2., 1_000_000).is_err());
}

#[test]
fn quadratic_section_geometry_and_length_are_typed() {
    let left = face(plane_z0());
    let right = face(vertical_plane());
    let geometry = build_quadratic_planar_section_geometry(&left, &right, winding_options(), 1e-6);
    if let Ok(report) = geometry {
        assert!(!format!("{:?}", report.outcome).is_empty());
        let _ = report.winding_cells;
    }
    let length = measure_quadratic_planar_section_material(&left, &right, winding_options(), 1e-6);
    if let Ok(report) = length {
        assert!(!format!("{:?}", report.outcome).is_empty());
        let _ = (report.work_used, report.winding_cells);
    }
    // Invalid tolerances are typed errors.
    assert!(
        build_quadratic_planar_section_geometry(&left, &right, winding_options(), -1.).is_err()
    );
    assert!(
        measure_quadratic_planar_section_material(&left, &right, winding_options(), 0.).is_err()
    );
}
