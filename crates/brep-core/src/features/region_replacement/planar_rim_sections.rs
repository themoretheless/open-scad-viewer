//! Rational quarter-round section proposals for a horizontal quadratic Bezier rim.
use super::{cubic_offset_rail, refused};
use nurbs_core::{Result, curve::Curve, surface::Surface};

pub fn planar_rim_sections(
    source: &Curve,
    top: f64,
    radius: f64,
    tolerance: f64,
    cells: usize,
) -> Result<Vec<Surface>> {
    source.validate()?;
    let [lo, hi] = source.domain();
    if !top.is_finite()
        || !radius.is_finite()
        || radius <= 0.
        || source.degree != 2
        || source.periodic
        || source.knots != [lo, lo, lo, hi, hi, hi]
        || source.control_points[0].len() != 2
    {
        return Err(refused(
            "Expected a planar quadratic Bezier rim and a positive section radius",
        ));
    }
    let spans = cubic_offset_rail(source, radius, tolerance, cells)?;
    let homogeneous: [[f64; 3]; 3] = std::array::from_fn(|i| {
        let w = source.weights[i];
        [
            w * source.control_points[i][0],
            w * source.control_points[i][1],
            w,
        ]
    });
    let blossom = |a: f64, b: f64| -> [f64; 3] {
        let u = (a - lo) / (hi - lo);
        let v = (b - lo) / (hi - lo);
        std::array::from_fn(|k| {
            (1. - v) * ((1. - u) * homogeneous[0][k] + u * homogeneous[1][k])
                + v * ((1. - u) * homogeneous[1][k] + u * homogeneous[2][k])
        })
    };
    spans
        .into_iter()
        .map(|span| {
            let [a, b] = span.curve.domain();
            let local = [blossom(a, a), blossom(a, b), blossom(b, b)];
            let mut rows = Vec::with_capacity(6);
            let mut weights = Vec::with_capacity(6);
            // Bernstein product of the quadratic source denominator and cubic rail.
            for (k, denom) in [1., 5., 10., 10., 5., 1.].into_iter().enumerate() {
                let mut wall = [0.; 2];
                let mut cap = [0.; 2];
                let mut h = 0.;
                for (i, p) in local.iter().enumerate() {
                    let Some(j) = k.checked_sub(i).filter(|j| *j <= 3) else {
                        continue;
                    };
                    let factor = [1., 2., 1.][i] * [1., 3., 3., 1.][j] / denom;
                    h += factor * p[2];
                    for axis in 0..2 {
                        wall[axis] += factor * p[axis];
                        cap[axis] += factor * p[2] * span.curve.control_points[j][axis];
                    }
                }
                let [x, y] = wall.map(|v| v / h);
                rows.push(vec![
                    vec![x, y, top - radius],
                    vec![x, y, top],
                    vec![cap[0] / h, cap[1] / h, top],
                ]);
                weights.push(vec![h, h * std::f64::consts::FRAC_1_SQRT_2, h]);
            }
            let surface = Surface {
                degree_u: 5,
                degree_v: 2,
                knots_u: [vec![a; 6], vec![b; 6]].concat(),
                knots_v: vec![0., 0., 0., 1., 1., 1.],
                control_points: rows,
                weights,
                periodic_u: false,
                periodic_v: false,
            };
            surface.validate()?;
            Ok(surface)
        })
        .collect()
}

/// Join the original rational Bezier charts without fitting or changing their
/// parameter intervals. Keep the edge curves within the kernel's pole limit.
pub fn join_planar_rim_sections(sections: &[Surface]) -> Result<Vec<Surface>> {
    if sections.is_empty() {
        return Err(refused("Expected at least one rim section"));
    }
    for section in sections {
        section.validate()?;
        let k = &section.knots_u;
        if section.degree_u != 5
            || section.degree_v != 2
            || section.periodic_u
            || section.periodic_v
            || section.control_points.len() != 6
            || k[..6].iter().any(|t| *t != k[0])
            || k[6..].iter().any(|t| *t != k[6])
            || section.knots_v != [0., 0., 0., 1., 1., 1.]
        {
            return Err(refused(
                "Expected clamped degree-five by degree-two Bezier rim sections",
            ));
        }
    }
    for pair in sections.windows(2) {
        if pair[0].knots_u.last() != pair[1].knots_u.first()
            || pair[0].control_points.last() != pair[1].control_points.first()
            || pair[0].weights.last() != pair[1].weights.first()
        {
            return Err(refused(
                "Adjacent rim sections do not share a rational boundary row",
            ));
        }
    }
    // Match the face partition used by the closed flange qualification (241 poles).
    sections
        .chunks(48)
        .map(|chunk| {
            let mut joined = chunk[0].clone();
            for next in &chunk[1..] {
                joined.knots_u.pop();
                joined.knots_u.extend_from_slice(&next.knots_u[6..]);
                joined
                    .control_points
                    .extend_from_slice(&next.control_points[1..]);
                joined.weights.extend_from_slice(&next.weights[1..]);
            }
            joined.validate()?;
            Ok(joined)
        })
        .collect()
}
