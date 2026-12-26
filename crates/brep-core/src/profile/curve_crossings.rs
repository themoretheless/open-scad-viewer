//! Where two plane curves meet, proved with the bounds of blended pieces.
use super::blend_proofs::{
    P2, Piece, difference, directions, extent, halves, meet_at_joint, side, standard, stay_apart,
};
use nurbs_core::curve::Curve;

/// Whether two curves are proved to stay apart within `cells` steps.
pub(crate) fn curves_apart(a: &Curve, b: &Curve, cells: usize) -> bool {
    let (a, b) = (standard(a), standard(b));
    stay_apart([&a, &a], [&b, &b], &mut { cells }).is_ok()
}

/// Whether `a` and `b`, which starts where `a` ends, are proved to meet
/// nowhere else within `cells` steps.
pub(crate) fn curves_meet_at_joint(a: &Curve, b: &Curve, cells: usize) -> bool {
    let (a, b) = (standard(a), standard(b));
    meet_at_joint([a.clone(), a], [b.clone(), b], &mut { cells }).is_ok()
}

/// All transverse crossings of two curves, as parameters of both. `None` when
/// they touch, or `cells` steps do not tell.
pub(crate) fn curve_crossings(a: &Curve, b: &Curve, cells: usize) -> Option<Vec<[f64; 2]>> {
    let net = |c: &Curve| -> Piece {
        let points = c.control_points.iter().zip(&c.weights);
        points.map(|(p, w)| [p[0] * w, p[1] * w, *w]).collect()
    };
    let scale = a.control_points.iter().chain(&b.control_points).flatten();
    let round = 256. * f64::EPSILON * scale.fold(1_f64, |s, v| s.max(v.abs()));
    let mut found: Vec<[f64; 2]> = Vec::new();
    let mut stack = vec![(net(a), [0., 1.], net(b), [0., 1.])];
    let mut left = cells;
    while let Some((pa, ra, pb, rb)) = stack.pop() {
        let (ea, eb) = (extent(&pa, &pa, [0., 0.]), extent(&pb, &pb, [0., 0.]));
        let apart = |(a, b): (&[f64; 2], &[f64; 2])| a[1] + round < b[0] || b[1] + round < a[0];
        if ea.iter().zip(&eb).any(apart) {
            continue;
        }
        left = left.checked_sub(1)?;
        if cross_once(&pa, &pb)
            && let Some(p) = crossing_near(a, ra, b, rb, round)
        {
            found.push(p);
            continue;
        }
        let width = |e: &[[f64; 2]; 4]| (e[0][1] - e[0][0]).max(e[1][1] - e[1][0]);
        if width(&ea) >= width(&eb) {
            let middle = (ra[0] + ra[1]) / 2.;
            let [first, last] = halves(&pa);
            stack.push((first, [ra[0], middle], pb.clone(), rb));
            stack.push((last, [middle, ra[1]], pb, rb));
        } else {
            let middle = (rb[0] + rb[1]) / 2.;
            let [first, last] = halves(&pb);
            stack.push((pa.clone(), ra, first, [rb[0], middle]));
            stack.push((pa, ra, last, [middle, rb[1]]));
        }
    }
    let place = |c: &Curve, t: f64| {
        let [low, high] = c.domain();
        low * (1. - t) + high * t
    };
    Some(
        found
            .iter()
            .map(|p| [place(a, p[0]), place(b, p[1])])
            .collect(),
    )
}

/// Whether every direction of one piece lies on the same side of all of the
/// other, so that the pieces cross at most once.
fn cross_once(a: &Piece, b: &Piece) -> bool {
    let (da, db) = (directions(a), directions(b));
    let longest = |d: &[P2]| d.iter().fold(0_f64, |s, d| s.max(d[0].hypot(d[1])));
    let least = 1e-9 * longest(&da) * longest(&db);
    let mut sides = da.iter().flat_map(|a| db.iter().map(|b| side(*a, *b)));
    let first = sides.next().unwrap_or(0.);
    first.abs() > least && sides.all(|s| s * first.signum() > least)
}

/// Newton search for a crossing inside both ranges of the unit parameters.
fn crossing_near(a: &Curve, ra: P2, b: &Curve, rb: P2, round: f64) -> Option<P2> {
    const SLACK: f64 = 1e-12;
    let frame = |c: &Curve, t: f64| {
        let [low, high] = c.domain();
        let e = c.evaluate(low * (1. - t) + high * t).ok()?;
        let d = e.d1?;
        let size = high - low;
        Some(([e.point[0], e.point[1]], [d[0] * size, d[1] * size]))
    };
    let mut at = [(ra[0] + ra[1]) / 2., (rb[0] + rb[1]) / 2.];
    for _ in 0..32 {
        let ((p, dp), (q, dq)) = (frame(a, at[0])?, frame(b, at[1])?);
        let gap = difference(q, p);
        let turn = side(dp, dq);
        let step = [side(gap, dq) / turn, side(gap, dp) / turn];
        if step.iter().any(|s| !s.is_finite()) {
            return None;
        }
        if gap[0].hypot(gap[1]) <= round {
            let inside = |t: f64, r: P2| t >= r[0] - SLACK && t <= r[1] + SLACK;
            let found = inside(at[0], ra) && inside(at[1], rb);
            return found.then(|| at.map(|t| t.clamp(0., 1.)));
        }
        at = [
            (at[0] + step[0]).clamp(0., 1.),
            (at[1] + step[1]).clamp(0., 1.),
        ];
    }
    None
}
