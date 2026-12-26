//! Exact regularized operations on filled rational polygon regions.
//! Vertical cells cover holes and disconnected/nonconvex material without fitting.
use super::*;
pub(super) fn cross(a: &Point, b: &Point) -> Q {
    &a[0] * &b[1] - &a[1] * &b[0]
}
fn sub(a: &Point, b: &Point) -> Point {
    [&a[0] - &b[0], &a[1] - &b[1]]
}
pub(super) fn hull(mut p: Vec<Point>) -> Vec<Point> {
    p.sort();
    p.dedup();
    if p.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for q in &p {
        while out.len() > 1
            && cross(
                &sub(out.last().unwrap(), &out[out.len() - 2]),
                &sub(q, out.last().unwrap()),
            ) <= Q::zero()
        {
            out.pop();
        }
        out.push(q.clone());
    }
    let lower = out.len();
    for q in p.iter().rev().skip(1) {
        while out.len() > lower
            && cross(
                &sub(out.last().unwrap(), &out[out.len() - 2]),
                &sub(q, out.last().unwrap()),
            ) <= Q::zero()
        {
            out.pop();
        }
        out.push(q.clone());
    }
    out.pop();
    if out.len() < 3 { Vec::new() } else { out }
}
fn bounded(r: &Rings) -> Result<()> {
    if r.iter().map(Vec::len).sum::<usize>() > 8192
        || r.iter()
            .flatten()
            .flatten()
            .any(|q| q.numer().bits() > 16384 || q.denom().bits() > 16384)
    {
        return Err(refused(
            "Minkowski exact coordinate or edge budget exceeded",
        ));
    }
    Ok(())
}
/// Directions of a hull run once around from its lowest-left vertex: first the
/// lower chain to the right, then the upper one back.
fn before(a: &Point, b: &Point) -> std::cmp::Ordering {
    let upper = |e: &Point| e[0] < Q::zero() || (e[0].is_zero() && e[1] < Q::zero());
    upper(a)
        .cmp(&upper(b))
        .then_with(|| Q::zero().cmp(&cross(a, b)))
}
fn directions(r: &[Point]) -> Vec<Point> {
    (0..r.len())
        .map(|i| sub(&r[(i + 1) % r.len()], &r[i]))
        .collect()
}
/// Sum of two hulls: their edges merged by direction.
fn convex_sum(a: &[Point], b: &[Point]) -> Vec<Point> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let (ea, eb) = (directions(a), directions(b));
    let (mut i, mut j) = (0, 0);
    let mut at = [&a[0][0] + &b[0][0], &a[0][1] + &b[0][1]];
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < ea.len() || j < eb.len() {
        out.push(at.clone());
        let order = match (ea.get(i), eb.get(j)) {
            (Some(a), Some(b)) => before(a, b),
            (Some(_), None) => Less,
            _ => Greater,
        };
        for (e, step) in [(ea.get(i), order != Greater), (eb.get(j), order != Less)] {
            if let (Some(e), true) = (e, step) {
                at = [&at[0] + &e[0], &at[1] + &e[1]];
            }
        }
        i += usize::from(matches!(order, Less | Equal));
        j += usize::from(matches!(order, Greater | Equal));
    }
    out
}
pub(super) fn convex_ring(r: &[Point]) -> Option<Vec<Point>> {
    let h = hull(r.to_vec());
    if h.len() != r.len() || h.len() < 3 {
        return None;
    }
    let start = r.iter().position(|p| *p == h[0])?;
    if (0..h.len()).all(|i| r[(start + i) % r.len()] == h[i]) {
        Some(h)
    } else {
        None
    }
}
fn cells(r: &Rings) -> Result<Rings> {
    bounded(r)?;
    if r.len() == 1
        && let Some(h) = convex_ring(&r[0])
    {
        return Ok(vec![h]);
    }
    let mut xs: Vec<_> = r.iter().flatten().map(|p| p[0].clone()).collect();
    xs.sort();
    xs.dedup();
    if xs.len() > 512 {
        return Err(refused("Minkowski vertical partition budget exceeded"));
    }
    let edges: Vec<_> = r
        .iter()
        .flat_map(|ring| (0..ring.len()).map(|i| (&ring[i], &ring[(i + 1) % ring.len()])))
        .collect();
    let mut out: Vec<Vec<Point>> = Vec::new();
    // Pieces that reach the present slab, still open for its trapezoids.
    let mut open: Vec<Piece> = Vec::new();
    let two = Q::from_integer(2.into());
    for slab in xs.windows(2) {
        let mut reached = Vec::new();
        let mid = (&slab[0] + &slab[1]) / &two;
        let mut hits = Vec::new();
        for (a, b) in &edges {
            if *(&a[0]).min(&b[0]) < mid && mid < *(&a[0]).max(&b[0]) {
                let y = |x: &Q| &a[1] + (x - &a[0]) * (&b[1] - &a[1]) / (&b[0] - &a[0]);
                hits.push((
                    y(&mid),
                    y(&slab[0]),
                    y(&slab[1]),
                    if b[0] > a[0] { 1i64 } else { -1 },
                ));
            }
        }
        hits.sort();
        let mut winding = 0i64;
        let mut lower = None;
        let mut i = 0;
        while i < hits.len() {
            let mut j = i + 1;
            let mut jump = hits[i].3;
            while j < hits.len() && hits[j].0 == hits[i].0 {
                jump += hits[j].3;
                j += 1;
            }
            let before = winding;
            winding += jump;
            if before <= 0 && winding > 0 {
                lower = Some((hits[i].1.clone(), hits[i].2.clone()));
            }
            if before > 0 && winding <= 0 {
                let (lo, hi) = lower
                    .take()
                    .ok_or_else(|| refused("Incomplete Minkowski vertical winding"))?;
                let lower = [[slab[0].clone(), lo], [slab[1].clone(), hi]];
                let upper = [
                    [slab[0].clone(), hits[i].1.clone()],
                    [slab[1].clone(), hits[i].2.clone()],
                ];
                let piece = match open.iter().position(|p| p.takes(&lower, &upper)) {
                    Some(k) => {
                        let mut piece = open.swap_remove(k);
                        piece.lower.push(lower[1].clone());
                        piece.upper.push(upper[1].clone());
                        piece
                    }
                    None => Piece {
                        lower: lower.into(),
                        upper: upper.into(),
                    },
                };
                reached.push(piece);
                if out.len() + open.len() + reached.len() > 1024 {
                    return Err(refused("Minkowski convex cell budget exceeded"));
                }
            }
            i = j;
        }
        if winding != 0 || lower.is_some() {
            return Err(refused("Minkowski vertical winding does not close"));
        }
        out.extend(open.into_iter().filter_map(Piece::ring));
        open = reached;
    }
    out.extend(open.into_iter().filter_map(Piece::ring));
    Ok(out)
}
/// Convex union of trapezoids in slabs that follow each other.
struct Piece {
    lower: Vec<Point>,
    upper: Vec<Point>,
}
impl Piece {
    /// Whether a trapezoid continues the whole last side and keeps the piece convex.
    fn takes(&self, lower: &[Point; 2], upper: &[Point; 2]) -> bool {
        let turn = |chain: &[Point], next: &[Point; 2]| {
            let n = chain.len();
            cross(&sub(&chain[n - 1], &chain[n - 2]), &sub(&next[1], &next[0]))
        };
        self.lower.last() == Some(&lower[0])
            && self.upper.last() == Some(&upper[0])
            && turn(&self.lower, lower) >= Q::zero()
            && turn(&self.upper, upper) <= Q::zero()
    }
    fn ring(self) -> Option<Vec<Point>> {
        let ring = hull(self.lower.into_iter().chain(self.upper).collect());
        (!ring.is_empty()).then_some(ring)
    }
}
/// Boundary of a ring carried around a convex hull: every edge of the ring at
/// the vertex of the hull that is extreme for it, joined at the corners by the
/// edges of the hull in between, backwards where the ring turns clockwise.
fn convolution(ring: &[Point], hull: &[Point]) -> Vec<Point> {
    let sides = directions(hull);
    let count = sides.len();
    let edges = directions(ring);
    // The first side that turns further than the edge starts at its vertex.
    let extreme: Vec<usize> = edges
        .iter()
        .map(|e| sides.partition_point(|s| before(s, e).is_le()) % count)
        .collect();
    let mut out = Vec::with_capacity(2 * ring.len() + count);
    for i in 0..ring.len() {
        let next = (i + 1) % ring.len();
        let mut place = |p: &Point, k: usize| out.push([&p[0] + &hull[k][0], &p[1] + &hull[k][1]]);
        place(&ring[i], extreme[i]);
        let step = if cross(&edges[i], &edges[next]) < Q::zero() {
            count - 1
        } else {
            1
        };
        let mut k = extreme[i];
        while k != extreme[next] {
            place(&ring[next], k);
            k = (k + step) % count;
        }
        if extreme[i] == extreme[next] {
            place(&ring[next], k);
        }
    }
    out
}
/// Sum of any region and a convex hull. The winding number of the convolution
/// about a point counts the parts of the region that the hull, reflected about
/// the point, meets. A part with a hole inside the hull would count less, so
/// holes that no hull fits into are filled first.
fn sum_with_convex(a: &Rings, b: &[Point]) -> Result<Rings> {
    let least = -arrangement::area(b);
    let cycles: Rings = a
        .iter()
        .filter(|ring| {
            let area = arrangement::area(ring);
            area > Q::zero() || area < least
        })
        .map(|ring| convolution(ring, b))
        .collect();
    let out = arrangement::union(&cycles)?;
    bounded(&out)?;
    Ok(out)
}
pub(super) fn sum(a: &Rings, b: &Rings) -> Result<Rings> {
    if a.is_empty() || b.is_empty() {
        return Ok(Vec::new());
    }
    for (region, other) in [(a, b), (b, a)] {
        if other.len() == 1
            && let Some(convex) = convex_ring(&other[0])
            && !(region.len() == 1 && convex_ring(&region[0]).is_some())
        {
            bounded(region)?;
            bounded(other)?;
            return sum_with_convex(region, &convex);
        }
    }
    sum_of_cells(a, b)
}
/// Union of the sums of all pairs of convex pieces.
fn sum_of_cells(a: &Rings, b: &Rings) -> Result<Rings> {
    let a = cells(a)?;
    let b = cells(b)?;
    if a.len().saturating_mul(b.len()) > 2048 {
        return Err(refused("Minkowski convex pair budget exceeded"));
    }
    let mut parts = Vec::with_capacity(a.len() * b.len());
    let mut count = 0;
    for x in &a {
        for y in &b {
            let h = convex_sum(x, y);
            count += h.len();
            if count > 8192 {
                return Err(refused("Minkowski union edge budget exceeded"));
            }
            parts.push(h);
        }
    }
    let out = if parts.len() == 1 {
        parts
    } else {
        arrangement::union(&parts)?
    };
    bounded(&out)?;
    Ok(out)
}
fn shifted(r: &Rings, p: &Point) -> Rings {
    r.iter()
        .map(|r| r.iter().map(|q| [&q[0] - &p[0], &q[1] - &p[1]]).collect())
        .collect()
}
/// Erosion of a hull: every edge moves inwards by the support of the kernel.
/// The half planes stay sorted by direction, so one pass with a double-ended
/// queue intersects them. Touching at a point leaves no area.
fn convex_erode(a: &[Point], b: &Rings) -> Vec<Point> {
    type Side = (Point, Q);
    // Points of a side satisfy `cross(edge, p) >= offset`.
    let inside = |(edge, offset): &Side, p: &Point| cross(edge, p) > *offset;
    let meet = |a: &Side, b: &Side| -> Option<Point> {
        let turn = cross(&a.0, &b.0);
        (turn > Q::zero())
            .then(|| std::array::from_fn(|k| (&a.1 * &b.0[k] - &b.1 * &a.0[k]) / &turn))
    };
    // Neighbours in the queue with the corner between them.
    let mut sides: std::collections::VecDeque<Side> = Default::default();
    let mut corners: std::collections::VecDeque<Point> = Default::default();
    for (edge, start) in directions(a).into_iter().zip(a) {
        let support = b.iter().flatten().map(|p| cross(&edge, p)).min().unwrap();
        let offset = cross(&edge, start) - support;
        let side = (edge, offset);
        while corners.back().is_some_and(|p| !inside(&side, p)) {
            corners.pop_back();
            sides.pop_back();
        }
        while corners.front().is_some_and(|p| !inside(&side, p)) {
            corners.pop_front();
            sides.pop_front();
        }
        if let Some(last) = sides.back() {
            // A turn of a half circle or more after the removals: nothing is left.
            let Some(corner) = meet(last, &side) else {
                return Vec::new();
            };
            corners.push_back(corner);
        }
        sides.push_back(side);
    }
    while corners.back().is_some_and(|p| !inside(&sides[0], p)) {
        corners.pop_back();
        sides.pop_back();
    }
    while corners
        .front()
        .is_some_and(|p| !inside(&sides[sides.len() - 1], p))
    {
        corners.pop_front();
        sides.pop_front();
    }
    if sides.len() < 3 {
        return Vec::new();
    }
    let Some(corner) = meet(&sides[sides.len() - 1], &sides[0]) else {
        return Vec::new();
    };
    corners.push_back(corner);
    hull(corners.into())
}
pub(super) fn erode(a: &Rings, b: &Rings) -> Result<Rings> {
    if b.is_empty() {
        return Err(refused("Erosion by an empty filled kernel is unbounded"));
    }
    if a.is_empty() {
        return Ok(Vec::new());
    }
    bounded(a)?;
    bounded(b)?;
    if a.len() == 1
        && let Some(convex) = convex_ring(&a[0])
    {
        let h = convex_erode(&convex, b);
        return Ok(if h.is_empty() { Vec::new() } else { vec![h] });
    }
    let candidate = shifted(a, &b[0][0]);
    let mut points = Vec::new();
    for p in candidate.iter().flatten() {
        for q in b.iter().flatten() {
            points.push([&p[0] + &q[0], &p[1] + &q[1]]);
        }
    }
    let lo: Point = std::array::from_fn(|k| points.iter().map(|p| &p[k]).min().unwrap() - Q::one());
    let hi: Point = std::array::from_fn(|k| points.iter().map(|p| &p[k]).max().unwrap() + Q::one());
    let universe = vec![vec![
        lo.clone(),
        [hi[0].clone(), lo[1].clone()],
        hi.clone(),
        [lo[0].clone(), hi[1].clone()],
    ]];
    let complement = arrangement::boolean(&universe, a, "difference")?;
    let reflected = b
        .iter()
        .map(|r| r.iter().map(|p| [-&p[0], -&p[1]]).collect())
        .collect();
    let forbidden = sum(&complement, &reflected)?;
    let out = arrangement::boolean(&candidate, &forbidden, "difference")?;
    bounded(&out)?;
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ring(a: &[[i64; 2]]) -> Vec<Point> {
        a.iter()
            .map(|p| p.map(|v| Q::from_integer(v.into())))
            .collect()
    }
    #[test]
    fn a_convolution_covers_the_sums_of_all_pieces() {
        let mut seed = 5_u64;
        let mut draw = |n: i64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as i64 % n
        };
        let hulls = [
            ring(&[[-2, -1], [1, -2], [3, 1], [0, 3], [-2, 1]]),
            ring(&[[0, 0], [7, 0], [7, 7], [0, 7]]),
            ring(&[[-1, 0], [1, -1], [1, 1]]),
        ];
        for round in 0..40 {
            // Teeth of random depth around, with a hole that may fill up.
            let depths: Vec<i64> = (0..8).map(|_| 9 + draw(16)).collect();
            let around = [
                [1, 0],
                [1, 1],
                [0, 1],
                [-1, 1],
                [-1, 0],
                [-1, -1],
                [0, -1],
                [1, -1],
            ];
            let outer: Vec<[i64; 2]> = around
                .iter()
                .zip(&depths)
                .map(|(d, r)| [d[0] * r, d[1] * r])
                .collect();
            let size = 1 + draw(4);
            let region = vec![
                ring(&outer),
                ring(&[[-size, 0], [0, size], [size, 0], [0, -size]]),
            ];
            let hull = &hulls[round % 3];
            let sum = sum_with_convex(&region, hull).unwrap();
            assert_eq!(
                sum,
                sum_of_cells(&region, &vec![hull.clone()]).unwrap(),
                "{round}"
            );
        }
    }
    fn sum_of_all_vertices(a: &[Point], b: &[Point]) -> Vec<Point> {
        hull(
            a.iter()
                .flat_map(|p| b.iter().map(|q| [&p[0] + &q[0], &p[1] + &q[1]]))
                .collect(),
        )
    }
    /// Cuts the whole polygon by one side after another.
    fn erode_by_clipping(a: &[Point], b: &Rings) -> Vec<Point> {
        let mut out: Vec<_> = a.iter().map(|p| sub(p, &b[0][0])).collect();
        for i in 0..a.len() {
            let edge = sub(&a[(i + 1) % a.len()], &a[i]);
            let support = b.iter().flatten().map(|p| cross(&edge, p)).min().unwrap();
            let side = |p: &Point| cross(&edge, &sub(p, &a[i])) + &support;
            let mut clipped = Vec::new();
            for j in 0..out.len() {
                let (p, q) = (&out[j], &out[(j + 1) % out.len()]);
                let (x, y) = (side(p), side(q));
                if x >= Q::zero() {
                    clipped.push(p.clone());
                }
                if (x < Q::zero() && y > Q::zero()) || (x > Q::zero() && y < Q::zero()) {
                    let t = &x / (&x - &y);
                    clipped.push([&p[0] + (&q[0] - &p[0]) * &t, &p[1] + (&q[1] - &p[1]) * &t]);
                }
            }
            out = hull(clipped);
        }
        out
    }
    #[test]
    fn convex_shortcuts_match_the_general_operations() {
        let mut seed = 7u64;
        let mut random = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % n) as i64
        };
        let mut polygon = |count: usize, size: u64| {
            hull(ring(
                &(0..count)
                    .map(|_| [random(size), random(size)])
                    .collect::<Vec<_>>(),
            ))
        };
        let (mut empty, mut solid) = (0, 0);
        for round in 0..400 {
            let a = polygon(3 + round % 14, 24);
            let b = polygon(3 + round % 5, 3 + (round % 17) as u64);
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let whole = convex_sum(&a, &b);
            assert_eq!(whole, sum_of_all_vertices(&a, &b));
            // One ring is already in the form that a union gives.
            assert_eq!(
                arrangement::union(&vec![whole.clone()]).unwrap(),
                vec![whole]
            );
            let eroded = convex_erode(&a, &vec![b.clone()]);
            assert_eq!(eroded, erode_by_clipping(&a, &vec![b]));
            if eroded.is_empty() {
                empty += 1;
            } else {
                solid += 1;
            }
        }
        assert!(empty > 40 && solid > 40, "{empty} {solid}");
    }
    #[test]
    fn exact_nonconvex_holes_and_collapsed_erosion() {
        let a = vec![ring(&[[0, 0], [4, 0], [4, 4], [0, 4]])];
        let b = vec![ring(&[[-1, -1], [1, -1], [1, 1], [-1, 1]])];
        let s = sum(&a, &b).unwrap();
        assert_eq!(arrangement::area(&s[0]), Q::from_integer(36.into()));
        let e = erode(&a, &b).unwrap();
        assert_eq!(arrangement::area(&e[0]), Q::from_integer(4.into()));
        assert!(
            erode(&a, &vec![ring(&[[-3, -3], [3, -3], [3, 3], [-3, 3]])])
                .unwrap()
                .is_empty()
        );
        let l = vec![ring(&[[0, 0], [4, 0], [4, 1], [1, 1], [1, 4], [0, 4]])];
        assert_eq!(
            sum(&l, &b)
                .unwrap()
                .iter()
                .map(|r| arrangement::area(r))
                .sum::<Q>(),
            Q::from_integer(27.into())
        );
        let frame = vec![
            ring(&[[0, 0], [10, 0], [10, 10], [0, 10]]),
            ring(&[[3, 3], [3, 7], [7, 7], [7, 3]]),
        ];
        let s = sum(&frame, &b).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(
            s.iter().map(|r| arrangement::area(r)).sum::<Q>(),
            Q::from_integer(140.into())
        );
        let e = erode(&frame, &b).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(
            e.iter().map(|r| arrangement::area(r)).sum::<Q>(),
            Q::from_integer(28.into())
        );
    }
}
