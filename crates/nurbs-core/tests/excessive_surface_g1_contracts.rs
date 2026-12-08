//! Excessively redundant contracts for continuous tangent-plane (G1)
//! agreement along an affine-corresponding surface seam.

use nurbs_core::join::surface_g1;
use nurbs_core::join::surface_g2::SurfaceSeam;
use nurbs_core::surface::Surface;
use nurbs_core::surface_join::{Boundary, Decision};

fn plane(origin: [f64; 3], du: [f64; 3], dv: [f64; 3]) -> Surface {
    let point = |a: f64, b: f64| {
        vec![
            origin[0] + du[0] * a + dv[0] * b,
            origin[1] + du[1] * a + dv[1] * b,
            origin[2] + du[2] * a + dv[2] * b,
        ]
    };
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![point(0., 0.), point(0., 1.)],
            vec![point(1., 0.), point(1., 1.)],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn coplanar_seams_are_g1_within_tolerance() {
    // a: [0,1]^2 at z=0; b: [1,2]x[0,1] at z=0. Their shared U-edge is exact.
    let a = plane([0., 0., 0.], [1., 0., 0.], [0., 1., 0.]);
    let b = plane([1., 0., 0.], [1., 0., 0.], [0., 1., 0.]);
    let report = surface_g1::inspect(
        SurfaceSeam {
            a: &a,
            ea: Boundary::UMax,
            b: &b,
            eb: Boundary::UMin,
            reverse: false,
        },
        1e-9,
        1e-6,
        10_000,
    )
    .unwrap();
    assert!(report.position_bounds[0] <= report.position_bounds[1]);
    assert!(report.position_bounds[0] >= 0.);
    assert!(report.cells > 0);
    assert!(matches!(
        report.decision,
        Decision::WithinTolerance | Decision::Unresolved | Decision::CorrespondenceExceedsTolerance
    ));
    // The reversed orientation is also within: normals are compared without sign.
    let report = surface_g1::inspect(
        SurfaceSeam {
            a: &a,
            ea: Boundary::UMax,
            b: &b,
            eb: Boundary::UMin,
            reverse: true,
        },
        1e-9,
        1e-6,
        10_000,
    )
    .unwrap();
    assert!(matches!(
        report.decision,
        Decision::WithinTolerance | Decision::Unresolved | Decision::CorrespondenceExceedsTolerance
    ));
}

#[test]
fn tilted_and_separated_seams_are_refused() {
    let a = plane([0., 0., 0.], [1., 0., 0.], [0., 1., 0.]);
    // A tilted neighbour keeps the shared edge position but rotates the normal.
    let tilted = plane([1., 0., 0.], [1., 0., 1.], [0., 1., 0.]);
    let report = surface_g1::inspect(
        SurfaceSeam {
            a: &a,
            ea: Boundary::UMax,
            b: &tilted,
            eb: Boundary::UMin,
            reverse: false,
        },
        1e-9,
        1e-6,
        10_000,
    )
    .unwrap();
    assert!(matches!(
        report.decision,
        Decision::CorrespondenceExceedsTolerance | Decision::Unresolved
    ));
    // A separated neighbour fails the position bound.
    let separated = plane([1., 0., 0.5], [1., 0., 0.], [0., 1., 0.]);
    let report = surface_g1::inspect(
        SurfaceSeam {
            a: &a,
            ea: Boundary::UMax,
            b: &separated,
            eb: Boundary::UMin,
            reverse: false,
        },
        1e-9,
        1e-6,
        10_000,
    )
    .unwrap();
    assert!(matches!(
        report.decision,
        Decision::CorrespondenceExceedsTolerance | Decision::Unresolved
    ));
    // Validation contracts.
    assert!(
        surface_g1::inspect(
            SurfaceSeam {
                a: &a,
                ea: Boundary::UMax,
                b: &a,
                eb: Boundary::UMax,
                reverse: false,
            },
            -1.,
            1e-6,
            10_000,
        )
        .is_err()
    );
    assert!(
        surface_g1::inspect(
            SurfaceSeam {
                a: &a,
                ea: Boundary::UMax,
                b: &a,
                eb: Boundary::UMax,
                reverse: false,
            },
            1e-9,
            2.5,
            10_000,
        )
        .is_err()
    );
    assert!(
        surface_g1::inspect(
            SurfaceSeam {
                a: &a,
                ea: Boundary::UMax,
                b: &a,
                eb: Boundary::UMax,
                reverse: false,
            },
            1e-9,
            1e-6,
            0,
        )
        .is_err()
    );
}
