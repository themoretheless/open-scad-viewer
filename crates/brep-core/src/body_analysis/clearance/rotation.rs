//! Continuous rotation about a fixed axis. The body is checked at the middle
//! of each angular cell. No point of it leaves that pose by more than the
//! chord of the half cell at its distance from the axis, so the gap found in
//! the middle, less that chord, holds over the whole cell. A shift proportional
//! to the angle turns the way into a screw and adds its own part to the chord.
//!
//! The half-angle tangent `t` is the parameter: with it the rotation is the
//! rational quaternion `(1, t·n)`, and every bound follows from interval
//! arithmetic without trigonometry. Quarter turns keep `t` within `0..1`.
use super::{
    Clearance, Decision, Input, bounds, evaluate, initial, invalid, points, validate_limits,
};
use crate::{Model, Result, solid_audit::audit_solid};
use nurbs_core::interval_eval::{Interval as I, box_distance};
use nurbs_intersect::vec3::norm;

type V = [f64; 3];
const MAX_INTERVALS: usize = 1024;
const MAX_DEPTH: usize = 18;
const MAX_DEGREES: f64 = 3600.;
/// Relative rounding of the share of the way read from `atan`, with a wide margin.
const SHARE_ROUNDING: f64 = 1e-14;

/// A turn about an axis, with a shift that grows in proportion to the angle.
#[derive(Clone, Copy, Debug)]
pub struct Screw {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    /// Signed angle of the whole way.
    pub degrees: f64,
    /// Shift by the end of the way.
    pub shift_mm: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct TurnInterval {
    /// Signed angles from the start, degrees.
    pub degrees: [f64; 2],
    /// The check in the middle of the interval. Its request includes the chord.
    pub clearance: Clearance,
    /// Largest way of a point of the body from the middle to either end.
    pub reach_mm: f64,
}

#[derive(Clone, Debug)]
pub struct Turn {
    pub model: Option<Model>,
    pub decision: Decision,
    pub requested_mm: f64,
    pub certified_until_degrees: Option<f64>,
    pub lower_mm: Option<f64>,
    pub placement_error_mm: f64,
    pub intervals: Vec<TurnInterval>,
    pub cells: usize,
    pub work_used: usize,
    pub input_self_intersection_complete: [bool; 2],
}

struct Axis {
    origin: V,
    unit: V,
}

fn length(v: &[I; 3]) -> Result<f64> {
    Ok(box_distance(v, &[I::point(0.); 3])?.1)
}

impl Axis {
    /// Rotation matrix after `quarters` quarter turns and the half-angle tangent `t`.
    fn matrix(&self, quarters: usize, t: f64) -> Result<[[I; 3]; 3]> {
        let n = self.unit.map(I::point);
        let mut square = I::point(0.);
        for x in n {
            square = square.add(x.mul(x)?)?;
        }
        // All factors share the axis, so the quaternion stays `(w, s·n)`.
        let (mut w, mut s) = (I::point(1.), I::point(0.));
        for step in std::iter::repeat_n(1., quarters).chain([t]) {
            let step = I::point(step);
            (w, s) = (w.sub(s.mul(step)?.mul(square)?)?, w.mul(step)?.add(s)?);
        }
        let size = w.mul(w)?.add(s.mul(s)?.mul(square)?)?;
        let two = I::point(2.);
        let turn = two.mul(w)?.mul(s)?.div(size)?;
        let bend = two.mul(s)?.mul(s)?.div(size)?;
        let zero = I::point(0.);
        let cross = [
            [zero, zero.sub(n[2])?, n[1]],
            [n[2], zero, zero.sub(n[0])?],
            [zero.sub(n[1])?, n[0], zero],
        ];
        let mut out = [[zero; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                let mut twice = n[i].mul(n[j])?;
                if i == j {
                    twice = twice.sub(square)?;
                }
                out[i][j] = turn.mul(cross[i][j])?.add(bend.mul(twice)?)?;
                if i == j {
                    out[i][j] = out[i][j].add(I::point(1.))?;
                }
            }
        }
        Ok(out)
    }

