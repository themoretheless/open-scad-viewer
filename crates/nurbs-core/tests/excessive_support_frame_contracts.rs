//! Excessively redundant contracts for conservative whole-support frames:
//! oriented normal boxes, exact wall distances and plane inverses.

use num_rational::BigRational as Q;
use nurbs_core::construct::surfaces::original_graph_transition::{
    Budget, convex_uv_strict_contains, frame_distance_at_least, opposed_normal_chords_excluded,
    oriented_unit_normal_box, polynomial_plane_point, polynomial_support_frame,
};
use nurbs_core::surface::Surface;

fn q(value: f64) -> Q {
    Q::from_float(value).unwrap()
}

fn budget() -> Budget {
    Budget::new(1_000_000).unwrap()
}

fn plane(z: f64) -> Surface {
    let points = [[0., 0., z], [0., 1., z], [1., 0., z], [1., 1., z]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![points[0].to_vec(), points[1].to_vec()],
            vec![points[2].to_vec(), points[3].to_vec()],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn support_frames_publish_bounds_and_normals() {
    let flat = polynomial_support_frame(&plane(0.), false, &mut budget()).unwrap();
    let bounds = flat.bounds();
    assert_eq!(bounds[2][0], Q::from_integer(0.into()));
    assert_eq!(bounds[2][1], Q::from_integer(0.into()));
    let normal = flat.normal().expect("plane normal cone");
    assert!(normal[2][0] > 0.999 && normal[2][1] == 1.);
    // Reversed orientation flips the published cone.
    let reversed = polynomial_support_frame(&plane(0.), true, &mut budget()).unwrap();
    let flipped = reversed.normal().unwrap()[2];
    assert!(flipped[0] == -1. && flipped[1] < -0.999);
    // A raised plane keeps its own box level.
    let high = polynomial_support_frame(&plane(2.), false, &mut budget()).unwrap();
    assert_eq!(high.bounds()[2][0], Q::from_integer(2.into()));
    // Exact wall distance between the parallel supports.
    let mut work = budget();
    assert!(frame_distance_at_least(&flat, &high, &q(1.), &mut work).unwrap());
    assert!(!frame_distance_at_least(&flat, &high, &q(3.), &mut budget()).unwrap());
    assert!(frame_distance_at_least(&flat, &high, &q(0.), &mut budget()).is_err());
    // A rational non-Bezier support is refused before any frame work.
    let mut rational = plane(0.);
    rational.weights[0][0] = 2.;
    assert!(polynomial_support_frame(&rational, false, &mut budget()).is_err());
    let mut periodic = plane(0.);
    periodic.periodic_u = true;
    periodic.knots_u = vec![-1., 0., 1., 2.];
    assert!(polynomial_support_frame(&periodic, false, &mut budget()).is_err());
    // A zero work allowance never enlarges a frame beyond its actual work.
    if let Ok(mut empty) = Budget::new(0) {
        assert!(polynomial_support_frame(&plane(0.), false, &mut empty).is_err());
    }
}

#[test]
fn normal_boxes_and_plane_inverse_are_conservative() {
    // Unit-normal enclosure keeps the guaranteed axis direction.
    let box_ = oriented_unit_normal_box([[0., 0.], [0., 0.], [1., 1.]], false)
        .unwrap()
        .unwrap();
    assert!(box_[2][0] > 0.999 && box_[2][1] == 1.);
    assert!(
        oriented_unit_normal_box([[0., 0.], [0., 0.], [0., 0.]], false)
            .unwrap()
            .is_none()
    );
    assert!(oriented_unit_normal_box([[2., 1.], [0., 0.], [0., 0.]], false).is_err());
    // Opposed normal chords are excluded when a shared cap dominates.
    let up = [[0., 0.], [0., 0.], [1., 1.]];
    let down = [[0., 0.], [0., 0.], [-1., -1.]];
    assert!(opposed_normal_chords_excluded(up, up, 0.1).unwrap());
    assert!(!opposed_normal_chords_excluded(up, down, 0.1).unwrap());
    assert!(opposed_normal_chords_excluded(up, down, 0.75).is_err());
    // Exact inverse on an affine plane support.
    let square = plane(0.);
    let inverse = polynomial_plane_point(&square, 2, [q(0.5), q(0.5), q(0.)], &mut budget())
        .unwrap()
        .expect("plane inverse");
    assert_eq!(inverse, [q(0.5), q(0.5)]);
    assert!(
        polynomial_plane_point(&square, 2, [q(0.5), q(0.5), q(1.)], &mut budget())
            .unwrap()
            .is_none()
    );
    assert!(polynomial_plane_point(&square, 3, [q(0.), q(0.), q(0.)], &mut budget()).is_err());
    // Strict convex UV containment.
    let lines = [
        [[q(0.), q(0.)], [q(1.), q(0.)]],
        [[q(1.), q(0.)], [q(1.), q(1.)]],
        [[q(1.), q(1.)], [q(0.), q(1.)]],
        [[q(0.), q(1.)], [q(0.), q(0.)]],
    ];
    assert!(convex_uv_strict_contains(&lines, &[q(0.5), q(0.5)], &mut budget()).unwrap());
    assert!(!convex_uv_strict_contains(&lines, &[q(2.), q(2.)], &mut budget()).unwrap());
    assert!(convex_uv_strict_contains(&lines[..2], &[q(0.5), q(0.5)], &mut budget()).is_err());
}
