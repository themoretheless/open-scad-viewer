//! Recover exact original parameter and world coordinates on affine knot cells.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedEndpoint {
    pub parameters: [Q; 4],
    pub world: [Q; 3],
}

pub(super) struct AffineCell {
    pub(super) range: [[Q; 2]; 2],
    origin: P,
    derivative: [P; 2],
}

pub(super) fn cells(surface: &crate::Surface, enclosure: [[f64; 2]; 2]) -> Option<Vec<AffineCell>> {
    if surface.periodic_u || surface.periodic_v {
        return None;
    }
    let q = |x| Q::from_float(x).unwrap();
    let axis = |knots: &[f64], degree, count, [lo, hi]: [f64; 2]| {
        (degree..count)
            .filter_map(|i: usize| {
                (knots[i] < knots[i + 1] && knots[i] <= hi && lo <= knots[i + 1])
                    .then(|| [q(knots[i]), q(knots[i + 1])])
            })
            .collect::<Vec<_>>()
    };
    let us = axis(
        &surface.knots_u,
        surface.degree_u,
        surface.control_points.len(),
        enclosure[0],
    );
    let vs = axis(
        &surface.knots_v,
        surface.degree_v,
        surface.control_points[0].len(),
        enclosure[1],
    );
    if !(1..=16).contains(&(us.len() * vs.len())) {
        return None;
    }
    let mut cells = Vec::new();
    for u in us {
        for v in &vs {
            let net = sb::cell(surface, u.clone(), v.clone()).ok()?;
            if net.len() != 2
                || net.iter().any(|row| row.len() != 2)
                || net.iter().flatten().any(|pole| pole[3] != net[0][0][3])
            {
                return None;
            }
            let p = sb::point(&net[0][0]);
            let du = sub(&sb::point(&net[1][0]), &p);
            let dv = sub(&sb::point(&net[0][1]), &p);
            if add(&add(&p, &du), &dv) != sb::point(&net[1][1]) {
                return None;
            }
            let derivative = [
                du.map(|x| x / (&u[1] - &u[0])),
                dv.map(|x| x / (&v[1] - &v[0])),
            ];
            let origin = std::array::from_fn(|axis| {
                &p[axis] - &derivative[0][axis] * &u[0] - &derivative[1][axis] * &v[0]
            });
            cells.push(AffineCell {
                range: [u.clone(), v.clone()],
                origin,
                derivative,
            });
        }
    }
    Some(cells)
}

impl AffineCell {
    pub(super) fn lift(&self, uv: &[Q; 2]) -> P {
        std::array::from_fn(|axis| {
            &self.origin[axis]
                + &self.derivative[0][axis] * &uv[0]
                + &self.derivative[1][axis] * &uv[1]
        })
    }
}
/// A singleton coordinate of the sealed root enclosure supplies an exact
/// station. All overlapping knot cells must admit exact affine checks.
pub(super) fn recover(
    surfaces: [&crate::Surface; 2],
    enclosure: [[f64; 2]; 4],
) -> Option<ExactMixedEndpoint> {
    let first = cells(surfaces[0], [enclosure[0], enclosure[1]])?;
    let second = cells(surfaces[1], [enclosure[2], enclosure[3]])?;
    let q = |x| Q::from_float(x).unwrap();
    for fixed in 0..4 {
        if enclosure[fixed][0] != enclosure[fixed][1] {
            continue;
        }
        let station = q(enclosure[fixed][0]);
        let mut result = None;
        let mut unproved = false;
        for a in &first {
            for b in &second {
                let range = [&a.range[0], &a.range[1], &b.range[0], &b.range[1]];
                if station < range[fixed][0] || station > range[fixed][1] {
                    continue;
                }
                let Some(parameters) = solve(a, b, fixed, &station) else {
                    unproved = true;
                    continue;
                };
                if (0..4).any(|axis| {
                    parameters[axis] < range[axis][0]
                        || parameters[axis] > range[axis][1]
                        || parameters[axis] < q(enclosure[axis][0])
                        || parameters[axis] > q(enclosure[axis][1])
                }) {
                    continue;
                }
                let next = endpoint(a, parameters);
                if result.as_ref().is_some_and(|old| old != &next) {
                    unproved = true;
                }
                result = Some(next);
            }
        }
        if !unproved && result.is_some() {
            return result;
        }
    }
    None
}

fn solve(a: &AffineCell, b: &AffineCell, fixed: usize, station: &Q) -> Option<[Q; 4]> {
    let unknown: Vec<_> = (0..4).filter(|&axis| axis != fixed).collect();
    let columns = [
        a.derivative[0].clone(),
        a.derivative[1].clone(),
        b.derivative[0].clone().map(|value| -value),
        b.derivative[1].clone().map(|value| -value),
    ];
    let rhs = std::array::from_fn(|axis| {
        &b.origin[axis] - &a.origin[axis] - &columns[fixed][axis] * station
    });
    let [x, y, z] = [unknown[0], unknown[1], unknown[2]].map(|axis| &columns[axis]);
    let det = dot(x, &cross(y, z));
    if det.is_zero() {
        return None;
    }
    let mut parameters = std::array::from_fn(|_| station.clone());
    for (axis, value) in unknown.iter().copied().zip([
        dot(&rhs, &cross(y, z)),
        dot(x, &cross(&rhs, z)),
        dot(x, &cross(y, &rhs)),
    ]) {
        parameters[axis] = value / &det;
    }
    Some(parameters)
}

