use super::oblique::tilted;
use super::*;

fn distance(p: &[f64], q: &[f64]) -> f64 {
    (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt()
}

fn samples(curve: &Curve, n: usize) -> Vec<Vec<f64>> {
    let [lo, hi] = curve.domain();
    (0..=n)
        .map(|k| {
            let t = lo + (hi - lo) * k as f64 / n as f64;
            curve.evaluate(t).unwrap().point
        })
        .collect()
}

/// (center, full, swept angle, singular points) of one circle arc.
type CircleSummary = ([f64; 3], bool, f64, Vec<[f64; 3]>);

/// Check every circle arc against the operands themselves and summarize it.
fn check(
    plane: &Model,
    torus: &Model,
    major: f64,
    report: &Report<PlaneTorusComponent>,
) -> Vec<CircleSummary> {
    let mut out = Vec::new();
    for component in &report.components {
        let PlaneTorusComponent::Circle {
            curve,
            center,
            radius,
            full,
            plane_uv,
            torus_uv,
            singular_points,
            max_sample_residual,
            ..
        } = component
        else {
            panic!("expected a circle: {component:?}");
        };
        assert!((radius - major).abs() < 1e-12);
        assert!(*max_sample_residual < 1e-12, "{max_sample_residual}");
        let world = samples(curve, 720);
        assert!(
            world
                .iter()
                .all(|p| (distance(p, center) - major).abs() < 1e-11)
        );
        let on_arc = |p: &[f64]| {
            world
                .windows(2)
                .map(|w| distance(p, &w[0]).min(distance(p, &w[1])))
                .fold(f64::INFINITY, f64::min)
                < 0.01 * major
        };
        for uv in plane_uv[0].arcs.iter().flat_map(|a| samples(a, 40)) {
            // A clipped end lies on the rectangle edge up to rounding.
            assert!(uv.iter().all(|x| (-1e-12..=1. + 1e-12).contains(x)));
            let [u, v] = [uv[0], uv[1]].map(|x| x.clamp(0., 1.));
            let p = plane.faces[0].surface.evaluate(u, v).unwrap().point;
            assert!((distance(&p, center) - major).abs() < 1e-11 && on_arc(&p));
        }
        // Lifted through the source patches, the pcurves stay on the exact
        // circle in between their ends too, and cover the arc once.
        let mut length = 0.;
        for share in torus_uv {
            for arc in &share.arcs {
                let lifted: Vec<_> = samples(arc, 200)
                    .iter()
                    .map(|uv| {
                        assert!(uv.iter().all(|x| (0. ..=1.).contains(x)), "{uv:?}");
                        let face = &torus.faces[share.patch].surface;
                        face.evaluate(uv[0], uv[1]).unwrap().point
                    })
                    .collect();
                for p in &lifted {
                    let off = (distance(p, center) - major).abs();
                    assert!(off < 1e-11 && on_arc(p), "{off}");
                    let n = plane_normal(plane);
                    let o = &plane.faces[0].surface.control_points[0][0];
                    let h: f64 = (0..3).map(|i| n[i] * (p[i] - o[i])).sum();
                    assert!(h.abs() < 1e-11, "{h}");
                }
                length += lifted
                    .windows(2)
                    .map(|w| distance(&w[0], &w[1]))
                    .sum::<f64>();
            }
        }
        let expected = world
            .windows(2)
            .map(|w| distance(&w[0], &w[1]))
            .sum::<f64>();
        assert!(
            (length - expected).abs() < 1e-3 * major,
            "{length} {expected}"
        );
        for p in singular_points {
            assert!(on_arc(p) && (distance(p, center) - major).abs() < 1e-11);
        }
        out.push((*center, *full, expected / major, singular_points.clone()));
    }
    out
}

fn plane_normal(plane: &Model) -> [f64; 3] {
    let c = &plane.faces[0].surface.control_points;
    let edge = |p: &[f64]| std::array::from_fn::<f64, 3, _>(|i| p[i] - c[0][0][i]);
    let n = cross(edge(&c[0][1]), edge(&c[1][0]));
    n.map(|x| x / norm(n))
}

#[test]
fn villarceau_planes_cut_two_exact_circles() {
    for (major, minor) in [(3., 1.), (5., 3.), (2., 1.9), (10., 0.05)] {
        let torus = crate::analytic::torus(major, minor).unwrap();
        for s in [minor / major, -minor / major] {
            let plane = tilted(s, 0., 6. * major);
            // Any turn and shift of the pair keeps the answer; the turn about
            // x moves the seams of neither operand onto the circles' plane.
            for turn in [0., 0.7] {
                let place = |m: &Model| rotated_translated(m, turn, [1., -2., 0.5]);
                let (plane, torus) = (place(&plane), place(&torus));
                let report = intersect_plane_torus(&plane, &torus, Options::default()).unwrap();
                assert!(report.unresolved.is_empty(), "{major} {minor} {report:?}");
                let circles = check(&plane, &torus, major, &report);
                assert_eq!(circles.len(), 2);
                assert!((distance(&circles[0].0, &circles[1].0) - 2. * minor).abs() < 1e-11);
                // The shared points are symmetric about the torus center.
                let nodes = &circles[0].3;
                assert_eq!(nodes.len(), 2);
                assert_eq!(nodes, &circles[1].3);
                let span = 2. * (major * major - minor * minor).sqrt();
                assert!((distance(&nodes[0], &nodes[1]) - span).abs() < 1e-11);
                assert!(circles.iter().all(|c| c.1));
            }
        }
    }
}

#[test]
fn villarceau_lift_does_not_depend_on_the_seam_position() {
    // Turn the plane about the torus axis, so that revolution seams cut the
    // circles at general points and, for quarter turns, at their extremes.
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let c = 8_f64.sqrt() / 3.;
    for k in 0..16 {
        let (sin, cos) = (TAU * f64::from(k) / 16.).sin_cos();
        let u = [cos, sin, 0.];
        let v = [-sin * c, cos * c, -1. / 3.];
        let plane = plane_patch(
            std::array::from_fn(|i| -6. * (u[i] + v[i])),
            u.map(|x| 12. * x),
            v.map(|x| 12. * x),
        );
        let report = intersect_plane_torus(&plane, &torus, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{k} {report:?}");
        assert_eq!(check(&plane, &torus, 3., &report).len(), 2, "{k}");
    }
}

#[test]
fn villarceau_circles_are_clipped_by_the_rectangle() {
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let c = 8_f64.sqrt() / 3.;
    let v = [0., c, -1. / 3.];
    let patch = |x: [f64; 2], y: [f64; 2]| {
        plane_patch(
            std::array::from_fn(|i| if i == 0 { x[0] } else { y[0] * v[i] }),
            [x[1] - x[0], 0., 0.],
            v.map(|q| (y[1] - y[0]) * q),
        )
    };
    let run = |plane: &Model| {
        let report = intersect_plane_torus(plane, &torus, Options::default()).unwrap();
        assert!(report.unresolved.is_empty(), "{report:?}");
        check(plane, &torus, 3., &report)
    };
    // Half of the plane: a half turn of each circle with one shared point.
    let half = run(&patch([-6., 6.], [0., 6.]));
    assert_eq!(half.len(), 2);
    for (_, full, angle, nodes) in &half {
        assert!(!full && nodes.len() == 1);
        assert!((angle - 0.5 * TAU).abs() < 1e-3);
    }
    // `x >= 0`: the long arc of one circle and the short arc of the other,
    // both ending at the two shared points.
    let mut side = run(&patch([0., 6.], [-6., 6.]));
    side.sort_by(|a, b| a.2.total_cmp(&b.2));
    let short = 2. * (1_f64 / 3.).acos();
    assert_eq!(side.len(), 2);
    assert!((side[0].2 - short).abs() < 1e-3 && (side[1].2 - (TAU - short)).abs() < 1e-3);
    assert!(side.iter().all(|a| a.3.len() == 2));
    // A strip away from the crossings: two arcs of each circle.
    let strip = run(&patch([-6., 6.], [-1., 1.]));
    assert_eq!(strip.len(), 4);
    assert!(strip.iter().all(|a| a.3.is_empty()));
    // A corner of the rectangle on the first circle, at 45 degrees.
    let r = 3. * std::f64::consts::FRAC_1_SQRT_2;
    let mut corner = run(&patch([-6., 1. + r], [-6., r]));
    corner.sort_by(|a, b| a.2.total_cmp(&b.2));
    assert_eq!(corner.len(), 2);
    assert!((corner[0].2 - 0.5 * TAU).abs() < 1e-3 && (corner[1].2 - 0.75 * TAU).abs() < 1e-3);
    // Inside the hole: a certified empty answer.
    assert!(run(&patch([-1., 1.], [-1., 1.])).is_empty());
    // An edge touching one circle at its far point is not guessed through.
    let report =
        intersect_plane_torus(&patch([-6., 4.], [-6., 6.]), &torus, Options::default()).unwrap();
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::TangencyOrMultipleRoot
    );
}

/// The reference pair M2: the plane 3x + 4z = 0 and a torus of radii 5 and 3.
#[test]
fn a_smaller_square_leaves_arcs_wherever_the_seam_lies() {
    let torus = crate::analytic::torus(5., 3.).unwrap();
    for turn in [0., 0.3, TAU / 4., 2.] {
        let (sin, cos) = f64::sin_cos(turn);
        let turned = |[x, y, z]: [f64; 3]| [cos * x - sin * y, sin * x + cos * y, z];
        let (u, v) = (turned([0.8, 0., -0.6]), turned([0., 1., 0.]));
        let run = |half: f64| {
            let side = |a: [f64; 3]| a.map(|x| 2. * half * x);
            let corner = std::array::from_fn(|i| -half * (u[i] + v[i]));
            let plane = plane_patch(corner, side(u), side(v));
            let report = intersect_plane_torus(&plane, &torus, Options::default()).unwrap();
            assert!(report.unresolved.is_empty(), "{turn} {report:?}");
            check(&plane, &torus, 5., &report)
        };
        let shared = [[3.2, 0., -2.4], [-3.2, 0., 2.4]].map(turned);
        // Inside |a|, |b| <= 4.5 a circle about (0, 3) keeps what lies below.
        let arc = TAU / 2. - 2. * 0.9_f64.acos();
        for (half, full, angle) in [(10., true, TAU), (4.5, false, arc)] {
            let circles = run(half);
            assert_eq!(circles.len(), 2, "{turn} {half}");
            for (_, whole, swept, nodes) in &circles {
                assert_eq!(*whole, full);
                assert!((swept - angle).abs() < 1e-3, "{swept} {angle}");
                assert_eq!(nodes.len(), 2);
                for p in &shared {
                    assert!(nodes.iter().any(|q| distance(p, q) < 1e-11), "{nodes:?}");
                }
            }
        }
    }
}
