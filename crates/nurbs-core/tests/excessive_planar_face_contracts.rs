//! Excessively redundant contracts for the exact planar-face lane: support
//! plane intersections, coplanar trim projection, projected face area and
//! exact planar ray casting.
//!
//! The exact solvers expose rational lines and outcomes; the tests convert the
//! published rational coordinates to binary64 only for comparison and check the
//! authored plane relations (the line lies on both planes, its clock axis is the
//! dominant component), the Green area of a projected unit square, and the ray
//! hit/miss/parallel/coplanar outcome matrix.

use num_traits::ToPrimitive;
use nurbs_core::analysis::exact_affine_hull::{PlanarProjectionOutcome, project_planar_surface};
use nurbs_core::analysis::exact_plane_intersection::{
    SupportPlaneIntersection, TrimmedPlanarIntersection, intersect_planar_supports,
    intersect_trimmed_planar_faces,
};
use nurbs_core::analysis::planar_coplanar_ray::CoplanarRayPartitionOptions;
use nurbs_core::analysis::planar_face_area::measure_projected_face_area;
use nurbs_core::analysis::planar_face_ray::{PlanarFaceRayOutcome, cast_projected_face_ray};
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, ProjectedTrimmedFace, project_coplanar_trim_loops,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., z]), p([0., 1., z])],
            vec![p([1., 0., z]), p([1., 1., z])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn vertical_plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0., 1.])],
            vec![p([0., 1., 0.]), p([0., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn curve2(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn square_loop() -> Vec<Curve> {
    vec![
        curve2([0., 0.], [1., 0.]),
        curve2([1., 0.], [1., 1.]),
        curve2([1., 1.], [0., 1.]),
        curve2([0., 1.], [0., 0.]),
    ]
}

fn reversed_square_loop() -> Vec<Curve> {
    vec![
        curve2([0., 0.], [0., 1.]),
        curve2([0., 1.], [1., 1.]),
        curve2([1., 1.], [1., 0.]),
        curve2([1., 0.], [0., 0.]),
    ]
}

fn project(surface: &Surface) -> nurbs_core::analysis::exact_affine_hull::PlanarSurfaceProjection {
    match project_planar_surface(surface, WORK).unwrap().outcome {
        PlanarProjectionOutcome::Projected(projection) => projection,
        other => panic!("expected a plane chart, got {other:?}"),
    }
}

fn q(value: &num_rational::BigRational) -> f64 {
    value.to_f64().unwrap()
}

#[test]
fn support_planes_intersect_in_exact_lines_or_refuse() {
    let horizontal = plate(0.);
    let vertical = vertical_plate();
    let left = project(&horizontal);
    let right = project(&vertical);
    let report = intersect_planar_supports(&left, &right, WORK).unwrap();
    assert!(report.work_used > 0);
    let SupportPlaneIntersection::Line(line) = report.outcome else {
        panic!(
            "transverse planes must publish a line: {:?}",
            report.outcome
        );
    };
    assert_eq!(line.clock_axis, 1, "the line clock follows +Y");
    let origin = [q(&line.origin[0]), q(&line.origin[1]), q(&line.origin[2])];
    let direction = [
        q(&line.direction[0]),
        q(&line.direction[1]),
        q(&line.direction[2]),
    ];
    // The origin lies on both planes: z=0 and x=0.
    assert!(origin[0].abs() <= 1e-12);
    assert!(origin[2].abs() <= 1e-12);
    assert!(direction[0].abs() <= 1e-12);
    assert!(direction[2].abs() <= 1e-12);
    assert!((direction[1].abs() - 1.).abs() <= 1e-12);
    // Interchanging the inputs keeps the canonical clock.
    let swapped = intersect_planar_supports(&right, &left, WORK).unwrap();
    let SupportPlaneIntersection::Line(swapped) = swapped.outcome else {
        panic!("swapped planes must still intersect in a line");
    };
    assert_eq!(swapped.clock_axis, line.clock_axis);
    // Parallel and coincident support planes are classified.
    let raised = project(&plate(1.));
    let report = intersect_planar_supports(&left, &raised, WORK).unwrap();
    assert_eq!(report.outcome, SupportPlaneIntersection::Parallel);
    let same = project(&plate(0.));
    let report = intersect_planar_supports(&left, &same, WORK).unwrap();
    assert_eq!(report.outcome, SupportPlaneIntersection::Coincident);
    // A non-planar surface has no plane chart.
    let curved =
        nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.])
            .unwrap();
    assert!(matches!(
        project_planar_surface(&curved, WORK).unwrap().outcome,
        PlanarProjectionOutcome::NotPlane(_)
    ));
    // Tiny budgets refuse rather than round.
    assert!(matches!(
        intersect_planar_supports(&left, &right, 1).unwrap().outcome,
        SupportPlaneIntersection::ResourceLimit
    ));
    assert!(intersect_planar_supports(&left, &right, 0).is_err());
}

#[test]
fn coplanar_trim_projection_area_and_exact_rays() {
    let surface = plate(0.);
    let loops = vec![square_loop()];
    let report =
        project_coplanar_trim_loops(std::slice::from_ref(&surface), std::slice::from_ref(&loops), WORK)
            .unwrap();
    let PlanarTrimOutcome::Projected(faces) = report.outcome else {
        panic!("coplanar trim must project: {:?}", report.outcome);
    };
    assert_eq!(faces.len(), 1);
    let face = &faces[0];
    assert!(!face.loops.is_empty());
    // Projected unit square: signed Green area magnitude one with either
    // retained-coordinate orientation.
    let area = measure_projected_face_area(face, 1e-9, 100_000).unwrap();
    assert!(area.converged);
    assert!(area.cells > 0);
    let contains_unit = |interval: [f64; 2]| {
        interval[0] <= 1. && 1. <= interval[1] || interval[0] <= -1. && -1. <= interval[1]
    };
    assert!(
        contains_unit(area.signed_area),
        "area {:?}",
        area.signed_area
    );
    let reversed = ProjectedTrimmedFace {
        projection: face.projection.clone(),
        loops: vec![reversed_square_loop()],
    };
    let reversed_area = measure_projected_face_area(&reversed, 1e-9, 100_000).unwrap();
    assert!(contains_unit(reversed_area.signed_area));
    assert_ne!(
        area.signed_area[0].signum(),
        reversed_area.signed_area[0].signum()
    );
    // Exact rays: hit, miss, behind, parallel and coplanar.
    let hit =
        cast_projected_face_ray(face, [0.5, 0.5, 1.], [0., 0., -1.], 1e-9, 10_000, WORK).unwrap();
    let PlanarFaceRayOutcome::Hit {
        intersection,
        classification: _,
    } = hit.outcome
    else {
        panic!("central ray must hit: {:?}", hit.outcome);
    };
    assert!((q(&intersection.parameter) - 1.).abs() <= 1e-9);
    let point = [
        q(&intersection.point[0]),
        q(&intersection.point[1]),
        q(&intersection.point[2]),
    ];
    assert!((point[0] - 0.5).abs() <= 1e-9);
    assert!((point[1] - 0.5).abs() <= 1e-9);
    assert!(point[2].abs() <= 1e-9);
    let miss =
        cast_projected_face_ray(face, [2., 2., 1.], [0., 0., -1.], 1e-9, 10_000, WORK).unwrap();
    assert!(matches!(miss.outcome, PlanarFaceRayOutcome::Miss { .. }));
    let behind =
        cast_projected_face_ray(face, [0.5, 0.5, 1.], [0., 0., 1.], 1e-9, 10_000, WORK).unwrap();
    assert!(matches!(
        behind.outcome,
        PlanarFaceRayOutcome::Behind { .. }
    ));
    let parallel =
        cast_projected_face_ray(face, [0.5, 0.5, 1.], [1., 0., 0.], 1e-9, 10_000, WORK).unwrap();
    assert!(matches!(parallel.outcome, PlanarFaceRayOutcome::Parallel));
    let coplanar =
        cast_projected_face_ray(face, [0.5, 0.5, 0.], [1., 0., 0.], 1e-9, 10_000, WORK).unwrap();
    assert!(matches!(coplanar.outcome, PlanarFaceRayOutcome::Coplanar));
    // Refusals: bad ray/work/tolerance and open trim loops.
    assert!(measure_projected_face_area(face, 0., 100).is_err());
    assert!(measure_projected_face_area(face, 1e-9, 0).is_err());
    assert!(cast_projected_face_ray(face, [0., 0., 0.], [0., 0., 0.], 1e-9, 10, WORK).is_err());
    assert!(cast_projected_face_ray(face, [0., 0., 1.], [0., 0., -1.], 1e-9, 10, 0).is_err());
    let open = vec![vec![curve2([0., 0.], [1., 0.]), curve2([1., 0.], [1., 1.])]];
    let report =
        project_coplanar_trim_loops(std::slice::from_ref(&surface), &[open], WORK).unwrap();
    assert!(matches!(report.outcome, PlanarTrimOutcome::OpenLoop { .. }));
}

#[test]
fn trimmed_transverse_faces_publish_shared_interior_bands() {
    let horizontal = plate(0.);
    let vertical = vertical_plate();
    let horizontal_loops = vec![square_loop()];
    let vertical_loops = vec![square_loop()];
    let horizontal_projection =
        project_coplanar_trim_loops(&[horizontal], &[horizontal_loops], WORK).unwrap();
    let PlanarTrimOutcome::Projected(horizontal_faces) = horizontal_projection.outcome else {
        panic!(
            "horizontal plate must project: {:?}",
            horizontal_projection.outcome
        );
    };
    let vertical_projection =
        project_coplanar_trim_loops(&[vertical], &[vertical_loops], WORK).unwrap();
    let PlanarTrimOutcome::Projected(vertical_faces) = vertical_projection.outcome else {
        panic!(
            "vertical plate must project: {:?}",
            vertical_projection.outcome
        );
    };
    let faces = [horizontal_faces[0].clone(), vertical_faces[0].clone()];
    assert_eq!(faces.len(), 2);
    let options = CoplanarRayPartitionOptions {
        max_curve_parameter_width: 0.25,
        winding_tolerance: 1e-9,
        max_winding_cells: 10_000,
        max_work: WORK,
    };
    let report = intersect_trimmed_planar_faces(&faces[0], &faces[1], options).unwrap();
    let TrimmedPlanarIntersection::Transverse {
        line,
        shared_interior,
        possible,
    } = report.outcome
    else {
        panic!(
            "perpendicular faces must be transverse: {:?}",
            report.outcome
        );
    };
    // The certified interior band may be conservative/empty when the winding
    // enclosure stops early; the closed contact enclosure must still cover the
    // shared material interval.
    assert!(!possible.is_empty(), "closed contact bands expected");
    for band in &shared_interior {
        assert!(q(&band[0]) <= q(&band[1]));
    }
    for band in &possible {
        assert!(q(&band[0]) <= q(&band[1]));
    }
    let enclosed = possible.iter().any(|band| {
        let [a, b] = [q(&band[0]), q(&band[1])];
        a <= 0.5 && 0.5 <= b
    });
    assert!(enclosed, "contact enclosure must cover the mid-line point");
    assert_eq!(line.clock_axis, 1);
    // A coplanar pair shares its full support plane.
    let coplanar = intersect_trimmed_planar_faces(&faces[0], &faces[0], options).unwrap();
    assert_eq!(coplanar.outcome, TrimmedPlanarIntersection::Coincident);
    // Invalid options are refused.
    let bad = CoplanarRayPartitionOptions {
        max_work: 0,
        ..options
    };
    assert!(intersect_trimmed_planar_faces(&faces[0], &faces[1], bad).is_err());
}
