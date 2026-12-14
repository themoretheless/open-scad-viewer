//! Convert circular support angles to the same rational quadrant clock in
//! space and in each chart. A new equal-sweep arc would have the same locus
//! but a different pointwise map on a partial quadrant.
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

pub(super) fn shore(t: f64) -> f64 {
    if t.abs() <= 1e-11 {
        0.
    } else if (t.abs() - TAU).abs() <= 1e-11 {
        TAU
    } else {
        t.rem_euclid(TAU)
    }
}

fn angle([x, y]: [f64; 2]) -> Result<f64> {
    let theta = y.atan2(x).rem_euclid(TAU);
    let cardinal = (theta / FRAC_PI_2).round() * FRAC_PI_2;
    chart_units::rational_angle(if (theta - cardinal).abs() <= 1e-12 {
        cardinal.rem_euclid(TAU)
    } else {
        theta
    })
}

pub(super) fn interval(points: [[f64; 2]; 2], forward: bool) -> Result<[f64; 2]> {
    let [mut a, mut b] = points.map(angle);
    if !forward {
        std::mem::swap(&mut a, &mut b);
    }
    let a = a?;
    let mut b = b?;
    if b == 0. && a != 0. {
        b = TAU;
    }
    if a >= b {
        return Err(refuse(
            "Circular EDGE_CURVE needs a split at the angular chart seam",
        ));
    }
    Ok(if forward { [a, b] } else { [b, a] })
}

pub(super) fn arc<const N: usize>(
    entities: &BTreeMap<usize, Entity>,
    circle: usize,
    scale: f64,
    points: [[f64; N]; 2],
    basis: &Curve,
) -> Result<Curve> {
    if points[0] == points[1] {
        return Ok(basis.clone());
    }
    let ("CIRCLE", [_, placement, rad]) = call(entities, circle)? else {
        return Err(refuse("Expected a STEP circle support"));
    };
    let (o, x, y) = axis2(entities, one_ref(placement, "Circle frame")?, N, scale)?;
    let r = number(rad, "Circle radius")? * scale;
    let mut q = [[0.; 2]; 2];
    for (slot, p) in q.iter_mut().zip(points) {
        let dot = |a: &[f64]| (0..N).map(|i| (p[i] - o[i]) * a[i]).sum::<f64>();
        let (u, v) = (dot(&x), dot(&y));
        let residual = (0..N)
            .map(|i| (p[i] - o[i] - u * x[i] - v * y[i]).powi(2))
            .sum::<f64>();
        if !residual.is_finite() || residual > 1e-14 || (u.hypot(v) - r).abs() > 1e-7 {
            return Err(refuse("EDGE_CURVE endpoint lies outside CIRCLE support"));
        }
        *slot = [u, v];
    }
    let a = angle(q[0])? / FRAC_PI_2;
    let b = angle(q[1])? / FRAC_PI_2;
    if a < b {
        return basis.trim(a, b);
    }
    if a == b {
        return Err(refuse("Empty circular arc between distinct STEP vertices"));
    }
    if b == 0. {
        return basis.trim(a, 4.);
    }
    // Exact continuation through zero. Share the seam endpoint, preserving
    // the multiplicity and width of each quadrant on both sides.
    let mut extended = basis.clone();
    extended.knots.pop();
    extended
        .knots
        .extend(basis.knots[3..].iter().map(|t| t + 4.));
    extended.weights.extend_from_slice(&basis.weights[1..]);
    extended
        .control_points
        .extend_from_slice(&basis.control_points[1..]);
    extended.trim(a, 4. + b)
}

pub(super) fn meridian(points: [[f64; 2]; 2], sphere: bool, forward: bool) -> Result<[f64; 2]> {
    if !sphere {
        return interval(points, forward);
    }
    let latitude = |q| -> Result<f64> {
        let v = angle(q)?;
        let v = if v > std::f64::consts::PI { v - TAU } else { v };
        if v.abs() > FRAC_PI_2 {
            return Err(refuse("Invalid sphere latitude"));
        }
        Ok(v)
    };
    let a = latitude(points[0])?;
    let b = latitude(points[1])?;
    if a == b || (b > a) != forward {
        return Err(refuse("Spherical meridian pcurve opposes curve_3d"));
    }
    Ok([a, b])
}
