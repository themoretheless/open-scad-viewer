//! Excessively redundant contracts for bounded differential-field admission
//! and free-form/Barr deformations.
//!
//! Differential fields are accepted only with a continuous error bound, so the
//! tests check stored pieces against independent numeric jets inside the
//! published error and verify atomic refusals for rational/non-representable
//! inputs. Deformations are checked against their analytic FFD/twist/taper laws
//! (identity lattice, corner displacement, rotation and scale factors).

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::bounded_differential;
use nurbs_core::editing::bounded_surface_differential;
use nurbs_core::editing::deform::{FfdLattice, barr_taper, barr_twist};
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn parabola() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn slope() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 1.]), p([1., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn rational_circle() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![p([2., 0., 0.]), p([2., 2., 0.]), p([0., 2., 0.])],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn bounded_curve_differentials_publish_error_enclosures() {
    let parabola = parabola();
    let derivative = bounded_differential::curve(
        &parabola,
        bounded_differential::Field::Derivative(1),
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(derivative.refusal.is_none());
    let pieces = derivative.pieces.expect("derivative pieces");
    let errors = derivative.error_upper.clone().expect("error bounds");
    assert_eq!(pieces.len(), errors.len());
    for (piece, error) in pieces.iter().zip(&errors) {
        piece.validate().unwrap();
        for step in 0..=32 {
            let t = step as f64 / 32.;
            let numeric = parabola.evaluate(t).unwrap().d1.unwrap();
            let stored = piece.evaluate(t).unwrap().point;
            let deviation =
                ((stored[0] - numeric[0]).powi(2) + (stored[1] - numeric[1]).powi(2)).sqrt();
            assert!(
                deviation <= error + 1e-12,
                "derivative deviation {deviation}"
            );
        }
    }
    // Squared speed of a line is constant and accepted.
    let line = line3([0., 0., 0.], [2., 3., 1.]);
    let speed =
        bounded_differential::curve(&line, bounded_differential::Field::SquaredSpeed, 1e-6, WORK)
            .unwrap();
    assert!(speed.refusal.is_none());
    for piece in speed.pieces.unwrap() {
        let value = piece.evaluate(0.5).unwrap().point[0];
        assert!((value - 14.).abs() <= 1e-6);
    }
    // A rational source either refuses atomically or publishes pieces whose
    // continuous error admits the requested bound.
    let circle = rational_circle();
    let report = bounded_differential::curve(
        &circle,
        bounded_differential::Field::Derivative(1),
        1e-3,
        WORK,
    )
    .unwrap();
    if report.refusal.is_none() {
        let errors = report.error_upper.clone().expect("error bounds");
        assert!(errors.iter().all(|error| *error <= 1e-3));
        assert!(!report.pieces.unwrap().is_empty());
    } else {
        assert!(report.pieces.is_none());
    }
    // Validation refusals.
    assert!(
        bounded_differential::curve(&line, bounded_differential::Field::Derivative(1), 0., WORK)
            .is_err()
    );
    assert!(
        bounded_differential::curve(&line, bounded_differential::Field::Derivative(1), 1e-3, 0)
            .is_err()
    );
    let _ = bounded_differential::torsion(&line3([0., 0., 0.], [1., 0., 0.]), 1e-3, WORK).unwrap();
}

#[test]
fn bounded_surface_differentials_match_the_affine_jets() {
    let surface = plate();
    let partial = bounded_surface_differential::surface(
        &surface,
        bounded_surface_differential::Field::Partial(Axis::U),
        1e-6,
        WORK,
    )
    .unwrap();
    assert!(partial.refusal.is_none());
    let patches = partial.patches.expect("partial patches");
    let errors = partial.error_upper.clone().expect("partial error bounds");
    assert_eq!(patches.len(), errors.len());
    for (patch, error) in patches.iter().zip(&errors) {
        patch.validate().unwrap();
        for i in 0..=4 {
            for j in 0..=4 {
                let u = i as f64 / 4.;
                let v = j as f64 / 4.;
                let value = patch.evaluate(u, v).unwrap().point;
                assert!((value[0] - 1.).abs() <= error + 1e-12);
                assert!(value[1].abs() <= error + 1e-12);
                assert!(value[2].abs() <= error + 1e-12);
            }
        }
    }
    // Area normal and metric fields of the plane are constant.
    let normal = bounded_surface_differential::surface(
        &surface,
        bounded_surface_differential::Field::AreaNormal,
        1e-6,
        WORK,
    )
    .unwrap();
    for patch in normal.patches.unwrap() {
        let value = patch.evaluate(0.5, 0.5).unwrap().point;
        assert!((value[2] - 1.).abs() <= 1e-6);
    }
    let metric = bounded_surface_differential::surface(
        &surface,
        bounded_surface_differential::Field::Metric,
        1e-6,
        WORK,
    )
    .unwrap();
    for patch in metric.patches.unwrap() {
        let value = patch.evaluate(0.5, 0.5).unwrap().point;
        assert!((value[0] - 1.).abs() <= 1e-6);
        assert!((value[2] - 1.).abs() <= 1e-6);
    }
    // Invalid mixed order and tiny tolerances are refused.
    assert!(
        bounded_surface_differential::surface(
            &surface,
            bounded_surface_differential::Field::Mixed([0, 0]),
            1e-6,
            WORK
        )
        .is_err()
    );
    assert!(bounded_surface_differential::gaussian_curvature(&surface, 0., WORK).is_err());
}

#[test]
fn ffd_and_barr_deformations_follow_their_laws() {
    // Identity FFD lattice over the unit cube.
    let lattice = FfdLattice::new([0., 0., 0.], [1., 1., 1.], [1, 1, 1], [1, 1, 1]).unwrap();
    assert_eq!(lattice.counts(), [2, 2, 2]);
    assert_eq!(lattice.degrees(), [1, 1, 1]);
    assert_eq!(lattice.bounds(), ([0., 0., 0.], [1., 1., 1.]));
    assert_eq!(lattice.control_index(0, 0, 0).unwrap(), 0);
    assert_eq!(lattice.control_index(1, 1, 1).unwrap(), 7);
    for point in [[0.2, 0.3, 0.4], [1., 1., 1.], [0., 0., 0.]] {
        assert!((lattice.parameterize(point).unwrap()[0] - point[0]).abs() <= 1e-12);
        assert!((lattice.deform_point(point).unwrap()[0] - point[0]).abs() <= 1e-12);
    }
    let mut points = vec![[0.25, 0.5, 0.75], [1., 0., 0.]];
    let identity = points.clone();
    lattice.apply_to_points(&mut points).unwrap();
    for (actual, expected) in points.iter().zip(identity) {
        assert!((actual[0] - expected[0]).abs() <= 1e-12);
    }
    // Moving a lattice corner displaces points toward it.
    let mut moved = lattice.clone();
    let corner = moved.control(7).unwrap();
    moved
        .set_control(7, [corner[0] + 1., corner[1], corner[2]])
        .unwrap();
    let displaced = moved.deform_point([1., 1., 1.]).unwrap();
    assert!((displaced[0] - 2.).abs() <= 1e-9, "corner {displaced:?}");
    let curve = line3([0., 0., 0.], [1., 1., 1.]);
    let deformed = lattice.apply_to_curve(&curve).unwrap();
    deformed.validate().unwrap();
    let start = deformed.evaluate(0.).unwrap().point;
    assert!((start[0]).abs() <= 1e-9);
    // Validation refusals: degenerate box, too many degrees, bad slot.
    assert!(FfdLattice::new([0., 0., 0.], [0., 1., 1.], [1, 1, 1], [1, 1, 1]).is_err());
    assert!(FfdLattice::new([0., 0., 0.], [1., 1., 1.], [8, 1, 1], [1, 1, 1]).is_err());
    assert!(lattice.control(999).is_err());
    // Barr twist around the Z axis: rotation grows with Z over the band.
    let surface = slope();
    let twisted = barr_twist(
        &surface,
        2,
        [0., 0., 0.],
        [0., 1.],
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    twisted.validate().unwrap();
    let base = twisted.evaluate(0., 0.).unwrap().point;
    assert!((base[0] - 0.).abs() <= 1e-9 && (base[1] - 0.).abs() <= 1e-9);
    let top = twisted.evaluate(1., 0.).unwrap().point;
    assert!(top[0].abs() <= 1e-9, "top {top:?}");
    assert!((top[1] - 1.).abs() <= 1e-9, "top {top:?}");
    assert!((top[2] - 1.).abs() <= 1e-9);
    // Barr taper along Z: perpendicular coordinates scale from 1 to `scale`.
    let (tapered, normals) = barr_taper(&surface, 2, [0., 0., 0.], [0., 1.], 2.).unwrap();
    tapered.validate().unwrap();
    assert_eq!(normals.len(), tapered.control_points.len());
    let base = tapered.evaluate(0., 0.).unwrap().point;
    assert!((base[0] - 0.).abs() <= 1e-9);
    let top = tapered.evaluate(1., 0.).unwrap().point;
    assert!((top[0] - 2.).abs() <= 1e-9, "taper top {top:?}");
    assert!((top[2] - 1.).abs() <= 1e-9);
    assert!(barr_taper(&surface, 2, [0., 0., 0.], [0., 1.], 0.).is_err());
    assert!(barr_twist(&surface, 3, [0., 0., 0.], [0., 1.], 0.5).is_err());
}
