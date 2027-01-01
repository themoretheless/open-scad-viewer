//! Points spread evenly over a triangle surface, and its size without strays.
use crate::math::*;

/// Triangles farther out than this many typical distances do not count for the
/// size. A rod reaches twice the typical distance, so no real part is cut.
const STRAY: f64 = 6.;

/// Normal scaled by twice the area.
pub(crate) fn area_normal([a, b, c]: [V3; 3]) -> V3 {
    cross(sub(b, a), sub(c, a))
}

/// Unit vector without the absolute threshold of the shared helper, which
/// would spoil the normals of very small triangles. Zero stays zero.
pub(crate) fn direction(v: V3) -> V3 {
    let largest = v.iter().fold(0f64, |m, x| m.max(x.abs()));
    if largest > 0. {
        let v = scale(v, 1. / largest);
        scale(v, 1. / norm(v))
    } else {
        [0.; 3]
    }
}

/// Points spread evenly over the area in a fixed low-discrepancy pattern, each
/// with its triangle. Empty when nothing has an area.
pub(crate) fn spread(
    triangles: usize,
    corners: impl Fn(usize) -> [V3; 3],
    count: usize,
) -> Vec<(V3, u32)> {
    let mut total = 0.;
    let sums: Vec<f64> = (0..triangles)
        .map(|t| {
            total += norm(area_normal(corners(t)));
            total
        })
        .collect();
    if total.is_nan() || total <= 0. {
        return Vec::new();
    }
    (0..count)
        .map(|i| {
            let wanted = (i as f64 + 0.5) / count as f64 * total;
            let t = sums.partition_point(|&s| s < wanted).min(sums.len() - 1);
            let mut u = (0.5 + i as f64 * 0.754_877_666_246_692_8).fract();
            let mut v = (0.5 + i as f64 * 0.569_840_290_998_053_2).fract();
            if u + v > 1. {
                (u, v) = (1. - u, 1. - v);
            }
            let [a, b, c] = corners(t);
            let p = add(a, add(scale(sub(b, a), u), scale(sub(c, a), v)));
            (p, t as u32)
        })
        .collect()
}

fn median(mut values: Vec<f64>) -> f64 {
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f64::total_cmp).1
}

/// Centre of most points, and the distance beyond which a point is a stray:
/// `factor` times the typical distance from that centre.
pub(crate) fn core(points: &[V3], factor: f64) -> (V3, f64) {
    if points.is_empty() {
        return ([0.; 3], 0.);
    }
    let mut center: V3 = std::array::from_fn(|k| median(points.iter().map(|p| p[k]).collect()));
    let mut limit = f64::INFINITY;
    for _ in 0..3 {
        limit = factor * median(points.iter().map(|&p| norm(sub(p, center))).collect());
        let kept = || points.iter().filter(|&&p| norm(sub(p, center)) <= limit);
        let n = kept().count().max(1) as f64;
        let shift = kept().fold([0.; 3], |s, &p| add(s, sub(p, center)));
        center = add(center, scale(shift, 1. / n));
    }
    (center, limit)
}

/// Centre and bounding-box diagonal of the triangles. Vertices without a
/// triangle and a few stray triangles far away do not count, because every
/// relative limit hangs on this size. None when nothing has an area.
pub(crate) fn extent(triangles: usize, corners: impl Fn(usize) -> [V3; 3]) -> Option<(V3, f64)> {
    const POINTS: usize = 2000;
    let points: Vec<V3> = spread(triangles, &corners, POINTS)
        .into_iter()
        .map(|p| p.0)
        .collect();
    let (center, limit) = core(&points, STRAY);
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in (0..triangles).flat_map(&corners) {
        if norm(sub(p, center)) <= limit {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
    }
    let size = norm(sub(high, low));
    (!points.is_empty() && size.is_finite() && size > 0.).then_some((center, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strays_do_not_change_the_size() {
        let mut all = vec![
            [[0., 0., 0.], [3., 0., 0.], [0., 4., 0.]],
            [[3., 0., 0.], [3., 4., 0.], [0., 4., 0.]],
        ];
        let size = |all: &[[V3; 3]]| extent(all.len(), |t| all[t]).unwrap().1;
        assert!((size(&all) - 5.).abs() < 1e-12);
        all.push([[1e5, 0., 0.], [1e5 + 0.01, 0., 0.], [1e5, 0.01, 0.]]);
        assert!((size(&all) - 5.).abs() < 1e-12);
        let flat = [[[1.; 3]; 3]];
        assert!(extent(1, |t| flat[t]).is_none());
        // A direction survives at any size.
        for k in [1e-150, 1., 1e150] {
            let d = direction([3. * k, 0., 4. * k]);
            assert!(norm(sub(d, [0.6, 0., 0.8])) < 1e-12);
        }
    }
}
