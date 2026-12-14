//! Per-span Bernstein net cache used by the LOD/taylor cell bounds.
use super::jets::{CornerImages, Jets, Net, jets_second_order, original_span_net};
use crate::{Result, distance_bounds::Interval as I, surface::Surface};

#[inline]
fn mul_blend_factor(a: I, b: I) -> Result<I> {
    if b.lo >= 0. {
        let (lo, hi) = if a.lo >= 0. {
            (a.lo * b.lo, a.hi * b.hi)
        } else if a.hi <= 0. {
            (a.lo * b.hi, a.hi * b.lo)
        } else {
            (a.lo * b.hi, a.hi * b.hi)
        };
        if lo != 0. && hi != 0. && lo.is_finite() && hi.is_finite() {
            return I::new(lo.next_down(), hi.next_up());
        }
    }
    a.mul(b)
}
/// Two homogeneous interval rows produced by one midpoint split.
type SplitPair = (Vec<[I; 4]>, Vec<[I; 4]>);

/// Split one homogeneous interval row at `alpha` in the unit domain.
fn split_row(controls: &[[I; 4]], alpha: I) -> Result<SplitPair> {
    let beta = I::point(1.).sub(alpha)?.intersect(0., 1.)?;
    let len = controls.len();
    let mut d = [[I::point(0.); 4]; 33];
    d[..len].copy_from_slice(controls);
    let mut left = Vec::with_capacity(len);
    let mut right = Vec::with_capacity(len);
    left.push(d[0]);
    right.push(d[len - 1]);
    for remaining in (1..len).rev() {
        for j in 0..remaining {
            let a = d[j];
            let b = d[j + 1];
            for k in 0..4 {
                d[j][k] = mul_blend_factor(a[k], beta)?
                    .add(mul_blend_factor(b[k], alpha)?)?
                    .intersect(a[k].lo.min(b[k].lo), a[k].hi.max(b[k].hi))?;
            }
        }
        left.push(d[0]);
        right.push(d[remaining - 1]);
    }
    right.reverse();
    Ok((left, right))
}
/// Restrict a single homogeneous interval sequence from a span to a sub-range.
fn restrict_piece(values: &[[I; 4]], span: [f64; 2], dom: [f64; 2]) -> Result<Vec<[I; 4]>> {
    if dom == span {
        return Ok(values.to_vec());
    }
    let width = span[1] - span[0];
    let hi = I::point(dom[1] - span[0]).div(I::point(width))?;
    let (left, _) = split_row(values, hi)?;
    if dom[0] == span[0] {
        return Ok(left);
    }
    let lo = I::point(dom[0] - span[0]).div(I::point(dom[1] - span[0]))?;
    Ok(split_row(&left, lo)?.1)
}

/// Restricted rows of a span net along one axis, cached per v-band.
struct RowsBand {
    flat: Vec<[I; 4]>,
    rows: usize,
    row_len: usize,
}

/// Per-surface cache of full-span Bernstein nets for cell-local jets. Cells of
/// one span share the expensive span conversion; only the cheap two-axis
/// restriction and the differentiation run per cell.
pub(crate) struct SpanNetCache {
    nets: std::collections::HashMap<[usize; 2], Net>,
    rows: std::collections::HashMap<([usize; 2], [u64; 2]), RowsBand>,
}
impl SpanNetCache {
    pub(crate) fn new() -> Self {
        Self {
            nets: std::collections::HashMap::new(),
            rows: std::collections::HashMap::new(),
        }
    }
    pub(crate) fn calculate_with_corner_images(
        &mut self,
        s: &Surface,
        span: [usize; 2],
        domain: [[f64; 2]; 2],
    ) -> Result<(Jets, CornerImages)> {
        let span_domain = [
            [s.knots_u[span[0]], s.knots_u[span[0] + 1]],
            [s.knots_v[span[1]], s.knots_v[span[1] + 1]],
        ];
        if let std::collections::hash_map::Entry::Vacant(entry) = self.nets.entry(span) {
            entry.insert(original_span_net(s, span, span_domain)?);
        }
        let v_key = [domain[1][0].to_bits(), domain[1][1].to_bits()];
        let (rows_flat, rows, row_len) = if let Some(band) = self.rows.get(&(span, v_key)) {
            (band.flat.clone(), band.rows, band.row_len)
        } else {
            let span_net = self
                .nets
                .get(&span)
                .ok_or_else(|| crate::numeric_err("span net present after cache insertion"))?;
            let rows = span_net.len();
            let mut flat = Vec::with_capacity(rows * span_net[0].len());
            let mut row_len = 0;
            for row in span_net {
                let restricted = restrict_piece(row, span_domain[1], domain[1])?;
                row_len = restricted.len();
                flat.extend_from_slice(&restricted);
            }
            self.rows.insert(
                (span, v_key),
                RowsBand {
                    flat: flat.clone(),
                    rows,
                    row_len,
                },
            );
            (flat, rows, row_len)
        };
        // Restrict the cached rows along U and transpose back to row-major.
        let mut columns: Vec<Vec<[I; 4]>> = Vec::with_capacity(row_len);
        for j in 0..row_len {
            let column: Vec<[I; 4]> = (0..rows).map(|u| rows_flat[u * row_len + j]).collect();
            columns.push(restrict_piece(&column, span_domain[0], domain[0])?);
        }
        let out_rows = columns[0].len();
        let net: Net = (0..out_rows)
            .map(|i| (0..row_len).map(|j| columns[j][i]).collect())
            .collect();
        let origin = &s.control_points[span[0] - s.degree_u][span[1] - s.degree_v];
        let (nu, nv) = (net.len() - 1, net[0].len() - 1);
        let mut images = [[I::point(0.); 3]; 4];
        for (slot, (iu, iv)) in [(0usize, 0usize), (1, 0), (1, 1), (0, 1)].into_iter().enumerate() {
            let h = net[iu * nu][iv * nv];
            for axis in 0..3 {
                images[slot][axis] = h[axis].div(h[3])?;
            }
        }
        let jets = jets_second_order(net, origin, [None, None])?;
        Ok((jets, images))
    }
}
