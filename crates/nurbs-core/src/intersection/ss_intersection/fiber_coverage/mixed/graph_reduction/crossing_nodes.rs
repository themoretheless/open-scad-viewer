//! Exact singular census for a coordinate line times a nonsingular conic.
use super::*;

fn power_line(mut row: Vec<Q>) -> Vec<Q> {
    let n = row.len() - 1;
    let mut choose = Q::from_integer(1.into());
    let mut coeffs = Vec::with_capacity(n + 1);
    for k in 0..=n {
        coeffs.push(&choose * &row[0]);
        if k == n {
            break;
        }
        row = row.windows(2).map(|p| &p[1] - &p[0]).collect();
        choose *= Q::new((n - k).into(), (k + 1).into());
    }
    coeffs
}

fn rational_sqrt(q: &Q) -> Option<Q> {
    if !q.is_positive() {
        return None;
    }
    let n = q.numer().sqrt();
    let d = q.denom().sqrt();
    let r = Q::new(n, d);
    (&r * &r == *q).then_some(r)
}

impl AffineGraphExclusion {
    pub(in crate::intersection::ss_intersection) fn axial_conic_section(
        &self,
    ) -> Result<Option<crate::ss_intersection::AxialConicSection>> {
        let Some((net, rect)) = self.aligned_gap(self.support)? else {
            return Ok(None);
        };
        if rect.iter().any(|r| r[0] >= r[1]) {
            return Ok(None);
        }
        let rows: Vec<_> = net.into_iter().map(power_line).collect();
        let cols: Vec<_> = (0..rows[0].len())
            .map(|j| power_line(rows.iter().map(|r| r[j].clone()).collect()))
            .collect();
        for axis in 0..2 {
            let coefficient = |i: usize, j: usize| {
                let (i, j) = if axis == 0 { (i, j) } else { (j, i) };
                cols.get(j)
                    .and_then(|c| c.get(i))
                    .cloned()
                    .unwrap_or_else(Q::zero)
            };
            if cols.iter().enumerate().any(|(j, col)| {
                col.iter()
                    .enumerate()
                    .any(|(i, c)| i + j > 3 && !c.is_zero())
            }) {
                return Ok(None);
            }
            let slope = coefficient(1, 2);
            if slope.is_zero() {
                continue;
            }
            let line = -coefficient(0, 2) / slope;
            if !line.is_positive() || line >= Q::from_integer(1.into()) {
                continue;
            }
            // Synthetic division in the first coordinate, coefficientwise
            // in the second. Vanishing remainders establish the identity.
            let mut quotient = vec![vec![Q::zero(); 4]; 3];
            let mut divides = true;
            for j in 0..4 {
                let mut leading = coefficient(3, j);
                for i in (0..3).rev() {
                    quotient[i][j] = leading.clone();
                    leading = coefficient(i, j) + &line * leading;
                }
                divides &= leading.is_zero();
            }
            if !divides {
                continue;
            }
            let c = |i: usize, j: usize| &quotient[i][j];
            let (a, b, d, e, f, g) = (c(2, 0), c(1, 1), c(0, 2), c(1, 0), c(0, 1), c(0, 0));
            let two = Q::from_integer(2.into());
            let four = &two * &two;
            // Four times the determinant of the symmetric conic matrix.
            let det = &four * a * d * g + b * e * f - a * f * f - d * e * e - g * b * b;
            if det.is_zero() {
                continue;
            }
            let linear = b * &line + f;
            let constant = a * &line * &line + e * &line + g;
            let Some(root) = rational_sqrt(&(&linear * &linear - &four * d * constant)) else {
                continue;
            };
            // Strict definiteness gives one ellipse. Excluding intersections
            // with all four full boundary lines confines it to this rectangle
            // once a single interior point is established.
            if &four * a * d <= b * b {
                continue;
            }
            let zero = Q::zero();
            let one = Q::from_integer(1.into());
            let misses = |qa: &Q, qb: Q, qc: Q| &qb * &qb < &four * qa * qc;
            if ![&zero, &one].iter().all(|&x| {
                misses(d, b * x + f, a * x * x + e * x + g)
                    && misses(a, b * x + e, d * x * x + f * x + g)
            }) {
                continue;
            }
            let native_map = std::array::from_fn(|k| {
                let r = &rect[k % 2];
                let [scale, offset] = &self.native_to_xy[k];
                [(&r[1] - &r[0]) / scale, (&r[0] - offset) / scale]
            });
            let station = |t: &Q| {
                std::array::from_fn(|k| {
                    &native_map[k][1] + &native_map[k][0] * if k % 2 == axis { &line } else { t }
                })
            };
            let mut roots = [
                (-&root - &linear) / (&two * d),
                (root - &linear) / (&two * d),
            ];
            roots.sort();
            if roots[0] <= zero || roots[1] >= one {
                continue;
            }
            return Ok(Some(crate::ss_intersection::AxialConicSection {
                ends: [station(&zero), station(&one)],
                crossings: roots.each_ref().map(station),
                coefficients: [a, b, d, e, f, g].map(Clone::clone),
                native_map,
                axis,
            }));
        }
        Ok(None)
    }
}
