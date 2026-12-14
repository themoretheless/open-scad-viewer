//! Shared finite rectangle clipping in a retained affine UV chart. Both
//! isolated contacts and positive-length pieces keep their source clocks.
use super::*;
use UnresolvedReason::{
    BoundaryCrossing as AMBIGUOUS, BudgetExceeded as LIMIT, NearCoincidence as NUMERIC,
};
use nurbs_core::curve_plane::{Classification, inspect_with_exact_budget};
use nurbs_numerics::exact_products::sum_sign;
type Decision<T> = std::result::Result<T, UnresolvedReason>;

pub(super) fn inside(p: &[f64], d: &[f64; 4]) -> bool {
    (0..2).all(|k| d[2 * k] <= p[k] && p[k] <= d[2 * k + 1])
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Event {
    pub bounds: [f64; 2],
    edge: [Option<f64>; 2],
}

impl Event {
    fn endpoint(t: f64) -> Self {
        Self {
            bounds: [t, t],
            edge: [None; 2],
        }
    }
    pub fn parameter(self) -> f64 {
        self.bounds[0].midpoint(self.bounds[1])
    }
    pub fn constrain(self, mut uv: [f64; 2]) -> [f64; 2] {
        for (p, fixed) in uv.iter_mut().zip(self.edge) {
            if let Some(x) = fixed {
                *p = x;
            }
        }
        uv
    }
}

/// Equal binary64 brackets alone do not identify a shared corner. Nonzero
/// proportional residual polynomials do, since both have one isolated root
/// in the bracket and use the same positive weights.
fn same_corner(c: &Curve, [a, b]: [Option<f64>; 2]) -> bool {
    let [Some(x), Some(y)] = [a, b] else {
        return false;
    };
    let Some(p) = c.control_points.iter().find(|p| p[0] != x && p[1] != y) else {
        return false;
    };
    c.control_points.iter().all(|q| {
        sum_sign(&[
            (p[0], q[1]),
            (-p[0], y),
            (-x, q[1]),
            (-p[1], q[0]),
            (p[1], x),
            (y, q[0]),
        ])
        .is_eq()
    })
}

fn ordered(c: &Curve, mut raw: Vec<Event>) -> Decision<Vec<Event>> {
    raw.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
    let mut cuts: Vec<Event> = Vec::with_capacity(raw.len());
    let mut proportional = None;
    for event in raw {
        if let Some(prev) = cuts.last_mut()
            && prev.bounds[1] >= event.bounds[0]
        {
            if prev.bounds != event.bounds {
                return Err(AMBIGUOUS);
            }
            let mut merged = prev.edge;
            for (p, new) in merged.iter_mut().zip(event.edge) {
                if p.is_some() && new.is_some() && *p != new {
                    return Err(AMBIGUOUS);
                }
                *p = p.or(new);
            }
            if event.bounds[0] != event.bounds[1] {
                let same = proportional.get_or_insert_with(|| (merged, same_corner(c, merged)));
                if same.0 != merged {
                    *same = (merged, same_corner(c, merged));
                }
                if !same.1 {
                    return Err(AMBIGUOUS);
                }
            }
            prev.edge = merged;
        } else {
            cuts.push(event);
        }
    }
    Ok(cuts)
}

/// Preserve an exactly representable cut even when the enclosing interval
/// from outward-rounded division has an asymmetric midpoint.
fn linear_cut(c: &Curve, i: usize, k: usize, edge: f64) -> Option<[f64; 2]> {
    use num_rational::BigRational as Q;
    use num_traits::ToPrimitive;
    let q = Q::from_float;
    let h = |j: usize| Some((q(c.control_points[j][k])? - q(edge)?) * q(c.weights[j])?);
    let (a, b) = (h(i - 1)?, h(i)?);
    if a == b {
        return None;
    }
    let t = q(c.knots[i])? + (q(c.knots[i + 1])? - q(c.knots[i])?) * &a / (&a - b);
    let v = t.to_f64()?;
    let nominal = q(v)?;
    Some([
        if nominal > t { v.next_down() } else { v },
        if nominal < t { v.next_up() } else { v },
    ])
}

fn events(c: &Curve, d: [f64; 4], options: Options, boxes: &mut usize) -> Decision<Vec<Event>> {
    let mut raw = Vec::from(c.domain().map(Event::endpoint));
    let mut exact_work = nurbs_core::curve_plane::DEFAULT_EXACT_WORK;
    for (k, &edge) in d.iter().enumerate() {
        let axis = k / 2;
        if c.control_points.iter().all(|p| p[axis] < edge)
            || c.control_points.iter().all(|p| p[axis] > edge)
        {
            continue;
        }
        if *boxes >= options.max_boxes {
            return Err(LIMIT);
        }
        let mut normal = [0.; 3];
        normal[axis] = 1.;
        let result = inspect_with_exact_budget(
            c,
            normal,
            edge,
            options.parameter_tolerance,
            options.max_boxes - *boxes,
            exact_work,
        )
        .map_err(|_| AMBIGUOUS)?;
        *boxes += result.work;
        exact_work = exact_work.saturating_sub(result.exact_predicate_work);
        if !result.coverage_resolved {
            return Err(
                if *boxes >= options.max_boxes || result.exact_predicate_budget_exhausted {
                    LIMIT
                } else {
                    AMBIGUOUS
                },
            );
        }
        let mut fixed = [None; 2];
        fixed[axis] = Some(edge);
        for cell in result.cells {
            if let Some(mut bounds) = cell.root_parameter_bounds() {
                if c.degree == 1
                    && bounds[0] < bounds[1]
                    && let Some([lo, hi]) = linear_cut(c, cell.span, axis, edge)
                {
                    bounds = [bounds[0].max(lo), bounds[1].min(hi)];
                    if bounds[0] > bounds[1] {
                        return Err(NUMERIC);
                    }
                }
                if bounds[1] - bounds[0] > options.parameter_tolerance {
                    return Err(AMBIGUOUS);
                }
                raw.push(Event {
                    bounds,
                    edge: fixed,
                });
            } else if cell.classification == Classification::Coincident {
                raw.extend(cell.domain.map(|t| Event {
                    bounds: [t, t],
                    edge: fixed,
                }));
            }
        }
    }
    ordered(c, raw)
}

pub(super) fn clip(
    c: &Curve,
    d: [f64; 4],
    options: Options,
    boxes: &mut usize,
) -> Decision<Vec<[Event; 2]>> {
    if c.control_points.iter().all(|p| inside(p, &d)) {
        return Ok(vec![c.domain().map(Event::endpoint)]);
    }
    let cuts = events(c, d, options, boxes)?;
    let sample = |t| {
        c.evaluate_validated(t)
            .map(|jet| [jet.point[0], jet.point[1]])
            .map_err(|_| NUMERIC)
    };
    let mut ranges: Vec<[Event; 2]> = Vec::new();
    for (i, &event) in cuts.iter().enumerate() {
        if *boxes >= options.max_boxes {
            return Err(LIMIT);
        }
        *boxes += 1;
        let previous = ranges.last_mut().filter(|p| p[1].bounds == event.bounds);
        if let Some(&next) = cuts.get(i + 1) {
            let between = event.bounds[1].midpoint(next.bounds[0]);
            if !(event.bounds[1] < between && between < next.bounds[0]) {
                return Err(AMBIGUOUS);
            }
            if inside(&sample(between)?, &d) {
                if let Some(last) = previous {
                    last[1] = next;
                } else {
                    ranges.push([event, next]);
                }
                continue;
            }
        }
        // A rounded evaluation can put the root just outside the very edge
        // which its enclosure proves it hits. Only the other axis can reject it.
        if previous.is_none() && inside(&event.constrain(sample(event.parameter())?), &d) {
            ranges.push([event, event]);
        }
    }
    Ok(ranges)
}

pub(super) fn projected(mut c: Curve, frame: AffineFrame) -> Result<Curve> {
    for p in &mut c.control_points {
        let [x, y] = frame.project(point3(p))?;
        *p = vec![x, y, 0.];
    }
    c.validate()?;
    Ok(c)
}
