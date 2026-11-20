use super::*;

/// Elevate the angular conic by multiplying its homogeneous controls by the
/// quintic station law. Tripled end coefficients preserve both section jets.
pub fn annular_section_bridge(
    s: [&Surface; 2],
    start: f64,
    end: f64,
    tolerance_mm: f64,
) -> Result<Surface> {
    let sweep = end - start;
    if !start.is_finite()
        || !end.is_finite()
        || !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
        || sweep.abs() < 1e-12
        || sweep.abs() > std::f64::consts::FRAC_PI_2
    {
        return Err(invalid("Invalid annular section sweep or tolerance"));
    }
    for (i, section) in s.iter().enumerate() {
        section.validate()?;
        if section.periodic_u
            || section.periodic_v
            || section.degree_v != 5
            || section.knots_v != [vec![0.; 6], vec![1.; 6]].concat()
            || section.control_points.len() != section.degree_u + 1
            || section.knots_u[..=section.degree_u]
                .iter()
                .any(|&x| x != 0.)
            || section.knots_u[section.degree_u + 1..]
                .iter()
                .any(|&x| x != 1.)
        {
            return Err(invalid(
                "Expected clamped Bezier sections with a quintic meridian",
            ));
        }
        let angle = [start, end][i];
        let row = if i == 0 { section.degree_u } else { 0 };
        for (p, &w) in section.control_points[row]
            .iter()
            .zip(&section.weights[row])
        {
            if p.len() != 3
                || w <= 0.
                || p[0] * angle.cos() + p[1] * angle.sin() <= 0.
                || (p[1] * angle.cos() - p[0] * angle.sin()).abs() > tolerance_mm
            {
                return Err(invalid(
                    "Section does not lie on the requested positive radial half-plane",
                ));
            }
        }
    }
    let w = ((end - start) / 2.).cos();
    let mut grid = vec![vec![vec![0.; 3]; 6]; 8];
    let mut weights = vec![vec![0.; 6]; 8];
    let left = s[0].degree_u;
    for (i, (angle, angular_weight)) in [(start, 1.), ((start + end) / 2., w), (end, 1.)]
        .into_iter()
        .enumerate()
    {
        for (j, station_weight) in [1., 5., 10., 10., 5., 1.].into_iter().enumerate() {
            let k = i + j;
            let from = usize::from(j >= 3);
            let row = if from == 0 { left } else { 0 };
            let factor = [1., 2., 1.][i] * station_weight / [1., 7., 21., 35., 35., 21., 7., 1.][k];
            for v in 0..6 {
                let p = &s[from].control_points[row][v];
                let radial = p[0].hypot(p[1]);
                let weight = s[from].weights[row][v] * factor;
                weights[k][v] += angular_weight * weight;
                grid[k][v][0] += angle.cos() * radial * weight;
                grid[k][v][1] += angle.sin() * radial * weight;
                grid[k][v][2] += angular_weight * weight * p[2];
            }
        }
    }
    for (row, ws) in grid.iter_mut().zip(&weights) {
        for (p, w) in row.iter_mut().zip(ws) {
            for x in p {
                *x /= w;
            }
        }
    }
    for (k, source, row) in [(0, s[0], left), (7, s[1], 0)] {
        grid[k] = source.control_points[row].clone();
        weights[k] = source.weights[row].clone();
    }
    let candidate = Surface {
        degree_u: 7,
        knots_u: [vec![0.; 8], vec![1.; 8]].concat(),
        control_points: grid,
        weights,
        ..s[0].clone()
    };
    candidate.validate()?;
    Ok(candidate)
}
