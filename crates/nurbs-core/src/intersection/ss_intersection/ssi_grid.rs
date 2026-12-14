//! Homogeneous control grids for surface/surface subdivision.
use super::*;

/// One subdivided surface rectangle's homogeneous control grid, stored flat
/// row-major together with its outward dehomogenized hull bounds and diagonal.
/// The flat layout makes both axis splits a pair of contiguous writes and lets
/// the hull be inherited by the children that do not split this operand.
#[derive(Clone)]
pub(super) struct SsiGrid {
    points: Vec<[f64; 4]>,
    rows: usize,
    cols: usize,
    lo: [f64; 3],
    hi: [f64; 3],
}
impl SsiGrid {
    pub(super) fn compute_bounds(points: &[[f64; 4]]) -> ([f64; 3], [f64; 3]) {
        // A common positive weight preserves coordinate order. Otherwise
        // divide each point by its own weight: combining unrelated extrema
        // inflates the bounds in proportion to translation from the origin.
        let mut w_lo = f64::INFINITY;
        let mut w_hi = f64::NEG_INFINITY;
        let mut p_lo = [f64::INFINITY; 3];
        let mut p_hi = [f64::NEG_INFINITY; 3];
        for p in points {
            w_lo = w_lo.min(p[3]);
            w_hi = w_hi.max(p[3]);
            for axis in 0..3 {
                p_lo[axis] = p_lo[axis].min(p[axis]);
                p_hi[axis] = p_hi[axis].max(p[axis]);
            }
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        if w_lo == w_hi && w_lo > 0. && w_lo.is_finite() {
            for axis in 0..3 {
                lo[axis] = (p_lo[axis] / w_lo).next_down();
                hi[axis] = (p_hi[axis] / w_lo).next_up();
            }
        } else {
            for p in points {
                for axis in 0..3 {
                    let x = p[axis] / p[3];
                    lo[axis] = lo[axis].min(next_down(x));
                    hi[axis] = hi[axis].max(next_up(x));
                }
            }
        }
        (lo, hi)
    }
    pub(super) fn new(points: Vec<[f64; 4]>, rows: usize, cols: usize) -> Self {
        debug_assert_eq!(points.len(), rows * cols);
        let (lo, hi) = Self::compute_bounds(&points);
        Self {
            points,
            rows,
            cols,
            lo,
            hi,
        }
    }
    /// Hull diagonal, computed only on the rare floor-resolution boxes.
    pub(super) fn diagonal(&self) -> f64 {
        next_up(
            (0..3)
                .map(|axis| {
                    let w = self.hi[axis] - self.lo[axis];
                    w * w
                })
                .sum::<f64>()
                .sqrt(),
        )
    }
    pub(super) fn from_surface(surface: &Surface) -> Self {
        let rows = surface.control_points.len();
        let cols = surface.control_points[0].len();
        let mut points = Vec::with_capacity(rows * cols);
        for (row, weights) in surface.control_points.iter().zip(&surface.weights) {
            for (p, w) in row.iter().zip(weights) {
                points.push([p[0] * w, p[1] * w, p[2] * w, *w]);
            }
        }
        Self::new(points, rows, cols)
    }
    pub(super) fn split_u(mut self) -> (SsiGrid, SsiGrid) {
        // Direct scatter into flat child grids. The left child reuses the
        // parent's point buffer: each column is read into a stack buffer before
        // its slot is overwritten, so only the right child allocates.
        let (n, m) = (self.rows, self.cols);
        let mut right = vec![[0.; 4]; n * m];
        let mut d = [[0.; 4]; 33];
        for col in 0..m {
            for row in 0..n {
                d[row] = self.points[row * m + col];
            }
            let mut len = n;
            self.points[col] = d[0];
            right[(n - 1) * m + col] = d[n - 1];
            let mut level = 0usize;
            while len > 1 {
                for j in 0..len - 1 {
                    let a = d[j];
                    let b = d[j + 1];
                    d[j] = std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
                }
                len -= 1;
                level += 1;
                self.points[level * m + col] = d[0];
                right[(n - 1 - level) * m + col] = d[len - 1];
            }
        }
        (SsiGrid::new(self.points, n, m), SsiGrid::new(right, n, m))
    }
    pub(super) fn split_v(mut self) -> (SsiGrid, SsiGrid) {
        let (n, m) = (self.rows, self.cols);
        let mut right = vec![[0.; 4]; n * m];
        let mut d = [[0.; 4]; 33];
        for row in 0..n {
            let base = row * m;
            d[..m].copy_from_slice(&self.points[base..base + m]);
            let mut len = m;
            self.points[base] = d[0];
            right[base + m - 1] = d[m - 1];
            let mut level = 0usize;
            while len > 1 {
                for j in 0..len - 1 {
                    let a = d[j];
                    let b = d[j + 1];
                    d[j] = std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
                }
                len -= 1;
                level += 1;
                self.points[base + level] = d[0];
                right[base + m - 1 - level] = d[len - 1];
            }
        }
        (SsiGrid::new(self.points, n, m), SsiGrid::new(right, n, m))
    }
}
/// Own the grid under an `Arc`, cloning only if it is shared by another queued
/// pair (the operand being split is normally uniquely owned).
pub(super) fn into_grid(grid: std::rc::Rc<SsiGrid>) -> SsiGrid {
    std::rc::Rc::try_unwrap(grid).unwrap_or_else(|arc| (*arc).clone())
}
pub(super) fn hulls_excluded(a: &SsiGrid, b: &SsiGrid) -> bool {
    (0..3).any(|axis| a.hi[axis] < b.lo[axis] || b.hi[axis] < a.lo[axis])
}

#[cfg(test)]
mod ss_split_scatter_tests {
    use super::*;
    use crate::intersection::split_homogeneous;

