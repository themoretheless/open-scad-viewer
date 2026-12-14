//! Per-rectangle homogeneous Bernstein-net arena used by tessellation.
use super::*;

/// Per-rectangle homogeneous Bernstein-net arena for tessellation-style
/// subdivision. A root is the exact Bernstein net of one original knot span;
/// splitting at the exact midpoint halves the parameter rectangle with one
/// de Casteljau pass along a single axis. Every stored bound is the outward
/// dehomogenized convex hull of that net, so bounds enclose the true image.
pub struct SpanNetArena<'a> {
    surface: &'a Surface,
    nets: Vec<Option<FlatNet>>,
    free: Vec<usize>,
    column: Vec<[Interval; 4]>,
    left_col: Vec<[Interval; 4]>,
    right_col: Vec<[Interval; 4]>,
}
struct FlatNet {
    rows: usize,
    cols: usize,
    points: Vec<[Interval; 4]>,
    weights: [f64; 2],
    origin: [f64; 3],
    bounds: [[f64; 2]; 3],
    /// All span weights are exactly one, so every homogeneous weight is the
    /// exact point interval 1 and bounds need no division.
    non_rational: bool,
}

/// Exact-midpoint subdivision of a homogeneous interval net. For the exact
/// parameter 0.5 each child coefficient is the pointwise average of the two
/// parent coefficients, so the conservative interval is directly
/// `[next_down((lo_a + lo_b)/2), next_up((hi_a + hi_b)/2)]`; this avoids the
/// general blend-factor path's extra interval products and intersections.
fn split_midpoint_into(
    controls: &[[Interval; 4]],
    weights: [f64; 2],
    non_rational: bool,
    left: &mut Vec<[Interval; 4]>,
    right: &mut Vec<[Interval; 4]>,
) -> Result<()> {
    let len = controls.len();
    let mut d = [[Interval::point(0.); 4]; 33];
    d[..len].copy_from_slice(controls);
    left.clear();
    right.clear();
    left.reserve(len);
    right.reserve(len);
    left.push(d[0]);
    right.push(d[len - 1]);
    // A polynomial patch has unit homogeneous weights, and two things about
    // that component are pure overhead: its midpoint average and the clamp
    // back into [1, 1] (outward rounding would otherwise widen it). Split
    // only the three spatial components and restore the exact unit weights.
    let components = if non_rational { 3 } else { 4 };
    for remaining in (1..len).rev() {
        for j in 0..remaining {
            let a = d[j];
            let b = d[j + 1];
            for k in 0..components {
                let lo = ((a[k].lo + b[k].lo) * 0.5).next_down();
                let hi = ((a[k].hi + b[k].hi) * 0.5).next_up();
                d[j][k] = Interval::new(lo, hi)?;
            }
            if !non_rational {
                d[j][3] = d[j][3].intersect(weights[0], weights[1])?;
            }
        }
        left.push(d[0]);
        right.push(d[remaining - 1]);
    }
    right.reverse();
    if non_rational {
        let unit = Interval::point(1.);
        for entry in left.iter_mut().chain(right.iter_mut()) {
            entry[3] = unit;
        }
    }
    Ok(())
}