    /// The rotated body and the largest distance of a stored pole from its true place.
    /// Positive rational bases carry that bound to every point of the body.
    fn place(&self, body: &Model, quarters: usize, t: f64, shift: V) -> Result<(Model, f64)> {
        let exact = self.matrix(quarters, t)?;
        let nominal = exact.map(|row| row.map(|x| 0.5 * x.lo + 0.5 * x.hi));
        let mut out = body.clone();
        let apply = |p: &mut [f64]| {
            let d = [
                p[0] - self.origin[0],
                p[1] - self.origin[1],
                p[2] - self.origin[2],
            ];
            for k in 0..3 {
                p[k] =
                    self.origin[k] + shift[k] + (0..3).map(|j| nominal[k][j] * d[j]).sum::<f64>();
            }
        };
        for v in &mut out.vertices {
            apply(&mut v.point);
        }
        for p in out
            .edges
            .iter_mut()
            .flat_map(|e| &mut e.curve.control_points)
        {
            apply(p);
        }
        for p in out
            .faces
            .iter_mut()
            .flat_map(|f| f.surface.control_points.iter_mut().flatten())
        {
            apply(p);
        }
        let mut worst = 0f64;
        for (p, q) in points(body).zip(points(&out)) {
            if q.iter().any(|x| !x.is_finite()) {
                return Err(invalid("Placed pole exceeds numeric range"));
            }
            let mut miss = [I::point(0.); 3];
            for k in 0..3 {
                let mut place = I::point(self.origin[k])
                    .add(I::point(shift[k]))?
                    .sub(I::point(q[k]))?;
                for j in 0..3 {
                    place = place
                        .add(exact[k][j].mul(I::point(p[j]).sub(I::point(self.origin[j]))?)?)?;
                }
                miss[k] = place;
            }
            worst = worst.max(length(&miss)?);
        }
        Ok((out, worst))
    }

