//! Joins the parameter curves that the importer rebuilt for a loop.
//! Each one is projected on its own, so neighbours miss each other by the
//! accuracy of the file while a model needs them to meet in the chart.
use super::*;

/// Chart distance at which the model already treats two ends as one point.
const MET: f64 = 1e-10;
/// A larger share of the chart is a pole or a gap, not an inaccuracy.
const LARGEST_SHARE: f64 = 1e-3;

/// A seam that leans out of the chart by more is not a seam that was missed.
const LARGEST_LEAN: f64 = 1e-2;

struct Axis {
    low: f64,
    high: f64,
    closed: bool,
}

impl Axis {
    fn on_border(&self, value: f64) -> bool {
        self.closed && (value == self.low || value == self.high)
    }
}

fn axes(surface: &Surface) -> [Axis; 2] {
    [
        Axis {
            low: surface.knots_u[surface.degree_u],
            high: surface.knots_u[surface.control_points.len()],
            closed: surface.periodic_u || surface.closed_u(),
        },
        Axis {
            low: surface.knots_v[surface.degree_v],
            high: surface.knots_v[surface.control_points[0].len()],
            closed: surface.periodic_v || surface.closed_v(),
        },
    ]
}

/// Neighbours meet up to whole periods of a closed chart.
fn meet(left: &Coedge, right: &Coedge, axes: &[Axis; 2]) -> bool {
    let (Some(end), Some(start)) = (left.pcurve.control_points.last(), right.pcurve.control_points.first()) else {
        return false;
    };
    axes.iter().enumerate().all(|(k, axis)| {
        let gap = start[k] - end[k];
        let span = axis.high - axis.low;
        let gap = if axis.closed { gap - (gap / span).round() * span } else { gap };
        gap.abs() <= MET * 10.
    })
}

/// Whether the loop already runs through one sheet of the chart, apart from its pole.
pub(super) fn is_continuous(coedges: &[Coedge], surface: &Surface) -> bool {
    let mut open = axes(surface);
    open.iter_mut().for_each(|axis| axis.closed = false);
    let n = coedges.len();
    (0..n).filter(|&i| !meet(&coedges[i], &coedges[(i + 1) % n], &open)).count() <= 1
}

/// Shift whole curves by periods so that the loop runs on without jumping across the seam.
/// One gap, a pole or the turn of a band, may remain; the walk starts behind it.
pub(super) fn unroll_loop(coedges: &mut [Coedge], surface: &Surface) {
    let axes = axes(surface);
    let n = coedges.len();
    if !axes.iter().any(|axis| axis.closed) {
        return;
    }
    let gaps = (0..n).filter(|&i| !meet(&coedges[i], &coedges[(i + 1) % n], &axes)).collect::<Vec<_>>();
    if gaps.len() > 1 {
        return;
    }
    // A loop that goes round a tip runs down to it and back along one edge.
    let turn = (0..n).find(|&i| {
        let (here, next) = (&coedges[i], &coedges[(i + 1) % n]);
        n > 2 && here.edge == next.edge && here.reversed != next.reversed
    });
    let first = gaps.first().copied().or(turn).map_or(0, |gap| gap + 1);
    for step in 1..n {
        let (before, at) = ((first + step - 1) % n, (first + step) % n);
        let end = coedges[before].pcurve.control_points[coedges[before].pcurve.control_points.len() - 1].clone();
        for (k, axis) in axes.iter().enumerate().filter(|(_, axis)| axis.closed) {
            let span = axis.high - axis.low;
            let turns = ((end[k] - coedges[at].pcurve.control_points[0][k]) / span).round();
            if turns != 0. {
                coedges[at].pcurve.control_points.iter_mut().for_each(|p| p[k] += turns * span);
            }
        }
    }
    for (k, axis) in axes.iter().enumerate().filter(|(_, axis)| axis.closed) {
        let span = axis.high - axis.low;
        let values = || coedges.iter().flat_map(|c| &c.pcurve.control_points).map(|p| p[k]);
        let (min, max) = values().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let turns = -(((min + max) - (axis.low + axis.high)) / 2. / span).round();
        if turns != 0. {
            coedges.iter_mut().flat_map(|c| &mut c.pcurve.control_points).for_each(|p| p[k] += turns * span);
        }
        // The sum of a period and the joined ends leave a curve slightly off the border.
        for p in coedges.iter_mut().flat_map(|c| &mut c.pcurve.control_points) {
            for border in [axis.low, axis.high] {
                if (p[k] - border).abs() <= 1e-9 * span {
                    p[k] = border;
                }
            }
        }
    }
}

