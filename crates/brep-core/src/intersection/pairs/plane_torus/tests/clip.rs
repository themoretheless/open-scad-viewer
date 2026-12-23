use super::oblique::meridian_roots;
use super::*;

/// The part `x` by `y` of the plane `s y + c z = d`, in its own coordinates:
/// `x` along the world x axis, `y` down the slope from the point nearest to
/// the origin.
fn window(s: f64, d: f64, x: [f64; 2], y: [f64; 2]) -> Model {
    let c = (1. - s * s).sqrt();
    let (n, v) = ([0., s, c], [0., c, -s]);
    let u = [1., 0., 0.];
    plane_patch(
        std::array::from_fn(|k| d * n[k] + x[0] * u[k] + y[0] * v[k]),
        u.map(|q| (x[1] - x[0]) * q),
        v.map(|q| (y[1] - y[0]) * q),
    )
}

fn ends(curve: &Curve) -> [Vec<f64>; 2] {
    let [lo, hi] = curve.domain();
    [lo, hi].map(|t| curve.evaluate(t).unwrap().point)
}

/// Intersect the window with the torus (3, 1) and check the answer against
/// the closed form on 360 meridians. Returns the `closed` flags.
fn clipped(s: f64, d: f64, x: [f64; 2], y: [f64; 2]) -> Vec<bool> {
    let plane = window(s, d, x, y);
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let report = intersect_plane_torus(&plane, &torus, Options::default()).unwrap();
    assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
    let c = (1. - s * s).sqrt();
    let on_plane = |p: &[f64]| (s * p[1] + c * p[2] - d).abs();
    let on_torus = |p: &[f64]| ((p[0].hypot(p[1]) - 3.).hypot(p[2]) - 1.).abs();
    // Depth of a point of the plane inside the window.
    let depth = |p: &[f64]| {
        let v = c * p[1] - s * p[2];
        (p[0] - x[0]).min(x[1] - p[0]).min(v - y[0]).min(y[1] - v)
    };
    let gap = |p: &[f64], q: &[f64]| (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt();
    let mut points: Vec<Vec<f64>> = Vec::new();
    let mut flags = Vec::new();
    for component in &report.components {
        let PlaneTorusComponent::Traced {
            pieces,
            closed,
            complete,
            distance_bound,
            lift_deviation,
            plane_uv,
            torus_uv,
            spans,
        } = component
        else {
            panic!("expected a traced curve: {component:?}");
        };
        assert!(*complete && *spans >= pieces.len());
        assert!(*distance_bound <= 1e-7 && *lift_deviation <= 1e-6);
        assert_eq!(plane_uv[0].arcs.len(), pieces.len());
        for pair in pieces.windows(2) {
            assert!(gap(&ends(&pair[0])[1], &ends(&pair[1])[0]) < 1e-8);
        }
        let (start, end) = (
            ends(&pieces[0])[0].clone(),
            ends(&pieces[pieces.len() - 1])[1].clone(),
        );
        if *closed {
            assert!(gap(&start, &end) < 1e-9);
        } else {
            assert!(depth(&start).abs() < 1e-8 && depth(&end).abs() < 1e-8);
        }
        for (piece, arc) in pieces.iter().zip(&plane_uv[0].arcs) {
            assert_eq!(piece.domain(), arc.domain());
            let [lo, hi] = piece.domain();
            for k in 0..=200 {
                let t = lo + (hi - lo) * k as f64 / 200.;
                let p = piece.evaluate(t).unwrap().point;
                assert!(on_plane(&p) <= 1e-7 && on_torus(&p) <= 1e-7);
                assert!(depth(&p) > -1e-8, "{}", depth(&p));
                let uv = arc.evaluate(t).unwrap().point;
                let [u, v] = [uv[0], uv[1]].map(|q| q.clamp(0., 1.));
                let q = plane.faces[0].surface.evaluate(u, v).unwrap().point;
                assert!(gap(&p, &q) < 2e-7);
                points.push(p);
            }
        }
        // The torus lift covers the same arc and nothing past its ends.
        let mut lifted = Vec::new();
        for share in torus_uv {
            for arc in &share.arcs {
                let [lo, hi] = arc.domain();
                for k in 0..=50 {
                    let uv = arc.evaluate(lo + (hi - lo) * k as f64 / 50.).unwrap().point;
                    let face = &torus.faces[share.patch].surface;
                    let q = face
                        .evaluate(uv[0].clamp(0., 1.), uv[1].clamp(0., 1.))
                        .unwrap()
                        .point;
                    assert!(on_plane(&q) <= 1e-6 && depth(&q) > -1e-5);
                    lifted.push(q);
                }
            }
        }
        for p in [&start, &end] {
            let near = lifted
                .iter()
                .map(|q| gap(p, q))
                .fold(f64::INFINITY, f64::min);
            assert!(near < 1e-5, "{near}");
        }
        flags.push(*closed);
    }
    for root in meridian_roots(s, d) {
        // Roots next to an edge may belong to either side of it.
        if depth(&root) > 1e-6 {
            let near = points
                .iter()
                .map(|p| gap(p, &root))
                .fold(f64::INFINITY, f64::min);
            assert!(near < 0.03, "{root:?} is {near} off the arcs");
        }
    }
    flags.sort_unstable();
    flags
}

const ALL: [f64; 2] = [-6., 6.];

#[test]
fn rectangle_edges_cut_traced_loops_into_arcs() {
    // Shallow: both loops around the hole, halved by one edge.
    assert_eq!(clipped(0.2, 0., ALL, [0., 6.]), [false; 2]);
    assert_eq!(clipped(0.2, 0., [0.3, 6.], ALL), [false; 2]);
    // A strip cuts both loops twice.
    assert_eq!(clipped(0.2, 0.1, ALL, [-0.7, 0.9]), [false; 4]);
    // A quarter with the corner inside the hole.
    assert_eq!(clipped(0.2, 0., [0.1, 6.], [0.2, 6.]), [false; 2]);
    // The outer loop leaves through all four edges, the inner one is whole.
    assert_eq!(
        clipped(0.2, 0., [-3.2, 3.2], [-3.1, 3.1]),
        [false, false, false, false, true]
    );
    // Steep: one oval cut, the other kept whole or provably outside.
    assert_eq!(clipped(1., 0.5, [-3., 6.], ALL), [false, true]);
    assert_eq!(clipped(1., 0.5, [3., 6.], ALL), [false]);
    // One loop past the saddle, cut across and along.
    assert_eq!(clipped(0.6, 1.6, [0.4, 6.], ALL), [false]);
    // A rectangle inside the tube's section or the hole meets nothing.
    assert!(clipped(0.2, 0., [-0.5, 0.5], [-0.5, 0.5]).is_empty());
    assert!(clipped(1., 0.5, [2.8, 3.2], [-0.2, 0.2]).is_empty());
}

#[test]
fn cuts_do_not_depend_on_where_the_loop_starts() {
    // Move one edge along the loops, through every piece and its joints.
    for k in 0..23 {
        let edge = -3.3 + 0.3 * f64::from(k);
        let count = clipped(0.2, 0.1, [edge, 6.], ALL);
        assert!(!count.is_empty() && count.len() <= 2, "{edge} {count:?}");
        assert!(count.contains(&false), "{edge} {count:?}");
    }
}

#[test]
fn touched_edges_and_corners_on_the_curve_stay_unresolved() {
    let torus = crate::analytic::torus(3., 1.).unwrap();
    let refused = |plane: &Model| {
        let report = intersect_plane_torus(plane, &torus, Options::default()).unwrap();
        assert!(
            report
                .unresolved
                .iter()
                .any(|u| u.reason == UnresolvedReason::BoundaryCrossing),
            "{report:?}"
        );
        assert!(report.components.iter().all(|c| matches!(
            c,
            PlaneTorusComponent::Traced {
                complete: false,
                ..
            }
        )));
    };
    // The plane y = 0.5: the oval's far point is at x^2 + y^2 = 16.
    let far = 15.75_f64.sqrt();
    // In these coordinates the oval is symmetric about y = 0.
    refused(&window(1., 0.5, [-6., far], ALL));
    refused(&window(1., 0.5, [far, 6.], ALL));
    // A corner on the oval at height z = 0.6, where rho = 3.8.
    let x = (3.8_f64 * 3.8 - 0.25).sqrt();
    refused(&window(1., 0.5, [0., x], [-6., 0.6]));
    refused(&window(1., 0.5, [x, 6.], [0.6, 6.]));
    // Clear of the touch on both sides.
    assert_eq!(clipped(1., 0.5, [0., far + 1e-4], ALL), [true]);
    assert_eq!(clipped(1., 0.5, [0., far - 1e-4], ALL), [false]);
    assert!(clipped(1., 0.5, [far + 1e-4, 6.], ALL).is_empty());
}
