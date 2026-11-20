//! Exact evaluation of a clamped coedge endpoint on its stored NURBS surface.
use brep_core::Model;
use num_rational::BigRational as Q;

fn evaluate(knots: &[f64], degree: usize, poles: &[Vec<Q>], parameter: f64) -> Option<Vec<Q>> {
    let n = poles.len();
    if degree >= n
        || knots.len() != n + degree + 1
        || parameter < knots[degree]
        || parameter > knots[n]
    {
        return None;
    }
    let span = if parameter == knots[n] {
        n - 1
    } else {
        knots.partition_point(|t| *t <= parameter).checked_sub(1)?
    };
    let mut row = poles.get(span - degree..=span)?.to_vec();
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = span - degree + j;
            let lo = Q::from_float(knots[i])?;
            let width = Q::from_float(knots[i + degree + 1 - r])? - &lo;
            if width <= Q::from_integer(0.into()) {
                return None;
            }
            let t = (Q::from_float(parameter)? - lo) / width;
            row[j] = row[j - 1]
                .iter()
                .zip(&row[j])
                .map(|(a, b)| a + &t * (b - a))
                .collect();
        }
    }
    row.pop()
}

pub fn audit(model: &Model) -> Vec<value_codec::Value> {
    let mut rows = Vec::new();
    for (face, f) in model.faces.iter().enumerate() {
        let s = &f.surface;
        for wire in std::iter::once(&f.outer).chain(&f.holes) {
            for c in &model.loops[*wire].coedges {
                let edge = &model.edges[c.edge];
                for end in 0..2 {
                    let vertex = edge.vertices[end];
                    let error = (|| {
                        if c.trim().is_some() || s.periodic_u || s.periodic_v {
                            return None;
                        }
                        let pc = &c.pcurve;
                        if pc.periodic || edge.curve.periodic {
                            return None;
                        }
                        let clamped = |k: &[f64], degree: usize| {
                            k[..=degree].iter().all(|t| *t == k[0])
                                && k[k.len() - degree - 1..]
                                    .iter()
                                    .all(|t| *t == k[k.len() - 1])
                        };
                        if !clamped(&pc.knots, pc.degree)
                            || !clamped(&edge.curve.knots, edge.curve.degree)
                        {
                            return None;
                        }
                        let pick = end ^ usize::from(c.reversed);
                        let uv = &pc.control_points[pick * (pc.control_points.len() - 1)];
                        let mut along_u = Vec::new();
                        for (row, weights) in s.control_points.iter().zip(&s.weights) {
                            let mut poles = Vec::new();
                            for (p, w) in row.iter().zip(weights) {
                                let w = Q::from_float(*w)?;
                                let mut h = p
                                    .iter()
                                    .map(|v| Q::from_float(*v).map(|x| x * &w))
                                    .collect::<Option<Vec<_>>>()?;
                                h.push(w);
                                poles.push(h);
                            }
                            along_u.push(evaluate(&s.knots_v, s.degree_v, &poles, uv[1])?);
                        }
                        let point = evaluate(&s.knots_u, s.degree_u, &along_u, uv[0])?;
                        if point.len() != 4 || point[3] <= Q::from_integer(0.into()) {
                            return None;
                        }
                        let mut surface_error = Q::from_integer(0.into());
                        let mut curve_error = surface_error.clone();
                        let pole =
                            &edge.curve.control_points[end * (edge.curve.control_points.len() - 1)];
                        for axis in 0..3 {
                            let reference = Q::from_float(model.vertices[vertex].point[axis])?;
                            let d = &point[axis] / &point[3] - &reference;
                            let e = Q::from_float(pole[axis])? - reference;
                            surface_error += d.clone().max(-d);
                            curve_error += e.clone().max(-e);
                        }
                        Some(surface_error.max(curve_error))
                    })();
                    let within = error
                        .as_ref()
                        .zip(Q::from_float(model.tolerance_mm))
                        .map(|(e, t)| e <= &t);
                    rows.push(
                        value_codec::json!({"face":face,"edge":c.edge,"vertex":vertex,"end":end,
                        "maxL1ErrorMm":error.map(|e|e.to_string()),"within":within}),
                    );
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_values_at_endpoints_internal_knot_and_interior() {
        let knots = [0., 0., 0., 0.5, 1., 1., 1.];
        let poles: Vec<_> = [0, 2, 4, 9]
            .into_iter()
            .map(|n| vec![Q::from_integer(n.into())])
            .collect();
        for (t, n, d) in [(0., 0, 1), (0.25, 7, 4), (0.5, 3, 1), (1., 9, 1)] {
            assert_eq!(
                evaluate(&knots, 2, &poles, t),
                Some(vec![Q::new(n.into(), d.into())])
            );
        }
    }
}
