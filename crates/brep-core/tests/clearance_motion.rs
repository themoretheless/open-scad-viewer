//! Pure translations with fixed orientation and a certified gap for the
//! complete path, including displacements inside a nonuniform rational span.
use brep_core::{
    Model, analytic,
    clearance::{Decision, translate},
    cuboid, transform,
};
use nurbs_core::{
    curve::Curve,
    primitives::{line, polyline},
};

fn at(m: &Model, x: f64, y: f64, z: f64) -> Model {
    transform::affine(
        m,
        [
            [1., 0., 0., x],
            [0., 1., 0., y],
            [0., 0., 1., z],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
#[test]
fn slide_through_both_trimmed_caps_keeps_occurrence_names() {
    let fixed = analytic::tube(2.5, 1.5, 8.).unwrap();
    let moving = at(&analytic::cylinder(1., 12.).unwrap(), 0.2, 0., -14.);
    let path = polyline(&[[0., 0., 2.], [0., 0., 14.], [0., 0., 27.]], false).unwrap();
    let r = translate(&moving, &fixed, &path, 0.29, 100000).unwrap();
    assert_eq!(r.decision, Decision::Clear, "{:?}", r.intervals);
    assert_eq!(r.intervals.len(), 2);
    assert!(
        r.intervals
            .iter()
            .all(|i| i.clearance.method == "radialEnvelope")
    );
    assert_eq!(r.translation_mm, [0., 0., 25.]);
    assert!(r.lower_mm.is_some_and(|x| x > 0.299999 && x <= 0.3 + 1e-13));
    assert_eq!(r.certified_until, Some(path.domain()[1]));
    let m = r.model.unwrap();
    assert_eq!(m.1.faces, moving.1.faces);
    assert_eq!(m.1.edges, moving.1.edges);
    assert_eq!(m.0, at(&moving, 0., 0., 25.).0);
    assert!(r.placement_error_mm < 1e-10);
}
#[test]
fn safe_endpoints_cannot_hide_a_mid_span_vertex_collision() {
    let fixed = cuboid([0.; 3], [1.; 3]).unwrap();
    let moving = at(&fixed, -4., 0., 0.);
    let path = line([10., 0., 0.], [18., 0., 0.]).unwrap();
    let r = translate(&moving, &fixed, &path, 0.1, 10000).unwrap();
    assert!(r.model.is_none() && r.lower_mm.is_none() && r.certified_until.is_none());
    assert_eq!(r.decision, Decision::VertexBelowMinimum);
    assert_eq!(r.intervals[0].vertex_parameter, Some(0.5));
    assert!(r.intervals[0].clearance.vertex_upper_mm.unwrap() < 1e-9);
    let path = polyline(&[[0.; 3], [0., 3., 0.], [8., 3., 0.], [8., 0., 0.]], false).unwrap();
    let ok = translate(&moving, &fixed, &path, 1.99, 1000).unwrap();
    assert_eq!(ok.decision, Decision::Clear);
    assert_eq!(ok.intervals.len(), 3);
    assert_eq!(ok.work_used, 6);
    let stopped = translate(&moving, &fixed, &path, 1.99, 4).unwrap();
    assert_eq!(stopped.decision, Decision::WorkLimit);
    assert!(stopped.model.is_none());
    assert_eq!(stopped.certified_until, Some(path.knots[3]));
    assert!(stopped.work_used <= 4);
}
#[test]
fn positive_rational_arch_is_covered_by_a_contiguous_proof() {
    let fixed = cuboid([0.; 3], [1.; 3]).unwrap();
    let moving = at(&fixed, -4., 0., 0.);
    let mut path = Curve {
        degree: 2,
        knots: vec![-2., -2., -2., 7., 7., 7.],
        control_points: vec![vec![0.; 3], vec![4., 8., 0.], vec![8., 0., 0.]],
        weights: vec![1., 0.75, 1.],
        periodic: false,
    };
    let r = translate(&moving, &fixed, &path, 0.9, 100000).unwrap();
    assert_eq!(r.decision, Decision::Clear, "{:?}", r.intervals);
    assert!(r.lower_mm.unwrap() >= 0.9);
    assert_eq!(r.domain, [-2., 7.]);
    assert_eq!(r.intervals[0].parameter[0], -2.);
    assert_eq!(r.certified_until, Some(7.));
    for pair in r.intervals.windows(2) {
        assert_eq!(pair[0].parameter[1], pair[1].parameter[0]);
    }
    // The middle pole is high but a tiny positive weight draws the
    // trajectory into the obstacle. Checking only the polyline is wrong.
    path.weights[1] = 0.001;
    let no = translate(&moving, &fixed, &path, 0.1, 100000).unwrap();
    assert_eq!(no.decision, Decision::VertexBelowMinimum);
    assert_eq!(no.intervals[0].vertex_parameter, Some(2.5));
    assert!(no.model.is_none());
    path.weights[1] = 0.;
    assert!(translate(&moving, &fixed, &path, 0.1, 100000).is_err());
}
