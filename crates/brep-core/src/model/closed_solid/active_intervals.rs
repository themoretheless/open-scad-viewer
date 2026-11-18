//! Exact full-domain proof views of explicitly trimmed carrier geometry.
use crate::{Coedge, Curve, Error, Model, Result};
use num_rational::BigRational;
use num_traits::ToPrimitive;
use nurbs_core::curve_partition_agreement::verify_exact_bspline_restriction;

fn unproven(message: &str) -> Error {
    Error::new("BREP_CLOSED_SOLID_UNPROVED", message)
}

fn exact_polynomial_restriction(curve: &Curve, interval: [f64; 2]) -> Option<Curve> {
    let degree = curve.degree;
    let [start, end] = curve.domain();
    if !(1..=8).contains(&degree) || curve.control_points.len() != degree + 1
        || curve.weights.iter().any(|&w| w != curve.weights[0])
        || curve.knots[..=degree].iter().any(|&t| t != start)
        || curve.knots[degree + 1..].iter().any(|&t| t != end)
    {
        return None;
    }
    let q = BigRational::from_float;
    let start = q(start)?;
    let width = q(end)? - &start;
    let fraction = |t| Some((q(t)? - &start) / &width);
    let ends = [fraction(interval[0])?, fraction(interval[1])?];
    let one = q(1.)?;
    let mut piece = curve.clone();
    for (i, row) in piece.control_points.iter_mut().enumerate() {
        for (axis, coordinate) in row.iter_mut().enumerate() {
            let mut values = curve.control_points.iter().map(|p| q(p[axis])).collect::<Option<Vec<_>>>()?;
            for j in 0..degree {
                let t = &ends[usize::from(j >= degree - i)];
                let complement = &one - t;
                for k in 0..degree - j {
                    values[k] = &values[k] * &complement + &values[k + 1] * t;
                }
            }
            let exact = &values[0];
            let value = exact.to_f64()?;
            if q(value).as_ref() != Some(exact) { return None; }
            *coordinate = value;
        }
    }
    piece.knots = interval.into_iter().flat_map(|t| std::iter::repeat_n(t, degree + 1)).collect();
    Some(piece)
}

fn restriction(curve: &Curve, [start, end]: [f64; 2], work: &mut u64) -> Result<Curve> {
    let interval = [start.min(end), start.max(end)];
    if curve.periodic {
        return Err(unproven("Exact active solid proof requires nonperiodic curve restrictions"));
    }
    let mut piece = if interval == curve.domain() {
        curve.clone()
    } else {
        if *work == 0 {
            return Err(unproven("Active solid restriction proof work exhausted"));
        }
        let piece = match exact_polynomial_restriction(curve, interval) {
            Some(piece) => piece,
            None => curve.trim(interval[0], interval[1])?,
        };
        if piece.domain() != interval {
            return Err(unproven("Active solid restriction changed its source interval"));
        }
        let proof = verify_exact_bspline_restriction(curve, &piece, *work)?
            .ok_or_else(|| unproven("Active solid restriction has no exact proof"))?;
        *work -= proof.work_used;
        if proof.outcome != cad_predicates::BezierIdentity::Equal {
            return Err(unproven("Active solid restriction cannot be represented exactly"));
        }
        piece
    };
    if start > end {
        let sum = BigRational::from_float(start).unwrap() + BigRational::from_float(end).unwrap();
        for knot in &mut piece.knots {
            let exact = &sum - BigRational::from_float(*knot).unwrap();
            *knot = exact.to_f64()
                .filter(|&rounded| BigRational::from_float(rounded).as_ref() == Some(&exact))
                .ok_or_else(|| unproven("Active pcurve reflection exceeds exact knot precision"))?;
        }
        piece.knots.reverse();
        piece.control_points.reverse();
        piece.weights.reverse();
    }
    Ok(piece)
}

/// Material proofs may use clamped restrictions only after exact comparison
/// with the original curves. Keep every entity index in this private view
/// so the proof refers to the original incidence, charts and shell roles.
pub fn exact_active_edge_restrictions(model: &Model, work: &mut u64) -> Result<Model> {
    model.validate_active_edge_geometry()?;
    let windows = model.0.edge_intervals()?;
    let mut view = model.clone();
    for (edge, window) in view.edges.iter_mut().zip(&windows) {
        if let Some(window) = *window {
            edge.curve = restriction(&edge.curve, window, work)?;
        }
    }
    for c in view.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        let domain = windows[c.edge].unwrap_or_else(|| model.edges[c.edge].curve.domain());
        if let Some(trim) = c.trim().filter(|trim| trim.curve_parameter == domain) {
            if c.edge_interval().is_none() && c.pcurve.domain() == trim.pcurve_parameter {
                continue;
            }
            if trim.periodic_lift != [[0; 2]; 2] {
                return Err(unproven("Active solid restriction requires one native UV chart"));
            }
            *c = Coedge::new(c.edge, c.reversed, restriction(&c.pcurve, trim.pcurve_parameter, work)?);
        }
    }
    view.validate()?;
    Ok(view)
}
