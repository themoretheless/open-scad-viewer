use super::ExactPcurveSpan;
use crate::{Error, Result};
use num_rational::BigRational as Q;
use num_traits::Zero;
use std::cmp::Ordering;

type Pole = [Q; 3];

fn positive_span(span: &ExactPcurveSpan) -> bool {
    (2..=32).contains(&span.poles.len()) && span.poles.iter().all(|p| p[2] > Q::zero())
}

/// Compare successive projected Cartesian poles without dividing by weights.
/// Ordered pole ratios imply strict monotonicity on the open span if at least
/// one inequality is strict: the derivative numerator is a sum of the
/// pairwise difference terms multiplied by positive Bernstein products.
pub fn exact_pcurve_span_projection_order(
    span: &ExactPcurveSpan,
    direction: [&Q; 2],
) -> Option<Ordering> {
    if !positive_span(span) {
        return None;
    }
    let projected: Vec<_> = span
        .poles
        .iter()
        .map(|p| &p[0] * direction[0] + &p[1] * direction[1])
        .collect();
    let mut order = Ordering::Equal;
    for i in 1..span.poles.len() {
        let current =
            (&projected[i] * &span.poles[i - 1][2]).cmp(&(&projected[i - 1] * &span.poles[i][2]));
        if current == Ordering::Equal {
            continue;
        }
        if order != Ordering::Equal && order != current {
            return None;
        }
        order = current;
    }
    Some(order)
}

/// Prove that two consecutive positive-weight spans meet only at the exact
/// final pole of the incoming span and initial pole of the outgoing span.
pub fn exact_pcurve_spans_share_only_join(
    incoming: &ExactPcurveSpan,
    outgoing: &ExactPcurveSpan,
) -> bool {
    if !positive_span(incoming) || !positive_span(outgoing) {
        return false;
    }
    let origin = incoming.poles.last().unwrap();
    let offsets = |span: &ExactPcurveSpan| -> Vec<[Q; 2]> {
        span.poles
            .iter()
            .map(|pole| {
                std::array::from_fn(|axis| &pole[axis] * &origin[2] - &origin[axis] * &pole[2])
            })
            .collect()
    };
    let a = offsets(incoming);
    let b = offsets(outgoing);
    if b[0].iter().any(|coordinate| !coordinate.is_zero()) {
        return false;
    }
    let separates = |axis: [&Q; 2]| {
        let sign = |v: &[Q; 2]| (&v[0] * axis[0] + &v[1] * axis[1]).cmp(&Q::zero());
        let a_end = sign(&a[0]);
        let b_end = sign(b.last().unwrap());
        a_end != Ordering::Equal
            && b_end == a_end.reverse()
            && a.iter().all(|v| sign(v) != b_end)
            && b.iter().all(|v| sign(v) != a_end)
    };
    // A rational direction with opposite signed dot products at the
    // two endpoints also covers right-angle joins, where either individual
    // endpoint direction can put the other endpoint on the dividing line.
    let first = &a[0];
    let last = b.last().unwrap();
    let dot = |p: &[Q; 2], q: &[Q; 2]| &p[0] * &q[0] + &p[1] * &q[1];
    let xy = dot(first, last);
    let ax = dot(last, last) + &xy;
    let bx = dot(first, first) + xy;
    let mixed: [Q; 2] = std::array::from_fn(|k| &first[k] * &ax - &last[k] * &bx);
    if separates([&mixed[0], &mixed[1]]) {
        return true;
    }
    a.iter()
        .chain(&b)
        .any(|v| separates([&v[0], &v[1]]) || separates([&-&v[1], &v[0]]))
}

/// Exhaustion leaves a pair unresolved. A positive result covers the entire
/// closed span pair, so a shared endpoint cannot be classified as separated.
pub struct SpanSeparation {
    pub separated: bool,
    pub cells: usize,
}

pub fn separate_exact_pcurve_spans(
    first: &ExactPcurveSpan,
    second: &ExactPcurveSpan,
    max_cells: usize,
) -> Result<SpanSeparation> {
    if !positive_span(first) || !positive_span(second) || !(1..=4096).contains(&max_cells) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Exact span separation requires positive weights and bounded work",
        ));
    }
    let mut pending = vec![(first.poles.clone(), second.poles.clone(), 0usize)];
    let mut cells = 0;
    while let Some((a, b, depth)) = pending.pop() {
        if cells == max_cells {
            return Ok(SpanSeparation {
                separated: false,
                cells,
            });
        }
        cells += 1;
        let a_bounds = bounds(&a);
        let b_bounds = bounds(&b);
        if (0..2).any(|axis| {
            a_bounds[axis][1] < b_bounds[axis][0] || b_bounds[axis][1] < a_bounds[axis][0]
        }) {
            continue;
        }
        if depth == 32 {
            return Ok(SpanSeparation {
                separated: false,
                cells,
            });
        }
        if depth % 2 == 0 {
            let [left, right] = bisect(a);
            pending.push((right, b.clone(), depth + 1));
            pending.push((left, b, depth + 1));
        } else {
            let [left, right] = bisect(b);
            pending.push((a.clone(), right, depth + 1));
            pending.push((a, left, depth + 1));
        }
    }
    Ok(SpanSeparation {
        separated: true,
        cells,
    })
}

fn bounds(poles: &[Pole]) -> [[Q; 2]; 2] {
    std::array::from_fn(|axis| {
        let first = &poles[0][axis] / &poles[0][2];
        poles
            .iter()
            .skip(1)
            .fold([first.clone(), first], |[lo, hi], p| {
                let coordinate = &p[axis] / &p[2];
                [lo.min(coordinate.clone()), hi.max(coordinate)]
            })
    })
}

fn bisect(mut poles: Vec<Pole>) -> [Vec<Pole>; 2] {
    let len = poles.len();
    let two = Q::from_integer(2.into());
    let mut left = Vec::with_capacity(len);
    let mut right = Vec::with_capacity(len);
    for width in (1..=len).rev() {
        left.push(poles[0].clone());
        right.push(poles[width - 1].clone());
        for i in 0..width - 1 {
            poles[i] = std::array::from_fn(|axis| (&poles[i][axis] + &poles[i + 1][axis]) / &two);
        }
    }
    right.reverse();
    [left, right]
}
