use super::*;

/// Square patch of side `size` whose normal is tilted off z towards y by an
/// angle of sine `s`, at signed distance `d` from the origin.
pub(super) fn tilted(s: f64, d: f64, size: f64) -> Model {
    let c = (1. - s * s).sqrt();
    let (n, v) = ([0., s, c], [0., c, -s]);
    plane_patch(
        std::array::from_fn(|k| d * n[k] - 0.5 * size * (v[k] + f64::from(u8::from(k == 0)))),
        [size, 0., 0.],
        v.map(|x| size * x),
    )
}

/// Every meridian of the torus (3, 1) cut by `s y + c z = d`, solved in
/// closed form without the tracer.
fn meridian_roots(s: f64, d: f64) -> Vec<[f64; 3]> {
    let c = (1. - s * s).sqrt();
    let mut out = Vec::new();
    for k in 0..360 {
        let (sr, cr) = (TAU * k as f64 / 360.).sin_cos();
        // s sr (3 + cos p) + c sin p = d, i.e. a cos(p - p0) = d - 3 s sr.
        let (a, p0) = ((s * sr).hypot(c), c.atan2(s * sr));
        let q = (d - 3. * s * sr) / a;
        if q.abs() < 1. {
            for p in [p0 + q.acos(), p0 - q.acos()] {
                let rho = 3. + p.cos();
                out.push([rho * cr, rho * sr, p.sin()]);
            }
        }
    }
    out
}

fn traced(plane: &Model, s: f64, d: f64, count: usize) {
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let report = intersect_plane_torus(plane, &torus, Options::default()).unwrap();
    assert!(
        report.unresolved.is_empty(),
        "{s} {d}: {:?}",
        report.unresolved
    );
    assert_eq!(report.components.len(), count, "{s} {d}");
    let c = (1. - s * s).sqrt();
    let on_plane = |p: &[f64]| (s * p[1] + c * p[2] - d).abs();
    let on_torus = |p: &[f64]| ((p[0].hypot(p[1]) - 3.).hypot(p[2]) - 1.).abs();
    let samples = |curve: &Curve, n: usize| -> Vec<Vec<f64>> {
        let [lo, hi] = curve.domain();
        (0..=n)
            .map(|k| {
                curve
                    .evaluate(lo + (hi - lo) * k as f64 / n as f64)
                    .unwrap()
                    .point
            })
            .collect()
    };
    let mut points = Vec::new();
    for component in &report.components {
        let PlaneTorusComponent::Traced {
            pieces,
            distance_bound,
            complete,
            plane_uv,
            torus_uv,
            lift_deviation,
            ..
        } = component
        else {
            panic!("expected a traced loop: {component:?}");
        };
        assert!(*complete);
        assert!(*distance_bound <= crate::intersection::pairs::TRACE_TOLERANCE);
        assert!(*lift_deviation <= crate::intersection::pairs::LIFT_TOLERANCE);
        for (k, piece) in pieces.iter().enumerate() {
            let world = samples(piece, 200);
            // Closed loop: every piece starts where the previous one ends.
            let previous = samples(&pieces[(k + pieces.len() - 1) % pieces.len()], 1);
            assert!((0..3).all(|i| (previous[1][i] - world[0][i]).abs() < 1e-9));
            // The plane pcurve shares the parameter of the world piece.
            for (p, uv) in world.iter().zip(samples(&plane_uv[0].arcs[k], 200)) {
                assert!(on_plane(p) <= 1e-7 && on_torus(p) <= 1e-7);
                let q = plane.faces[0].surface.evaluate(uv[0], uv[1]).unwrap().point;
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 2e-7));
            }
            points.extend(world);
        }
        for lift in torus_uv {
            for uv in lift.arcs.iter().flat_map(|arc| samples(arc, 50)) {
                let q = torus.faces[lift.patch]
                    .surface
                    .evaluate(uv[0].clamp(0., 1.), uv[1].clamp(0., 1.))
                    .unwrap()
                    .point;
                assert!(on_plane(&q) <= 1e-6, "{s} {d}: {}", on_plane(&q));
            }
        }
    }
    for root in meridian_roots(s, d) {
        let gap = points
            .iter()
            .map(|p| (0..3).map(|i| (p[i] - root[i]).powi(2)).sum::<f64>().sqrt())
            .fold(f64::INFINITY, f64::min);
        assert!(
            gap < 0.03,
            "{s} {d}: {root:?} is {gap} off the traced loops"
        );
    }
}

