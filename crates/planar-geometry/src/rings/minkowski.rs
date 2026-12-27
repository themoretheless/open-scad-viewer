//! Minkowski sums of profiles: the union of the sums of their convex pieces.
use super::{Point, Rings, area::convex_boundary, cross2, planar_many_in_steps, regions, sub2};
use crate::{Result, check, monotone::orient_exact, pause::complete};
use crate::{tessellation::FillMesh, triangulation::triangulate_mesh_profile};
use rustc_hash::FxHashMap;

/// Points of all partial sums together.
const POINTS: usize = 1 << 18;

/// The Minkowski sum of all profiles.
pub fn minkowski(profiles: &[&Rings]) -> Result<Rings> {
    complete(minkowski_in_steps(profiles))
}

/// [`minkowski`] that hands control back between its stages.
pub async fn minkowski_in_steps(profiles: &[&Rings]) -> Result<Rings> {
    let Some((first, rest)) = profiles.split_first() else {
        return Ok(vec![]);
    };
    let mut whole = (*first).clone();
    for profile in rest {
        let (a, b) = (pieces(&whole)?, pieces(profile)?);
        let points = |pieces: &[Vec<Point>]| pieces.iter().map(Vec::len).sum::<usize>();
        check(
            a.len() * points(&b) + b.len() * points(&a) <= POINTS,
            "Minkowski sum has too many pieces; reduce the number of segments",
        )?;
        let sums: Vec<Rings> = a
            .iter()
            .flat_map(|a| b.iter().map(move |b| vec![convex_sum(a, b)]))
            .collect();
        whole = planar_many_in_steps(&sums.iter().collect::<Vec<_>>(), "union").await?;
    }
    Ok(whole)
}

/// Convex outlines that cover a profile side by side.
fn pieces(rings: &Rings) -> Result<Vec<Vec<Point>>> {
    let mut out = vec![];
    for region in regions(rings) {
        if region.holes.is_empty()
            && let Some(outline) = convex_boundary(region.outer)
        {
            out.push(outline);
            continue;
        }
        let holes: Vec<_> = region.holes.into_iter().cloned().collect();
        out.extend(joined(&triangulate_mesh_profile(region.outer, &holes)?));
    }
    Ok(out)
}

/// Joins triangles over their longest common edges as long as they stay convex.
fn joined(mesh: &FillMesh) -> Vec<Vec<Point>> {
    let point = |v: u32| mesh.positions[v as usize];
    let mut pieces: Vec<Vec<u32>> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.to_vec())
        .collect();
    // The piece to the left of every directed edge.
    let mut owner = FxHashMap::default();
    for (at, piece) in pieces.iter().enumerate() {
        (0..3).for_each(|k| {
            owner.insert([piece[k], piece[(k + 1) % 3]], at);
        });
    }
    let mut inner: Vec<_> = owner
        .keys()
        .filter(|&&[a, b]| a < b && owner.contains_key(&[b, a]))
        .map(|&[a, b]| {
            let along = sub2(point(b), point(a));
            (along[0].hypot(along[1]), [a, b])
        })
        .collect();
    inner.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, [a, b]) in inner {
        let (left, right) = (owner[&[a, b]], owner[&[b, a]]);
        if left == right {
            continue;
        }
        // Each outline from the end of the common edge around to its start.
        let around = |piece: &[u32], start: u32| -> Vec<u32> {
            let n = piece.len();
            let at = (0..n).find(|&k| piece[k] == start).unwrap_or(0);
            (1..n).map(|k| piece[(at + k) % n]).collect()
        };
        let mut ring = around(&pieces[left], a);
        let second = ring.len();
        ring.extend(around(&pieces[right], b));
        let n = ring.len();
        let bulges = |k: usize| {
            orient_exact(
                point(ring[(k + n - 1) % n]),
                point(ring[k]),
                point(ring[(k + 1) % n]),
            ) >= 0
        };
        if !bulges(0) || !bulges(second) {
            continue;
        }
        for k in 0..n {
            owner.insert([ring[k], ring[(k + 1) % n]], left);
        }
        pieces[right].clear();
        pieces[left] = ring;
    }
    pieces.retain(|piece| !piece.is_empty());
    pieces
        .into_iter()
        .map(|piece| piece.into_iter().map(point).collect())
        .collect()
}