    type GridQuads = (
        Vec<[f64; 4]>,
        Vec<[f64; 4]>,
        Vec<[f64; 4]>,
        Vec<[f64; 4]>,
    );

    fn reference(points: &[[f64; 4]], rows: usize, cols: usize) -> GridQuads {
        // Parameter axes: row index is U, column index is V. split_u subdivides
        // each U-column; split_v subdivides each V-row.
        let mut left_u = vec![[0.; 4]; rows * cols];
        let mut right_u = vec![[0.; 4]; rows * cols];
        let mut column = [[0.; 4]; 27];
        for col in 0..cols {
            for row in 0..rows {
                column[row] = points[row * cols + col];
            }
            let (l, r) = split_homogeneous(&column[..rows]);
            for row in 0..rows {
                left_u[row * cols + col] = l[row];
                right_u[row * cols + col] = r[row];
            }
        }
        let mut left_v = Vec::with_capacity(rows * cols);
        let mut right_v = Vec::with_capacity(rows * cols);
        for row in 0..rows {
            let start = row * cols;
            let (l, r) = split_homogeneous(&points[start..start + cols]);
            left_v.extend_from_slice(&l);
            right_v.extend_from_slice(&r);
        }
        (left_u, right_u, left_v, right_v)
    }

    #[test]
    fn direct_scatter_matches_reference_bits() {
        let mut seed = 0x51ed_270b_9a3c_8f17_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 4. - 2.
        };
        for rows in 2..=27usize {
            for cols in 2..=27usize {
                let points: Vec<[f64; 4]> = (0..rows * cols)
                    .map(|_| [next(), next(), next(), 0.2 + next().abs()])
                    .collect();
                let (lu, ru) = SsiGrid::new(points.clone(), rows, cols).split_u();
                let (lv, rv) = SsiGrid::new(points.clone(), rows, cols).split_v();
                let (rlu, rru, rlv, rrv) = reference(&points, rows, cols);
                let bits = |v: &[[f64; 4]]| {
                    v.iter()
                        .flat_map(|p| p.iter().map(|x| x.to_bits()))
                        .collect::<Vec<u64>>()
                };
                assert_eq!(bits(&lu.points), bits(&rlu), "u-left rows={rows} cols={cols}");
                assert_eq!(bits(&ru.points), bits(&rru), "u-right rows={rows} cols={cols}");
                assert_eq!(bits(&lv.points), bits(&rlv), "v-left rows={rows} cols={cols}");
                assert_eq!(bits(&rv.points), bits(&rrv), "v-right rows={rows} cols={cols}");
            }
        }
    }
}
#[cfg(test)]
mod split_axis_orientation_tests {
    use super::*;