#[test]
fn oblique_and_offset_sections_are_traced_and_complete() {
    let s45 = std::f64::consts::FRAC_1_SQRT_2;
    for (s, d, count) in [
        // Steep: two cuts of the tube, then one loop past the saddle.
        (s45, 0., 2),
        (s45, 0.7, 2),
        (s45, 1.6, 1),
        (s45, -2.9, 1),
        // Shallow: an outer and an inner loop around the hole.
        (0.2, 0., 2),
        (0.2, 0.3, 2),
        (0.2, 0.9, 1),
        // Parallel to the axis: Cassini ovals.
        (1., 0.5, 2),
        (1., 2.5, 1),
        // Close to the Villarceau tilt 1/3 on both sides.
        (0.34, 0., 2),
        (0.32, 0., 2),
    ] {
        traced(&tilted(s, d, 12.), s, d, count);
    }
}

#[test]
fn clear_singular_and_clipped_sections_are_explicit() {
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let run = |plane: &Model| intersect_plane_torus(plane, &torus, Options::default()).unwrap();
    // Beyond the support: a certified empty answer.
    for (s, d) in [(0.6, 2.9), (0.2, -1.7), (1., 4.1)] {
        let report = run(&tilted(s, d, 12.));
        assert!(
            report.components.is_empty() && report.unresolved.is_empty(),
            "{report:?}"
        );
    }
    // Saddle levels, and planes close to the Villarceau one but not on it.
    for (s, d) in [(0.6, 0.8), (1., 2.), (1. / 3., 1e-9), (1. / 3. + 1e-9, 0.)] {
        let report = run(&tilted(s, d, 12.));
        assert!(report.components.is_empty());
        assert_eq!(
            report.unresolved[0].reason,
            UnresolvedReason::TangencyOrMultipleRoot
        );
    }
    // The outer loop runs around this rectangle without touching it.
    let report = run(&tilted(0.2, 0., 5.));
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert!(matches!(
        &report.components[..],
        [PlaneTorusComponent::Traced { complete: true, .. }]
    ));
    // Half of the plane, `y >= 0`: its edge cuts both loops.
    let c = 0.96_f64.sqrt();
    let report = run(&plane_patch(
        [-6., 0., 0.],
        [12., 0., 0.],
        [0., 6. * c, -1.2],
    ));
    assert!(report.components.is_empty());
    assert!(
        report
            .unresolved
            .iter()
            .all(|u| u.reason == UnresolvedReason::BoundaryCrossing)
    );
    assert_eq!(report.unresolved.len(), 2);
    // The edge cuts one oval only: the other is listed, not called complete.
    let report = run(&plane_patch([-3., 0.5, -1.5], [9., 0., 0.], [0., 0., 3.]));
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::BoundaryCrossing
    );
    assert!(matches!(
        &report.components[..],
        [PlaneTorusComponent::Traced {
            complete: false,
            ..
        }]
    ));
    // A small rectangle around one oval: the other one is provably outside.
    let one = plane_patch([1.5, 0.5, -1.5], [3., 0., 0.], [0., 0., 3.]);
    let report = run(&one);
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert!(matches!(
        &report.components[..],
        [PlaneTorusComponent::Traced { complete: true, .. }]
    ));
}

#[test]
fn a_rigid_placement_keeps_the_section() {
    let torus = rotated_translated(
        &crate::analytic::torus(3., 1.).unwrap(),
        0.7,
        [1., -2., 0.5],
    );
    let plane = rotated_translated(&tilted(0.6, 0.3, 12.), 0.7, [1., -2., 0.5]);
    let report = intersect_plane_torus(&plane, &torus, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{report:?}");
    assert_eq!(report.components.len(), 2);
}