/// Vertices beside the seam of a closed face lean its seam edge a little out of the chart.
/// Everything as near to the seam as the furthest of it goes onto the seam, when the curves still
/// follow their edges. Left as it is, a strip
/// of the face would lie outside of the chart, so then the file needs a coarser tolerance.
pub(super) fn settle_seam(coedges: &mut [Coedge], edges: &[Edge], surface: &Surface, tolerance_mm: f64) -> Result<()> {
    // Only a face that closes along an edge has a seam there: the loop runs along that edge twice,
    // one turn apart. Any other loop just crosses the seam, and a sector ends beside it.
    let has_seam = |k: usize, span: f64| {
        let place = |c: &Coedge| {
            let points = &c.pcurve.control_points;
            points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64
        };
        coedges.iter().enumerate().any(|(i, one)| {
            let mut twins = coedges[..i].iter().filter(|other| other.edge == one.edge);
            twins.any(|other| ((place(one) - place(other)).abs() - span).abs() <= LARGEST_LEAN * span)
        })
    };
    let axes = axes(surface);
    let seams = [0, 1].map(|k| axes[k].closed && has_seam(k, axes[k].high - axes[k].low));
    for (k, axis) in axes.iter().enumerate().filter(|&(k, _)| seams[k]) {
        let points = || coedges.iter().flat_map(|c| &c.pcurve.control_points);
        let out = points().map(|p| (axis.low - p[k]).max(p[k] - axis.high)).fold(0_f64, f64::max);
        let span = axis.high - axis.low;
        if out == 0. || out > LARGEST_LEAN * span {
            continue;
        }
        // A loop that starts beside the seam and goes round once ends as far behind it. It may
        // stay there when its curves do not follow it onto the seam.
        let (min, max) = points().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        let round = [min, max].iter().all(|end| points().filter(|p| (p[k] - end).abs() <= 1e-9 * span).count() > 1);
        let whole_turn = round && (max - min - span).abs() <= 1e-9 * span;
        let border = |x: f64| [axis.low, axis.high].into_iter().find(|b| (x - b).abs() <= 2. * out);
        let mut settled = coedges.to_vec();
        let mut proof = Ok(());
        for coedge in &mut settled {
            let mut moved = false;
            for p in &mut coedge.pcurve.control_points {
                if let Some(to) = border(p[k]) && p[k] != to {
                    p[k] = to;
                    moved = true;
                }
            }
            if moved && proof.is_ok() {
                proof = follows(coedge, &edges[coedge.edge].curve, surface, tolerance_mm);
            }
        }
        match proof {
            Ok(()) => coedges.clone_from_slice(&settled),
            Err(_) if whole_turn => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// A curve on a face that was moved must still agree with its edge, as a written copy will be read.
fn follows(coedge: &Coedge, edge: &Curve, surface: &Surface, tolerance_mm: f64) -> Result<()> {
    const WORK: usize = 20_000;
    let within = tolerance_mm * (1. - 1e-3);
    let proof = nurbs_core::curve_surface_agreement::verify(edge, &coedge.pcurve, surface, coedge.reversed, within, WORK)?;
    if proof.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
        return Err(refuse("a seam edge leaves its curve when it is laid onto the seam of its face"));
    }
    Ok(())
}

/// Move the ends of neighbouring curves to a common point. `rebuilt[i]` tells whether the
/// curve of coedge `i` may move; a curve written in the file stays as authored. Ends that
/// are further apart than the tolerance in space are left for the model check to refuse.
pub(super) fn join_loop(coedges: &mut [Coedge], rebuilt: &[bool], surface: &Surface, tolerance_mm: f64) -> Result<()> {
    let axes = axes(surface);
    for i in 0..coedges.len() {
        let next = (i + 1) % coedges.len();
        if !rebuilt[i] && !rebuilt[next] {
            continue;
        }
        let (Some(end), Some(start)) = (coedges[i].pcurve.control_points.last(), coedges[next].pcurve.control_points.first())
        else {
            continue;
        };
        let (end, start) = ([end[0], end[1]], [start[0], start[1]]);
        // `turns` is the whole number of periods between the two representatives.
        let mut turns = [0.; 2];
        let mut target = [0.; 2];
        let mut apart = false;
        let mut near = true;
        for (k, axis) in axes.iter().enumerate() {
            let span = axis.high - axis.low;
            if axis.closed {
                turns[k] = ((start[k] - end[k]) / span).round() * span;
            }
            let gap = start[k] - turns[k] - end[k];
            apart |= gap.abs() > MET;
            near &= gap.abs() <= LARGEST_SHARE * span;
            target[k] = match (rebuilt[i], rebuilt[next]) {
                (false, _) => end[k],
                (_, false) => start[k] - turns[k],
                _ if axis.on_border(end[k]) => end[k],
                _ if axis.on_border(start[k]) => start[k] - turns[k],
                _ => end[k] + gap / 2.,
            };
        }
        if !apart || !near {
            continue;
        }
        let inside = |uv: [f64; 2]| -> [f64; 2] { std::array::from_fn(|k| uv[k].clamp(axes[k].low, axes[k].high)) };
        let moved = |from: [f64; 2], to: [f64; 2]| -> Result<f64> {
            let (from, to) = (inside(from), inside(to));
            let a = surface.evaluate(from[0], from[1])?.point;
            let b = surface.evaluate(to[0], to[1])?.point;
            Ok(a.iter().zip(&b).fold(0_f64, |sum, (a, b)| sum.hypot(a - b)))
        };
        let shifted = [target[0] + turns[0], target[1] + turns[1]];
        if moved(end, target)? > tolerance_mm || moved(start, shifted)? > tolerance_mm {
            continue;
        }
        if rebuilt[i] && let Some(p) = coedges[i].pcurve.control_points.last_mut() {
            p.copy_from_slice(&target);
        }
        if rebuilt[next] && let Some(p) = coedges[next].pcurve.control_points.first_mut() {
            p.copy_from_slice(&shifted);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane() -> Surface {
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 10., 10.],
            knots_v: vec![0., 0., 10., 10.],
            control_points: vec![vec![vec![0., 0., 0.], vec![0., 10., 0.]], vec![vec![10., 0., 0.], vec![10., 10., 0.]]],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        }
    }

    fn triangle(miss: f64) -> Vec<Coedge> {
        let line = |a: [f64; 2], b: [f64; 2]| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap();
        vec![
            Coedge::new(0, false, line([1., 1.], [5., 1. + miss])),
            Coedge::new(1, false, line([5., 1.], [5., 5.])),
            Coedge::new(2, false, line([5., 5.], [1., 1.])),
        ]
    }

    fn ends(wire: &[Coedge]) -> [Vec<f64>; 2] {
        [wire[0].pcurve.control_points[1].clone(), wire[1].pcurve.control_points[0].clone()]
    }

    #[test]
    fn rebuilt_ends_meet_halfway_within_the_tolerance() {
        let mut wire = triangle(0.004);
        join_loop(&mut wire, &[true; 3], &plane(), 0.01).unwrap();
        let [a, b] = ends(&wire);
        assert_eq!(a, b);
        assert!((a[1] - 1.002).abs() < 1e-12);
    }

    #[test]
    fn a_loop_across_the_seam_becomes_continuous() {
        let circle = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.],
            control_points: [[1., 0.], [1., 1.], [0., 1.], [-1., 1.], [-1., 0.], [-1., -1.], [0., -1.], [1., -1.], [1., 0.]]
                .map(|p| vec![p[0], p[1], 0.])
                .to_vec(),
            weights: [1., 0.5_f64.sqrt()].into_iter().cycle().take(9).collect(),
            periodic: false,
        };
        let tube = Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: circle.knots.clone(),
            knots_v: vec![0., 0., 1., 1.],
            control_points: circle.control_points.iter().map(|p| vec![p.clone(), vec![p[0], p[1], 1.]]).collect(),
            weights: circle.weights.iter().map(|w| vec![*w; 2]).collect(),
            periodic_u: false,
            periodic_v: false,
        };
        let line = |a: [f64; 2], b: [f64; 2]| Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap();
        let mut wire = vec![
            Coedge::new(0, false, line([2.5, 0.], [4., 0.])),
            Coedge::new(1, false, line([0., 0.], [1., 0.])),
            Coedge::new(2, false, line([1., 0.], [1., 1.])),
            Coedge::new(3, false, line([1., 1.], [-1.5, 1.])),
            Coedge::new(4, false, line([2.5, 1.], [2.5, 0.])),
        ];
        assert!(!is_continuous(&wire, &tube));
        unroll_loop(&mut wire, &tube);
        assert!(is_continuous(&wire, &tube));
        assert_eq!(wire[1].pcurve.control_points, vec![vec![4., 0.], vec![5., 0.]]);
        assert_eq!(wire[4].pcurve.control_points[0], wire[3].pcurve.control_points[1]);
    }

    #[test]
    fn an_authored_curve_does_not_move() {
        let mut wire = triangle(0.004);
        join_loop(&mut wire, &[true, false, false], &plane(), 0.01).unwrap();
        assert_eq!(ends(&wire), [vec![5., 1.], vec![5., 1.]]);
    }

    #[test]
    fn a_gap_wider_than_the_tolerance_stays() {
        let mut wire = triangle(0.004);
        join_loop(&mut wire, &[true; 3], &plane(), 0.001).unwrap();
        assert_eq!(ends(&wire), [vec![5., 1.004], vec![5., 1.]]);
    }
}
