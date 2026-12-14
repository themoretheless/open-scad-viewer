use super::{Result, check, close};

/// Align the uniform sample lines with every required break, even for
/// non-unit parameter domains. Keep the requested grid away from each break
/// by the same tolerance used in the clipper.
pub(super) fn subdivide(n: usize, start: f64, span: f64, mut breaks: Vec<f64>) -> Result<Vec<f64>> {
    breaks.sort_by(f64::total_cmp);
    let mut previous = 0.;
    for b in &mut breaks {
        *b = (*b - start) / span;
        check(
            *b > previous && *b < 1. && !close(*b, previous) && !close(*b, 1.),
            "Surface parameter breaks are outside the chart or too close for the display grid.",
        )?;
        previous = *b;
    }
    let mut grid = Vec::with_capacity(n + 1 + breaks.len());
    let mut lines = breaks.into_iter().peekable();
    for i in 0..=n {
        let x = i as f64 / n as f64;
        let mut include = true;
        while lines.peek().is_some_and(|&b| b < x || close(b, x)) {
            let Some(b) = lines.next() else { break };
            include &= !close(b, x);
            grid.push(b);
        }
        if include {
            grid.push(x)
        }
    }
    Ok(grid)
}

/// Number of tensor cells before pole or seam identification, using exactly
/// the same knot snapping as tessellate. Accepts a validated parameter domain.
pub fn untrimmed_cells(
    domain: [f64; 4],
    breaks: &[Vec<f64>; 2],
    segments: [usize; 2],
) -> Result<usize> {
    let mut count = 1;
    for i in 0..2 {
        let lo = domain[2 * i];
        let span = domain[2 * i + 1] - lo;
        let n = segments[i];
        check(
            lo.is_finite() && span.is_finite() && span > 0. && (1..=128).contains(&n),
            "Invalid untrimmed grid domain or size",
        )?;
        let rows = if breaks[i].is_empty() {
            n
        } else {
            subdivide(n, lo, span, breaks[i].clone())?.len() - 1
        };
        count = usize::saturating_mul(count, rows);
    }
    Ok(count)
}

#[test]
fn break_lines_keep_their_exact_locations_and_do_not_duplicate_a_grid_line() {
    let k = 0.5 + 1e-13;
    assert_eq!(
        subdivide(4, 0., 1., vec![k, 0.125]).unwrap(),
        [0., 0.125, 0.25, k, 0.75, 1.]
    );
    assert_eq!(
        subdivide(1, -4., 8., vec![0., -3.]).unwrap(),
        [0., 0.125, 0.5, 1.]
    );
    for breaks in [vec![f64::NAN], vec![0.5, k], vec![1.]] {
        assert!(subdivide(2, 0., 1., breaks).is_err());
    }
}