impl<'a> SpanNetArena<'a> {
    pub fn new(surface: &'a Surface) -> Self {
        Self {
            surface,
            nets: Vec::new(),
            free: Vec::new(),
            column: Vec::new(),
            left_col: Vec::new(),
            right_col: Vec::new(),
        }
    }
    fn net(&self, id: usize) -> &FlatNet {
        self.nets[id]
            .as_ref()
            .unwrap_or_else(|| unreachable!("live span net id"))
    }
    fn store(&mut self, net: FlatNet) -> usize {
        if let Some(id) = self.free.pop() {
            self.nets[id] = Some(net);
            id
        } else {
            self.nets.push(Some(net));
            self.nets.len() - 1
        }
    }
    /// Outward hull of the absolute image of one homogeneous net. Coefficients
    /// are origin-relative, and translating a hull by a constant is monotone,
    /// so the origin is added once to the hull extremes instead of once per
    /// coefficient. An overflowing sum is still the hull extreme (adding the
    /// same constant preserves order), so the final `Interval::new` keeps the
    /// old numeric-range error behavior.
    fn bounds_of(
        points: &[[Interval; 4]],
        origin: [f64; 3],
        non_rational: bool,
    ) -> Result<[[f64; 2]; 3]> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in points.iter() {
            if non_rational {
                for axis in 0..3 {
                    lo[axis] = lo[axis].min(p[axis].lo);
                    hi[axis] = hi[axis].max(p[axis].hi);
                }
                continue;
            }
            let (dlo, dhi) = (p[3].lo, p[3].hi);
            for axis in 0..3 {
                let (nlo, nhi) = (p[axis].lo, p[axis].hi);
                // Positive-denominator quotient extremes need only two
                // divisions (case split on the numerator sign).
                let (qlo, qhi) = if dlo > 0.
                    && dlo.is_finite()
                    && dhi.is_finite()
                    && nlo.is_finite()
                    && nhi.is_finite()
                {
                    if nlo >= 0. {
                        (nlo / dhi, nhi / dlo)
                    } else if nhi <= 0. {
                        (nlo / dlo, nhi / dhi)
                    } else {
                        (nlo / dlo, nhi / dlo)
                    }
                } else {
                    let quotient = p[axis].div(p[3])?;
                    (quotient.lo, quotient.hi)
                };
                lo[axis] = lo[axis].min(qlo);
                hi[axis] = hi[axis].max(qhi);
            }
        }
        for axis in 0..3 {
            // Outward one ULP past the exact sum keeps the enclosure
            // conservative and is identical to rounding each coefficient.
            let absolute = Interval::new(
                (lo[axis] + origin[axis]).next_down(),
                (hi[axis] + origin[axis]).next_up(),
            )?;
            lo[axis] = absolute.lo;
            hi[axis] = absolute.hi;
        }
        Ok([[lo[0], hi[0]], [lo[1], hi[1]], [lo[2], hi[2]]])
    }
    /// Root net of one complete original span.
    pub fn root(&mut self, span: [usize; 2]) -> Result<usize> {
        let net = span_net(self.surface, span)?;
        let rows = net.controls.len();
        let cols = net.controls[0].len();
        let mut points = Vec::with_capacity(rows * cols);
        for row in &net.controls {
            points.extend_from_slice(row);
        }
        let origin = net.origin;
        let non_rational = net.weights == [1., 1.];
        let bounds = Self::bounds_of(&points, origin, non_rational)?;
        Ok(self.store(FlatNet {
            rows,
            cols,
            points,
            weights: net.weights,
            origin,
            bounds,
            non_rational,
        }))
    }
    /// Split a net in half along `axis` (0 = U rows, 1 = V columns). The even
    /// midpoint keeps every split parameter exactly representable; each child
    /// is a conservative Bernstein net of the corresponding half rectangle.
    pub fn split(&mut self, id: usize, axis: usize) -> Result<(usize, usize)> {
        let (rows, cols, weights, origin, non_rational) = {
            let net = self.net(id);
            (net.rows, net.cols, net.weights, net.origin, net.non_rational)
        };
        let Some(parent) = self.nets[id].take() else {
            return Err(crate::numeric_err("live span net id"));
        };
        // Reuse the parent's point buffer for the left child; only the right
        // child needs a fresh allocation.
        let mut left_points = parent.points;
        debug_assert_eq!(left_points.len(), rows * cols);
        let mut right_points = vec![[Interval::point(0.); 4]; rows * cols];
        if axis == 0 {
            for col in 0..cols {
                self.column.clear();
                for row in 0..rows {
                    self.column.push(left_points[row * cols + col]);
                }
                split_midpoint_into(
                    &self.column,
                    weights,
                    non_rational,
                    &mut self.left_col,
                    &mut self.right_col,
                )?;
                for row in 0..rows {
                    left_points[row * cols + col] = self.left_col[row];
                    right_points[row * cols + col] = self.right_col[row];
                }
            }
        } else {
            for row in 0..rows {
                self.column.clear();
                let start = row * cols;
                self.column.extend_from_slice(&left_points[start..start + cols]);
                split_midpoint_into(
                    &self.column,
                    weights,
                    non_rational,
                    &mut self.left_col,
                    &mut self.right_col,
                )?;
                left_points[start..start + cols].copy_from_slice(&self.left_col);
                right_points[start..start + cols].copy_from_slice(&self.right_col);
            }
        }
        let left_bounds = Self::bounds_of(&left_points, origin, non_rational)?;
        let right_bounds = Self::bounds_of(&right_points, origin, non_rational)?;

        let left_id = self.store(FlatNet {
            rows,
            cols,
            points: left_points,
            weights,
            origin,
            bounds: left_bounds,
            non_rational,
        });
        let right_id = self.store(FlatNet {
            rows,
            cols,
            points: right_points,
            weights,
            origin,
            bounds: right_bounds,
            non_rational,
        });
        self.free.push(id);
        Ok((left_id, right_id))
    }
    pub fn bounds(&self, id: usize) -> [[f64; 2]; 3] {
        self.net(id).bounds
    }
    pub fn release(&mut self, id: usize) {
        if self.nets[id].take().is_some() {
            self.free.push(id);
        }
    }
    /// Upper bound on bytes retained by `max_cells` live nets of these degrees,
    /// for the caller's allocation admission.
    pub fn required_bytes(degree_u: usize, degree_v: usize, max_cells: usize) -> usize {
        let point = std::mem::size_of::<[Interval; 4]>();
        let net = std::mem::size_of::<FlatNet>();
        max_cells.saturating_mul(net + (degree_u + 1).saturating_mul(degree_v + 1).saturating_mul(point))
    }
    /// Bytes retained per live net for the caller's memory admission.
    pub fn net_bytes(&self) -> usize {
        self.nets
            .iter()
            .map(|net| {
                net.as_ref()
                    .map_or(0, |net| std::mem::size_of::<FlatNet>() + net.points.capacity() * std::mem::size_of::<[Interval; 4]>())
            })
            .sum()
    }
}