/// The sum of two convex outlines: the edges of both in the order of their directions.
fn convex_sum(a: &[Point], b: &[Point]) -> Vec<Point> {
    let lowest = |ring: &[Point]| {
        (0..ring.len())
            .min_by(|&i, &j| {
                let (p, q) = (ring[i], ring[j]);
                p[1].total_cmp(&q[1]).then(p[0].total_cmp(&q[0]))
            })
            .unwrap_or(0)
    };
    let (from_a, from_b) = (lowest(a), lowest(b));
    let at = |ring: &[Point], from: usize, k: usize| ring[(from + k) % ring.len()];
    let edge =
        |ring: &[Point], from: usize, k: usize| sub2(at(ring, from, k + 1), at(ring, from, k));
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < a.len() || j < b.len() {
        let (p, q) = (at(a, from_a, i), at(b, from_b, j));
        out.push([p[0] + q[0], p[1] + q[1]]);
        let turn = if i == a.len() {
            -1.
        } else if j == b.len() {
            1.
        } else {
            cross2(edge(a, from_a, i), edge(b, from_b, j))
        };
        i += usize::from(turn >= 0.);
        j += usize::from(turn <= 0.);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{area, offset};
    use super::*;
    use crate::primitives::{circle, rectangle};

    fn size(rings: &Rings) -> f64 {
        rings.iter().map(|ring| area(ring)).sum()
    }
    fn close(value: f64, expected: f64) {
        assert!(
            (value - expected).abs() < 1e-9 * expected.abs().max(1.),
            "{value} instead of {expected}"
        );
    }

    #[test]
    fn convex_outlines_add_their_edges() {
        let square = rectangle([2., 2.], true).unwrap();
        let sum = minkowski(&[&square, &square]).unwrap();
        assert_eq!((sum.len(), sum[0].len()), (1, 4));
        close(size(&sum), 16.);
        // Area of a polygon grown by a polygon of many sides: A + P * r + B for tangent directions.
        let round = circle(0.5, 64.).unwrap();
        let sum = minkowski(&[&square, &round]).unwrap();
        close(size(&sum), 4. + 8. * 0.5 + size(&round));
        let (a, b) = (
            rectangle([2., 3.], false).unwrap(),
            rectangle([1., 2.], false).unwrap(),
        );
        let moved = |rings: &Rings, by: Point| -> Rings {
            rings
                .iter()
                .map(|r| r.iter().map(|p| [p[0] + by[0], p[1] + by[1]]).collect())
                .collect()
        };
        let sum = minkowski(&[&moved(&a, [5., -3.]), &moved(&b, [-2., 4.])]).unwrap();
        close(size(&sum), 15.);
        assert_eq!(
            sum[0]
                .iter()
                .copied()
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])]),
            Some([3., 1.])
        );
        assert_eq!(minkowski(&[&square]).unwrap(), square);
        assert!(minkowski(&[]).unwrap().is_empty());
        assert!(minkowski(&[&vec![], &square]).unwrap().is_empty());
    }

    #[test]
    fn corners_that_bend_inwards_stay_sharp() {
        // An L of width 2: the outer corners get round, the inner one stays.
        let bar: Rings = vec![vec![
            [0., 0.],
            [10., 0.],
            [10., 2.],
            [2., 2.],
            [2., 10.],
            [0., 10.],
        ]];
        assert_eq!(pieces(&bar).unwrap().len(), 2);
        let round = circle(1., 32.).unwrap();
        let sum = minkowski(&[&bar, &round]).unwrap();
        assert_eq!(sum.len(), 1);
        // Five right corners make one circle and a quarter; the inner corner takes a square back.
        close(size(&sum), 36. + 40. + 1.25 * size(&round) - 1.);
        assert!(
            sum[0]
                .iter()
                .any(|p| (p[0] - 3.).abs() < 1e-12 && (p[1] - 3.).abs() < 1e-12)
        );
        let same = minkowski(&[&round, &bar]).unwrap();
        close(size(&same), size(&sum));
    }

    #[test]
    fn holes_shrink_until_they_close() {
        let mut frame = rectangle([10., 10.], true).unwrap();
        frame.push(vec![[-3., -3.], [-3., 3.], [3., 3.], [3., -3.]]);
        let brush = rectangle([2., 2.], true).unwrap();
        let sum = minkowski(&[&frame, &brush]).unwrap();
        assert_eq!(sum.len(), 2);
        close(size(&sum), 144. - 16.);
        let wide = rectangle([6., 6.], true).unwrap();
        let sum = minkowski(&[&frame, &wide]).unwrap();
        assert_eq!(sum.len(), 1);
        close(size(&sum), 256.);
    }

    #[test]
    fn a_round_brush_equals_a_round_offset() {
        // A star with 24 corners that bend inwards.
        let star: Rings = vec![
            (0..48)
                .map(|i| {
                    let (angle, r) = (
                        f64::from(i) * std::f64::consts::PI / 24.,
                        if i % 2 == 0 { 10. } else { 6. },
                    );
                    [r * angle.cos(), r * angle.sin()]
                })
                .collect(),
        ];
        let brush = circle(0.3, 720.).unwrap();
        let (sum, grown) = (
            minkowski(&[&star, &brush]).unwrap(),
            offset(&star, 0.3, true, 720).unwrap(),
        );
        assert_eq!(sum.len(), 1);
        assert!(
            (size(&sum) - size(&grown)).abs() < 1e-3,
            "{} {}",
            size(&sum),
            size(&grown)
        );
        let error = minkowski(&[&star, &star, &star]).map(|sum| size(&sum));
        assert!(error.is_ok_and(|area| area > size(&star) * 8.));
    }
}