fn endpoint(cell: &AffineCell, parameters: [Q; 4]) -> ExactMixedEndpoint {
    let world = std::array::from_fn(|axis| {
        &cell.origin[axis]
            + &cell.derivative[0][axis] * &parameters[0]
            + &cell.derivative[1][axis] * &parameters[1]
    });
    ExactMixedEndpoint { parameters, world }
}

/// The resulting polyline has exact world and UV endpoints for each affine
/// span. All its points solve both original graphs inside the qualified chart.
pub(super) fn trace(
    surfaces: [&crate::Surface; 2],
    chart: [[f64; 2]; 4],
    fixed: usize,
    ends: [&ExactMixedEndpoint; 2],
) -> Option<Vec<ExactMixedEndpoint>> {
    for surface in surfaces {
        for (knots, degree, count) in [
            (
                &surface.knots_u,
                surface.degree_u,
                surface.control_points.len(),
            ),
            (
                &surface.knots_v,
                surface.degree_v,
                surface.control_points[0].len(),
            ),
        ] {
            if knots
                .chunk_by(|a, b| a == b)
                .any(|run| knots[degree] < run[0] && run[0] < knots[count] && run.len() > degree)
            {
                return None;
            }
        }
    }
    let first = cells(surfaces[0], [chart[0], chart[1]])?;
    let second = cells(surfaces[1], [chart[2], chart[3]])?;
    let forward = ends[0].parameters[fixed] < ends[1].parameters[fixed];
    let [begin, finish] = if forward { ends } else { [ends[1], ends[0]] };
    let domain = [&begin.parameters[fixed], &finish.parameters[fixed]];
    let q = |x| Q::from_float(x).unwrap();
    let mut segments = Vec::new();
    for a in &first {
        for b in &second {
            let Some(origin) = solve(a, b, fixed, &Q::zero()) else {
                continue;
            };
            let direction = solve(a, b, fixed, &Q::one())?
                .into_iter()
                .zip(&origin)
                .map(|(point, zero)| point - zero)
                .collect::<Vec<_>>();
            let mut span = [domain[0].clone(), domain[1].clone()];
            for (axis, range) in a.range.iter().chain(&b.range).enumerate() {
                let lo = range[0].clone().max(q(chart[axis][0]));
                let hi = range[1].clone().min(q(chart[axis][1]));
                if lo > hi
                    || (direction[axis].is_zero() && (origin[axis] < lo || origin[axis] > hi))
                {
                    span[1] = span[0].clone();
                    break;
                }
                if !direction[axis].is_zero() {
                    let low = (lo - &origin[axis]) / &direction[axis];
                    let high = (hi - &origin[axis]) / &direction[axis];
                    let (low, high) = if low <= high {
                        (low, high)
                    } else {
                        (high, low)
                    };
                    span[0] = span[0].clone().max(low);
                    span[1] = span[1].clone().min(high);
                }
            }
            if span[0] < span[1] {
                segments.push(span.map(|station| {
                    endpoint(
                        a,
                        std::array::from_fn(|axis| &origin[axis] + &direction[axis] * &station),
                    )
                }));
            }
        }
    }
    segments.sort_by(|a, b| a[0].parameters[fixed].cmp(&b[0].parameters[fixed]));
    segments.dedup();
    let mut output = vec![begin.clone()];
    for [start, end] in segments {
        if output.last()? != &start {
            return None;
        }
        output.push(end);
    }
    if output.len() < 2 || output.last()? != finish {
        return None;
    }
    if !forward {
        output.reverse();
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_keeps_the_uv_bend_across_a_natural_knot() {
        let mut a = crate::cuboid([0.; 3], [1.; 3]).unwrap().faces[2]
            .surface
            .clone();
        a.knots_u = vec![0., 0., 0.5, 1., 1.];
        a.control_points
            .insert(1, vec![vec![0.5, 0., 0.25], vec![0.5, 0., 1.25]]);
        a.weights.insert(1, vec![1.; 2]);
        a.validate().unwrap();
        let b = crate::cuboid([0., -0.5, -0.5], [1., 0.5, 0.5])
            .unwrap()
            .faces[1]
            .surface
            .clone();
        let q = |x| Q::from_float(x).unwrap();
        let make_end = |x| ExactMixedEndpoint {
            parameters: [x, 0.375, x, 0.5].map(q),
            world: [x, 0., 0.5].map(q),
        };
        let ends = [make_end(0.25), make_end(0.75)];
        let trace = trace([&a, &b], [[0., 1.]; 4], 0, [&ends[0], &ends[1]]).unwrap();
        assert_eq!(trace.len(), 3);
        assert_eq!(trace[1].parameters, [0.5, 0.25, 0.5, 0.5].map(q));
        assert_eq!(trace[1].world, [0.5, 0., 0.5].map(q));
    }
}
