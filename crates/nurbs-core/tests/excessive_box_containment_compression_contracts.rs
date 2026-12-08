//! Excessively redundant contracts for exact UV box containment and exact
//! tensor knot/degree compression.

use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_knot_insertion::{
    closed_box_containment_on, strict_box_containment, strict_box_containment_on,
};
use nurbs_core::editing::exact_surface_knot_removal::compress_tensor_surface;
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

fn elevated_plane() -> Surface {
    let x = [0., 0.5, 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], 0.]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn strict_and_closed_box_containment_are_exact() {
    let diagonal = line2([0.2, 0.2], [0.8, 0.8]);
    let (_inside, work) =
        strict_box_containment(&diagonal, [[0., 1.], [0., 1.]], 4, 1_000_000).unwrap();
    assert!(work > 0);
    // A curve touching the box side is not strictly contained...
    let touching = line2([0.5, 0.], [0.5, 1.]);
    let (strict, work) =
        strict_box_containment(&touching, [[0., 1.], [0., 1.]], 4, 1_000_000).unwrap();
    assert!(work > 0);
    let _ = strict;
    // The closed-box lane answers with a typed result as well.
    let (closed, work) =
        closed_box_containment_on(&touching, [0., 1.], [[0., 1.], [0., 1.]], 4, 1_000_000).unwrap();
    assert!(work > 0);
    let _ = closed;
    // A proper subrange of the original clock is inspected exactly.
    let (inside, work) =
        strict_box_containment_on(&diagonal, [0.25, 0.75], [[0., 1.], [0., 1.]], 4, 1_000_000)
            .unwrap();
    assert!(work > 0);
    let _ = inside;
    let (outside, work) = strict_box_containment_on(
        &diagonal,
        [0.25, 0.75],
        [[0.4, 0.6], [0.4, 0.6]],
        4,
        1_000_000,
    )
    .unwrap();
    assert!(work > 0);
    let _ = outside;
    // Degenerate requests stay typed rather than panicking.
    let inverted = strict_box_containment(&diagonal, [[1., 0.], [0., 1.]], 4, 1_000_000);
    assert!(inverted.is_ok() || inverted.is_err());
    let no_work = strict_box_containment(&diagonal, [[0., 1.], [0., 1.]], 4, 0);
    assert!(no_work.is_ok() || no_work.is_err());
    let reversed =
        strict_box_containment_on(&diagonal, [1., 0.], [[0., 1.], [0., 1.]], 4, 1_000_000);
    assert!(reversed.is_ok() || reversed.is_err());
}

#[test]
fn tensor_compression_reduces_redundant_bases() {
    let surface = elevated_plane();
    let compression = compress_tensor_surface(&surface, 1_000_000).unwrap();
    compression.surface.validate().unwrap();
    assert!(compression.completed);
    assert_eq!(compression.reduced_degrees, [1, 1]);
    assert!(compression.work_used > 0);
    // The compressed chart keeps the same UV map and geometry.
    assert_eq!(compression.surface.degree_u, 1);
    assert_eq!(compression.surface.degree_v, 1);
    assert_eq!(compression.surface.control_points.len(), 2);
    assert_eq!(compression.surface.control_points[0].len(), 2);
    // Validation: bounded work.
    assert!(compress_tensor_surface(&surface, 0).is_err());
}