    /// Largest distance of the body from the axis, times the stored length of the axis vector.
    fn radius(&self, body: &Model) -> Result<f64> {
        let n = self.unit.map(I::point);
        let mut most = 0f64;
        for p in points(body) {
            let mut d = [I::point(0.); 3];
            for k in 0..3 {
                d[k] = I::point(p[k]).sub(I::point(self.origin[k]))?;
            }
            let mut arm = [I::point(0.); 3];
            for (k, out) in arm.iter_mut().enumerate() {
                let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                *out = d[i].mul(n[j])?.sub(d[j].mul(n[i])?)?;
            }
            most = most.max(length(&arm)?);
        }
        Ok(most)
    }
}

/// Chord between half-angle tangents `a` and `b` of one quarter turn.
fn chord(radius: f64, a: f64, b: f64) -> Result<f64> {
    let step = I::point(b).sub(I::point(a))?;
    // `1 + a·b·|n|²` is at least one; the stored axis is a unit vector only to rounding.
    Ok(I::point(2.).mul(I::point(radius))?.mul(step)?.hi)
}

/// Carry `moving` along the screw. The placed body is returned only when the
/// gap to `fixed` is proved for the whole way.
pub fn rotate(
    moving: &Model,
    fixed: &Model,
    screw: Screw,
    minimum_mm: f64,
    max_work: usize,
) -> Result<Turn> {
    let Screw {
        origin,
        axis: direction,
        degrees,
        shift_mm: shift,
    } = screw;
    validate_limits(minimum_mm, max_work)?;
    let size = norm(direction);
    if !(size.is_finite() && size > 1e-150 && origin.iter().all(|x| x.is_finite())) {
        return Err(invalid(
            "Give a finite origin and a nonzero direction of the axis",
        ));
    }
    if !(degrees.is_finite() && degrees != 0. && degrees.abs() <= MAX_DEGREES) {
        return Err(invalid("Give a nonzero angle of at most 3600 degrees"));
    }
    let way = length(&shift.map(I::point))?;
    if !way.is_finite() {
        return Err(invalid("Give a finite shift"));
    }
    let sign = degrees.signum();
    let axis = Axis {
        origin,
        unit: direction.map(|x| x * sign / size),
    };
    let a = Input::new(moving)?;
    let b = Input::new(fixed)?;
    let complete = [a.complete, b.complete];
    let radius = axis.radius(moving)?;
    let quarters = (degrees.abs() / 90.).floor() as usize;
    let rest = degrees.abs() - 90. * quarters as f64;
    let last = (rest.to_radians() / 2.).tan();
    let (model, error) = axis.place(moving, quarters, last, shift)?;
    let mut result = Turn {
        model: None,
        decision: Decision::Inconclusive,
        requested_mm: minimum_mm,
        certified_until_degrees: None,
        lower_mm: None,
        placement_error_mm: error,
        intervals: Vec::new(),
        cells: 0,
        work_used: 0,
        input_self_intersection_complete: complete,
    };
    let angle = |quarter: usize, t: f64| {
        if quarter == quarters && t == last {
            degrees
        } else {
            sign * (90. * quarter as f64 + 2. * t.atan().to_degrees())
        }
    };
    let share = |quarter: usize, t: f64| angle(quarter, t) / degrees;
    let cost = points(moving).count();
    let mut lower = f64::INFINITY;
    for quarter in 0..=quarters {
        let end = if quarter < quarters { 1. } else { last };
        if end <= 0. {
            continue;
        }
        let mut stack = vec![([0., end], 0usize)];
        while let Some(([from, to], depth)) = stack.pop() {
            let middle = 0.5 * from + 0.5 * to;
            let left = max_work - result.work_used;
            let at = [from, middle, to].map(|t| share(quarter, t));
            let slide = (way * (at[2] - at[1]).max(at[1] - at[0]) + way * SHARE_ROUNDING).next_up();
            let mut cell = TurnInterval {
                degrees: [angle(quarter, from), angle(quarter, to)],
                clearance: initial(minimum_mm, complete),
                reach_mm: (chord(radius, from, middle)?.max(chord(radius, middle, to)?) + slide)
                    .next_up(),
            };
            if left <= cost || result.cells >= MAX_INTERVALS {
                cell.clearance.decision = Decision::WorkLimit;
                result.decision = Decision::WorkLimit;
                result.intervals.push(cell);
                return Ok(result);
            }
            let (pose, error) = axis.place(moving, quarter, middle, shift.map(|x| x * at[1]))?;
            let slack = (cell.reach_mm + error).next_up();
            let input = Input {
                model: &pose,
                hull: bounds(&pose),
                complete: a.complete,
            };
            let mut check = evaluate(
                &input,
                &b,
                (minimum_mm + slack).next_up(),
                left - cost,
                true,
            )?;
            check.work_used += cost;
            result.cells += 1;
            result.work_used += check.work_used;
            // A close pair refutes the gap only when it is close at the middle itself.
            let refuted = check
                .vertex_upper_mm
                .is_some_and(|upper| (upper + error).next_up() < minimum_mm);
            if check.decision == Decision::VertexBelowMinimum && !refuted {
                check.decision = Decision::Inconclusive;
            }
            if check.decision == Decision::Inconclusive
                && depth < MAX_DEPTH
                && from < middle
                && middle < to
            {
                stack.push(([middle, to], depth + 1));
                stack.push(([from, middle], depth + 1));
                continue;
            }
            let decision = check.decision;
            if decision == Decision::Clear {
                lower = lower.min((check.lower_mm - slack).next_down());
                result.certified_until_degrees = Some(cell.degrees[1]);
            }
            cell.clearance = check;
            result.intervals.push(cell);
            if decision != Decision::Clear {
                result.decision = decision;
                return Ok(result);
            }
        }
    }
    model.validate_continuous(200_000)?;
    audit_solid(&model)?;
    result.model = Some(model);
    result.lower_mm = Some(lower);
    result.decision = Decision::Clear;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cuboid, cylinder, transform};