    #[test]
    fn rational_patch_translation_preserves_pruning() {
        let mut visits = Vec::new();
        for t in [0., 1000.] {
            let patch = |offset: f64| Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: [0., 1.]
                    .map(|i| {
                        [0., 1.]
                            .map(|j| vec![t + i, t + j, t + i * j + offset])
                            .to_vec()
                    })
                    .to_vec(),
                weights: vec![vec![1., 2.], vec![2., 3.]],
                periodic_u: false,
                periodic_v: false,
            };
            let report = intersect_surface_surface_report(&patch(0.), &patch(0.875), None).unwrap();
            assert!(report.components.is_empty());
            visits.push(report.boxes_visited);
        }
        assert_eq!(visits[0], visits[1]);
        assert!(visits[0] < MAX_BOXES);
    }

    fn surface() -> Surface {
        let control_points = (0..5)
            .map(|i| {
                (0..5)
                    .map(|j| {
                        let (x, y) = (i as f64 / 4., j as f64 / 4.);
                        vec![x, y, 0.2 * (3. * x).sin() * (2. * y).cos()]
                    })
                    .collect()
            })
            .collect();
        let knots = vec![0., 0., 0., 0., 0.5, 1., 1., 1., 1.];
        Surface {
            degree_u: 3,
            degree_v: 3,
            knots_u: knots.clone(),
            knots_v: knots,
            control_points,
            weights: vec![vec![1.; 5]; 5],
            periodic_u: false,
            periodic_v: false,
        }
    }
    fn bounds_contain(grid: &SsiGrid, trimmed: &Surface, u: [f64; 2], v: [f64; 2]) -> bool {
        for i in 0..=8 {
            for j in 0..=8 {
                let uu = u[0] + (u[1] - u[0]) * i as f64 / 8.;
                let vv = v[0] + (v[1] - v[0]) * j as f64 / 8.;
                let point = trimmed.evaluate(uu, vv).unwrap().point;
                for axis in 0..3 {
                    if !(grid.lo[axis] <= point[axis] + 1e-12
                        && point[axis] - 1e-12 <= grid.hi[axis])
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
    /// Regression for the pre-existing axis swap: `split_grid_u` (the legacy
    /// `Vec<Vec>` helper) actually subdivides V, and the SS loop used it for U.
    /// `SsiGrid` splits must subdivide the parameter axis they name.
    #[test]
    fn ssi_grid_splits_follow_parameter_axes() {
        let s = surface();
        let trimmed = s.trim([0.25, 0.5, 0.25, 0.5]).unwrap();
        let grid = SsiGrid::from_surface(&trimmed);
        let (left_u, right_u) = grid.clone().split_u();
        assert!(
            bounds_contain(&left_u, &trimmed, [0.25, 0.375], [0.25, 0.5]),
            "split_u left child must enclose the U-half"
        );
        assert!(
            !bounds_contain(&left_u, &trimmed, [0.25, 0.5], [0.25, 0.375]),
            "split_u left child must not enclose a V-half"
        );
        assert!(bounds_contain(
            &right_u,
            &trimmed,
            [0.375, 0.5],
            [0.25, 0.5]
        ));
        let (left_v, right_v) = grid.split_v();
        assert!(
            bounds_contain(&left_v, &trimmed, [0.25, 0.5], [0.25, 0.375]),
            "split_v left child must enclose the V-half"
        );
        assert!(
            !bounds_contain(&left_v, &trimmed, [0.25, 0.375], [0.25, 0.5]),
            "split_v left child must not enclose a U-half"
        );
        assert!(bounds_contain(
            &right_v,
            &trimmed,
            [0.25, 0.5],
            [0.375, 0.5]
        ));
    }
}
