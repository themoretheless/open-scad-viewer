use super::*;

// ---------------------------------------------------------------------------
// Cubic B-spline interpolation with a shared parameterization
// ---------------------------------------------------------------------------

/// Chord-length parameters in [0, 1].
pub(super) fn chord_parameters(points: &[[f64; 3]]) -> Vec<f64> {
    let mut t = vec![0.];
    for w in points.windows(2) {
        t.push(t.last().unwrap() + dist(w[0], w[1]));
    }
    let total = *t.last().unwrap();
    t.iter().map(|x| x / total).collect()
}

/// Clamped cubic B-spline through `data` at parameters `params`, with the
/// averaged knot vector. Rows of `data` may have any dimension.
fn solve_controls(params: &[f64], data: &[Vec<f64>]) -> Result<Curve> {
    let n = params.len();
    if n < 2 || data.len() != n {
        return Err(unsupported(
            "Tolerant Boolean: too few points to interpolate",
        ));
    }
    let dim = data[0].len();
    if !(params[0] == 0. && params[n - 1] == 1.)
        || !params.windows(2).all(|x| x[0] < x[1])
        || data
            .iter()
            .any(|row| row.len() != dim || !row.iter().all(|v| v.is_finite()))
    {
        return Err(unsupported(
            "Tolerant Boolean: invalid interpolation data or parameters",
        ));
    }
    if n == 2 {
        return Ok(Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: data.to_vec(),
            weights: vec![1., 1.],
            periodic: false,
        });
    }
    let degree = 3.min(n - 1);
    let mut knots = vec![0.; degree + 1];
    for j in 1..n - degree {
        let avg = params[j..j + degree].iter().sum::<f64>() / degree as f64;
        knots.push(avg);
    }
    knots.extend(std::iter::repeat_n(1., degree + 1));
    // Piegl & Tiller A2.1 / A2.2: span search and the nonzero basis
    // functions at t.
    let basis_row = |(i, &t): (usize, &f64)| -> Result<Row> {
        let span = knots
            .partition_point(|u| *u <= t)
            .saturating_sub(1)
            .min(n - 1);
        if span < degree || span < i || span > i + degree {
            return Err(unsupported(
                "Tolerant Boolean: interpolation parameter has no diagonal support",
            ));
        }
        let mut nb = [0.; 7];
        let mut left = [0.; 4];
        let mut right = [0.; 4];
        nb[0] = 1.;
        for j in 1..=degree {
            left[j] = t - knots[span + 1 - j];
            right[j] = knots[span + j] - t;
            let mut saved = 0.;
            for r in 0..j {
                let temp = nb[r] / (right[r + 1] + left[j - r]);
                nb[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            nb[j] = saved;
        }
        Ok(Row {
            first: span - degree,
            values: nb,
        })
    };
    let matrix = params
        .iter()
        .enumerate()
        .map(basis_row)
        .collect::<Result<Vec<_>>>()?;
    let control = band_solve(matrix, data.to_vec(), degree)
        .ok_or_else(|| unsupported("Tolerant Boolean: interpolation system is singular"))?;
    let curve = Curve {
        degree,
        knots,
        control_points: control,
        weights: vec![1.; n],
        periodic: false,
    };
    Ok(curve)
}

#[cfg(test)]
pub(super) fn interpolate(params: &[f64], data: &[Vec<f64>]) -> Result<Curve> {
    let curve = solve_controls(params, data)?;
    curve.validate()?;
    Ok(curve)
}

/// Insert an existing simple interior knot to multiplicity p. Subdivision
/// preserves the original cubic on both sides and the common endpoint is one
/// and the same control. The intermediate net can have seven coordinates
/// (XYZ, UV on A, UV on B) and is never handed to the public Curve API.
fn partition(mut net: Curve, split_loop: bool, out: &mut Vec<Curve>) -> Result<()> {
    let n = net.control_points.len();
    let p = net.degree;
    if n <= 256 && !split_loop {
        out.push(net);
        return Ok(());
    }
    let k = p + (n - p) / 2;
    if k <= p || k >= n || net.knots[k - 1] >= net.knots[k] || net.knots[k] >= net.knots[k + 1] {
        return Err(unsupported(
            "Tolerant Boolean: no regular interior knot for a chain split",
        ));
    }
    let t = net.knots[k];
    let cp = &mut net.control_points;
    for s in 1..p {
        let span = k + s - 1;
        cp.insert(k, cp[k - 1].clone());
        for j in (span - p + 1..k).rev() {
            let alpha = (t - net.knots[j]) / (net.knots[j + p] - net.knots[j]);
            if !(0. ..=1.).contains(&alpha) {
                return Err(unsupported("Tolerant Boolean: singular spline subdivision"));
            }
            for d in 0..cp[j].len() {
                cp[j][d] = (1. - alpha) * cp[j - 1][d] + alpha * cp[j][d];
            }
        }
        net.knots.insert(span + 1, t);
    }
    let right = Curve {
        degree: p,
        knots: std::iter::once(t)
            .chain(net.knots[k..].iter().copied())
            .collect(),
        control_points: cp[k - 1..].to_vec(),
        weights: vec![1.; n + p - k],
        periodic: false,
    };
    cp.truncate(k);
    net.weights.truncate(k);
    net.knots.truncate(k + p);
    net.knots.push(t);
    partition(net, false, out)?;
    partition(right, false, out)
}

pub(super) struct Span {
    pub(super) curve: Curve,
    pub(super) pcurve_a: Curve,
    pub(super) pcurve_b: Curve,
}
pub(super) struct Fitted {
    pub(super) spans: Vec<Span>,
    pub(super) deviation: f64,
}

/// Shared knots, pivoting, arithmetic and split parameters for all seven
/// coordinates. Each exported curve independently respects the 256-pole cap.
pub(super) fn interpolate_chain(points: &[TracePoint], params: &[f64]) -> Result<Vec<Span>> {
    let data: Vec<Vec<f64>> = points
        .iter()
        .map(|p| p.p.into_iter().chain(p.a).chain(p.b).collect())
        .collect();
    let net = solve_controls(params, &data)?;
    let closed = points[0].p == points[points.len() - 1].p;
    let mut parts = Vec::new();
    partition(net, closed, &mut parts)?;
    parts
        .into_iter()
        .map(|raw| {
            let net = crate::uv_regions::normalized(raw);
            let channel = |start: usize, end: usize| -> Result<Curve> {
                let curve = Curve {
                    control_points: net
                        .control_points
                        .iter()
                        .map(|v| v[start..end].to_vec())
                        .collect(),
                    degree: net.degree,
                    knots: net.knots.clone(),
                    weights: net.weights.clone(),
                    periodic: false,
                };
                curve.validate()?;
                Ok(curve)
            };
            Ok(Span {
                curve: channel(0, 3)?,
                pcurve_a: channel(3, 5)?,
                pcurve_b: channel(5, 7)?,
            })
        })
        .collect()
}

/// The support at row i lies in [i-p, i+p] for p <= 3. A pivot is
/// at most p rows down, so row k of U can extend only to k + 2p.
/// Index by actual column, including when two rows are exchanged.
#[derive(Clone, Copy)]
struct Row {
    first: usize,
    values: [f64; 7],
}
impl Row {
    fn at(self, j: usize) -> f64 {
        self.values
            .get(j.wrapping_sub(self.first))
            .copied()
            .unwrap_or(0.)
    }
}

/// Partial pivoting and elimination order match the dense solve. Apply each
/// operation to every coordinate at once, retaining O(n) time and storage.
fn band_solve(mut rows: Vec<Row>, mut rhs: Vec<Vec<f64>>, p: usize) -> Option<Vec<Vec<f64>>> {
    let n = rows.len();
    for col in 0..n {
        let bottom = n.min(col + p + 1);
        let pivot = (col..bottom)
            .max_by(|&i, &j| rows[i].at(col).abs().total_cmp(&rows[j].at(col).abs()))?;
        rows.swap(col, pivot);
        rhs.swap(col, pivot);
        let diag = rows[col].at(col);
        if diag.abs() < 1e-300 || !diag.is_finite() {
            return None;
        }
        for i in col + 1..bottom {
            let f = rows[i].at(col) / diag;
            if f == 0. {
                continue;
            }
            let mut next = Row {
                first: col + 1,
                values: [0.; 7],
            };
            for j in col + 1..n.min(col + 2 * p + 1) {
                next.values[j - col - 1] = rows[i].at(j) - f * rows[col].at(j);
            }
            rows[i] = next;
            for d in 0..rhs[col].len() {
                rhs[i][d] -= f * rhs[col][d];
            }
        }
    }
    for i in (0..n).rev() {
        for d in 0..rhs[i].len() {
            let mut v = rhs[i][d];
            for j in i + 1..n.min(i + 2 * p + 1) {
                v -= rows[i].at(j) * rhs[j][d];
            }
            rhs[i][d] = v / rows[i].at(i);
        }
    }
    Some(rhs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_rows_match_dense_partial_pivoting_including_swaps() {
        for n in 3usize..=45 {
            let p = 3.min(n - 1);
            let mut rows = Vec::new();
            for i in 0..n {
                let first = i.saturating_sub(p);
                let mut values = [0.; 7];
                for j in first..n.min(i + p + 1) {
                    values[j - first] = ((i * 83 + j * 37 + i * j * 193) % 97) as f64 / 101.;
                }
                if i == 0 {
                    values[0] = 0.;
                }
                rows.push(Row { first, values });
            }
            let rhs: Vec<_> = (0..n).map(|i| vec![i as f64, (i as f64).sin()]).collect();
            let matrix: Vec<Vec<f64>> = rows
                .iter()
                .map(|row| (0..n).map(|j| row.at(j)).collect())
                .collect();
            let result = band_solve(rows, rhs.clone(), p).unwrap();
            for d in 0..2 {
                let expected = solve(matrix.clone(), rhs.iter().map(|v| v[d]).collect()).unwrap();
                assert_eq!(
                    result.iter().map(|r| r[d]).collect::<Vec<_>>(),
                    expected,
                    "n={n}"
                );
            }
        }
    }

    #[test]
    fn long_nonuniform_curve_passes_every_sample() {
        let parameters: Vec<_> = (0..=4096).map(|i| (i as f64 / 4096.).powi(3)).collect();
        let data: Vec<_> = parameters
            .iter()
            .map(|&t| vec![t.cos(), (63. * t).sin(), t * t])
            .collect();
        let mut pieces = Vec::new();
        partition(
            solve_controls(&parameters, &data).unwrap(),
            false,
            &mut pieces,
        )
        .unwrap();
        assert!(pieces.len() > 16);
        let mut count = 0;
        for (k, part) in pieces.iter().enumerate() {
            let [lo, hi] = part.domain();
            let sampler = nurbs_core::curve::CurveSampler::new(part).unwrap();
            if k > 0 {
                let prev = &pieces[k - 1];
                assert_eq!(prev.domain()[1], lo);
                assert_eq!(prev.control_points.last(), part.control_points.first());
                let first = prev.evaluate(lo).unwrap().d1.unwrap();
                let second = part.evaluate(lo).unwrap().d1.unwrap();
                for (x, y) in first.iter().zip(second) {
                    assert!(
                        (x - y).abs() < 1e-6 * (1. + x.abs() + y.abs()),
                        "seam {k}: {x} {y}"
                    );
                }
            }
            while count < parameters.len() && parameters[count] <= hi {
                let p = sampler.point3(parameters[count]).unwrap();
                assert!(
                    p.iter()
                        .zip(&data[count])
                        .all(|(a, b)| (a - b).abs() < 1e-12)
                );
                count += 1;
            }
        }
        assert_eq!(count, parameters.len());
    }
}