    fn moved(model: Model, by: V) -> Model {
        transform::affine(
            &model,
            [
                [1., 0., 0., by[0]],
                [0., 1., 0., by[1]],
                [0., 0., 1., by[2]],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    }
    fn door() -> Model {
        cuboid([0., 0., 0.], [10., 1., 5.]).unwrap()
    }
    fn screw(axis: V, degrees: f64, shift_mm: V) -> Screw {
        Screw {
            origin: [0.; 3],
            axis,
            degrees,
            shift_mm,
        }
    }
    fn turn(fixed: &Model, degrees: f64, gap: f64) -> Turn {
        rotate(
            &door(),
            fixed,
            screw([0., 0., 2.], degrees, [0.; 3]),
            gap,
            1_000_000,
        )
        .unwrap()
    }

    #[test]
    fn a_door_swings_past_a_post_only_with_the_gap_it_has() {
        // The far corner runs on a radius of √101; the post begins at x = 7.5 on the diagonal.
        let post = moved(cylinder(0.5, 5.).unwrap(), [8., 8., 0.]);
        let gap = 128f64.sqrt() - 0.5 - 101f64.sqrt();
        // The proof sees the square of poles around the post, whose corner is nearer.
        let proved = 112.5f64.sqrt() - 101f64.sqrt();
        let open = turn(&post, 90., 0.95 * proved);
        assert_eq!(
            open.decision,
            Decision::Clear,
            "{gap} {:?}",
            open.intervals.last()
        );
        assert!(open.lower_mm.unwrap() <= gap && open.certified_until_degrees == Some(90.));
        assert!(open.placement_error_mm < 1e-13);
        let far = open
            .model
            .unwrap()
            .vertices
            .iter()
            .map(|v| v.point[1])
            .fold(0., f64::max);
        assert!((far - 10.).abs() < 1e-12);
        let shut = turn(&post, 90., 1.2 * gap);
        assert!(shut.model.is_none() && shut.decision != Decision::Clear);
        assert!(shut.certified_until_degrees.unwrap() < 50.);
    }

    #[test]
    fn a_blocked_way_is_refused_though_both_ends_are_free() {
        let post = moved(cylinder(0.5, 5.).unwrap(), [5., 5., 0.]);
        for degrees in [90., -330., 360.] {
            let blocked = turn(&post, degrees, 0.1);
            assert!(
                blocked.model.is_none() && blocked.decision != Decision::Clear,
                "{degrees}"
            );
        }
        // The other way round to the left stays free.
        let free = turn(&post, -180., 0.1);
        assert_eq!(
            free.decision,
            Decision::Clear,
            "{:?}",
            free.intervals.last()
        );
        let left = free
            .model
            .unwrap()
            .vertices
            .iter()
            .map(|v| v.point[0])
            .fold(0., f64::min);
        assert!((left + 10.).abs() < 1e-12);
    }

    #[test]
    fn angles_and_axes_out_of_range_are_refused() {
        let post = moved(cylinder(0.5, 5.).unwrap(), [30., 0., 0.]);
        for (axis, degrees) in [
            ([0.; 3], 10.),
            ([0., 0., 1.], 0.),
            ([0., 0., 1.], 3601.),
            ([0., 0., 1.], f64::NAN),
        ] {
            assert_eq!(
                rotate(&door(), &post, screw(axis, degrees, [0.; 3]), 0.1, 1000)
                    .unwrap_err()
                    .code,
                "BREP_CLEARANCE_INVALID"
            );
        }
        let tired = rotate(&door(), &post, screw([0., 0., 1.], 90., [0.; 3]), 0.1, 20).unwrap();
        assert_eq!(tired.decision, Decision::WorkLimit);
    }

    #[test]
    fn a_door_that_rises_as_it_turns_passes_over_a_low_post() {
        let post = moved(cylinder(0.5, 2.).unwrap(), [5., 5., 0.]);
        assert_ne!(turn(&post, 90., 1.).decision, Decision::Clear);
        let lift = screw([0., 0., 1.], 90., [0., 0., 10.]);
        let open = rotate(&door(), &post, lift, 1., 1_000_000).unwrap();
        assert_eq!(
            open.decision,
            Decision::Clear,
            "{:?}",
            open.intervals.last()
        );
        let points = &open.model.as_ref().unwrap().vertices;
        let low = points.iter().map(|v| v.point[2]).fold(f64::MAX, f64::min);
        let far = points.iter().map(|v| v.point[1]).fold(0., f64::max);
        assert!((low - 10.).abs() < 1e-12 && (far - 10.).abs() < 1e-12);
        // Lifted the other way it runs into a slab below on the last degrees only.
        let slab = moved(
            cuboid([-20., -20., -1.], [20., 20., 0.]).unwrap(),
            [0., 0., -9.5],
        );
        let sink = screw([0., 0., 1.], 720., [0., 0., -10.]);
        let stop = rotate(&door(), &slab, sink, 0.5, 1_000_000).unwrap();
        assert!(stop.model.is_none());
        let reached = stop.certified_until_degrees.unwrap();
        assert!((640. ..=648.).contains(&reached), "{reached}");
    }
}
