//! One arrangement of two compound outlines.
//!
//! The work goes in stages of bounded length with a pause between them, so a host can stay
//! responsive during a union of a few thousand outlines, and can drop it.
use super::area::{area, convex_boundary, coordinate_metrics, filled};
use super::winding::WindingIndex;
use super::{Point, Rings, cross2, sub2};
use crate::limits;
use crate::pause::pause;
use crate::tessellation::FillRule;
use crate::{Result, check, error};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeSet;

/// Work between two pauses: pairs of edges compared, pieces of edges classified and points
/// of the result traced. Each is one to three milliseconds of native code.
const PAIRS: usize = 1 << 18;
const PIECES: usize = 2_048;
const TRACED: usize = 8_192;

/// Splits the outlines at their intersections, classifies the two sides of every piece and
/// keeps the boundary of the result. A missing rule means a positive winding.
pub(super) async fn arrange(
    a: &Rings,
    b: &Rings,
    op: &str,
    [rule_a, rule_b]: [Option<FillRule>; 2],
) -> Result<Rings> {
    let edges: Vec<[Point; 2]> = a
        .iter()
        .chain(b)
        .flat_map(|r| (0..r.len()).map(move |i| [r[i], r[(i + 1) % r.len()]]))
        .collect();
    check(
        edges.len() <= limits::ARRANGEMENT_EDGES,
        "Planar arrangement exceeds 65536 edges",
    )?;
    let (coordinate_scale, extent) = coordinate_metrics(a.iter().chain(b).flatten())?;
    if b.is_empty()
        && a.len() == 1
        && op == "union"
        && let Some(hull) = convex_boundary(&a[0])
    {
        return Ok(if rule_a.is_none() && area(&a[0]) < 0. {
            vec![]
        } else {
            vec![hull]
        });
    }
    // Geometric tolerances follow local extent; translating a tiny contour far
    // from the origin must not erase it. Retain an ULP floor for coordinates.
    let eps = (extent * 1e-12)
        .max(coordinate_scale * f64::EPSILON * 16.)
        .max(f64::MIN_POSITIVE);
    let mut work = Arrangement::new(edges, eps)?;
    pause().await;
    let mut at = 0;
    while at < work.order.len() {
        at = work.split(at)?;
        pause().await;
    }
    let winding = WindingIndex::new(a, b);
    let inside = |p: Point| {
        let mut count = [0; 2];
        winding.winding(p, &mut count);
        let x = filled(count[0], rule_a);
        let y = filled(count[1], rule_b);
        match op {
            "intersection" => x && y,
            "difference" => x && !y,
            "xor" | "exclude" => x != y,
            _ => x || y,
        }
    };
    let mut at = 0;
    while at < work.edges.len() {
        at = work.classify(at, &inside)?;
        pause().await;
    }
    work.close()?;
    pause().await;
    let mut rings: Vec<(f64, Vec<Point>)> = Vec::new();
    let mut traced = 0;
    while let Some(ring) = work.trace()? {
        traced += ring.len();
        // Redundant collinear samples are left by the splitting.
        let ring = without_collinear(ring, eps);
        let size = area(&ring).abs();
        if ring.len() >= 3 && size > eps * eps {
            rings.push((size, ring));
        }
        if traced >= TRACED {
            traced = 0;
            pause().await;
        }
    }
    rings.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(rings.into_iter().map(|(_, ring)| ring).collect())
}

/// What the stages hand to each other.
struct Arrangement {
    edges: Vec<[Point; 2]>,
    eps: f64,
    /// The axis swept along, and the edges in the order they are met.
    axis: usize,
    order: Vec<usize>,
    splits: Vec<Vec<f64>>,
    split_count: usize,
    points: Vec<Point>,
    ids: FxHashMap<(i64, i64), Vec<usize>>,
    pieces: FxHashSet<(usize, usize)>,
    boundary: BTreeSet<(usize, usize)>,
}

impl Arrangement {
    fn new(edges: Vec<[Point; 2]>, eps: f64) -> Result<Self> {
        let start = |i: usize, axis: usize| edges[i][0][axis].min(edges[i][1][axis]);
        let ordered = |axis: usize| {
            let mut order: Vec<usize> = (0..edges.len()).collect();
            order.sort_by(|&i, &j| start(i, axis).total_cmp(&start(j, axis)));
            order
        };
        let candidates = |order: &[usize], axis: usize| -> usize {
            order
                .iter()
                .enumerate()
                .map(|(at, &i)| {
                    let end = edges[i][0][axis].max(edges[i][1][axis]) + eps;
                    order[at + 1..].partition_point(|&j| start(j, axis) <= end)
                })
                .sum()
        };
        let mut axis = 0;
        let mut order = ordered(axis);
        // Long horizontal strips (wide strokes and retracing) make an x-only
        // sweep quadratic even when their y intervals are well separated.
        // Choose the cheaper exact 1D candidate count before visiting any pairs.
        if edges.len() >= 128 {
            let by_y = ordered(1);
            if candidates(&by_y, 1) < candidates(&order, 0) {
                axis = 1;
                order = by_y;
            }
        }
        check(
            candidates(&order, axis) <= limits::ARRANGEMENT_PAIR_CANDIDATES,
            "Planar candidate pair budget exceeded",
        )?;
        Ok(Self {
            eps,
            axis,
            order,
            splits: vec![vec![0., 1.]; edges.len()],
            split_count: 2 * edges.len(),
            edges,
            points: Vec::new(),
            ids: FxHashMap::default(),
            pieces: FxHashSet::default(),
            boundary: BTreeSet::new(),
        })
    }

    /// Splits the edges from place `from` of the sweep on at their intersections, each pair
    /// once, and returns where to go on.
    fn split(&mut self, from: usize) -> Result<usize> {
        let (eps, axis) = (self.eps, self.axis);
        let mut pairs = 0;
        for at in from..self.order.len() {
            if pairs >= PAIRS {
                return Ok(at);
            }
            let i = self.order[at];
            let [p, q] = self.edges[i];
            let d = sub2(q, p);
            let l2 = d[0] * d[0] + d[1] * d[1];
            if l2 <= eps * eps {
                continue;
            }
            for &j in &self.order[at + 1..] {
                let [r, s] = self.edges[j];
                if r[axis].min(s[axis]) > p[axis].max(q[axis]) + eps {
                    break;
                }
                pairs += 1;
                // Bounding-box rejection avoids expensive intersections for the many
                // short, separated edges of flattened curves.
                if (0..2).any(|k| {
                    p[k].min(q[k]) > r[k].max(s[k]) + eps || r[k].min(s[k]) > p[k].max(q[k]) + eps
                }) {
                    continue;
                }
                let e = sub2(s, r);
                let e2 = e[0] * e[0] + e[1] * e[1];
                if e2 <= eps * eps {
                    continue;
                }
                let mut add = |edge: usize, t: f64| {
                    if t > 0. && t < 1. {
                        self.splits[edge].push(t);
                        self.split_count += 1;
                    }
                };
                let rp = sub2(r, p);
                let den = cross2(d, e);
                // Subtraction of nearly equal cross-product terms cannot support a
                // reliable line intersection. Treat coincident supports as overlaps
                // rather than manufacturing distant split points from roundoff.
                let denominator_error =
                    (d[0] * e[1]).abs().max((d[1] * e[0]).abs()) * f64::EPSILON * 32.;
                let collinear = cross2(rp, d).abs() <= eps * l2.sqrt()
                    && cross2(sub2(s, p), d).abs() <= eps * l2.sqrt();
                if !collinear && den.abs() > denominator_error {
                    let t = cross2(rp, e) / den;
                    let u = cross2(rp, d) / den;
                    let te = eps / l2.sqrt();
                    let ue = eps / e2.sqrt();
                    if (-te..=1. + te).contains(&t) && (-ue..=1. + ue).contains(&u) {
                        add(i, t);
                        add(j, u);
                    }
                } else if collinear {
                    for v in [r, s] {
                        let v = sub2(v, p);
                        add(i, (v[0] * d[0] + v[1] * d[1]) / l2);
                    }
                    for v in [p, q] {
                        let v = sub2(v, r);
                        add(j, (v[0] * e[0] + v[1] * e[1]) / e2);
                    }
                }
                check(
                    self.split_count <= limits::ARRANGEMENT_SPLIT_POINTS,
                    "Planar intersection budget exceeded",
                )?;
            }
        }
        Ok(self.order.len())
    }

    /// Keeps the pieces with the result on one side only, from edge `from` on, and returns
    /// where to go on.
    fn classify(&mut self, from: usize, inside: &impl Fn(Point) -> bool) -> Result<usize> {
        let eps = self.eps;
        let mut pieces = 0;
        for i in from..self.edges.len() {
            if pieces >= PIECES {
                return Ok(i);
            }
            let [p, q] = self.edges[i];
            let d = sub2(q, p);
            let l2 = d[0] * d[0] + d[1] * d[1];
            if l2 <= eps * eps {
                continue;
            }
            let mut ts = std::mem::take(&mut self.splits[i]);
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|a, b| (*a - *b).abs() * l2.sqrt() <= eps);
            pieces += ts.len();
            for [t0, t1] in ts.array_windows() {
                let u = [p[0] + d[0] * t0, p[1] + d[1] * t0];
                let v = [p[0] + d[0] * t1, p[1] + d[1] * t1];
                let len = ((v[0] - u[0]).powi(2) + (v[1] - u[1]).powi(2)).sqrt();
                if len < eps {
                    continue;
                }
                // Interior pieces never take part in the tracing. Classify
                // before naming the ends: wide or crossing strokes give many
                // more inner intersections than visible boundary vertices.
                let mid = [(u[0] + v[0]) / 2., (u[1] + v[1]) / 2.];
                let delta = (eps * 8.).min(len * 1e-4);
                let n = [-d[1] / l2.sqrt() * delta, d[0] / l2.sqrt() * delta];
                let left = inside([mid[0] + n[0], mid[1] + n[1]]);
                let right = inside([mid[0] - n[0], mid[1] - n[1]]);
                if left == right {
                    continue;
                }
                let x = self.name(u);
                let y = self.name(v);
                if x == y || !self.pieces.insert((x.min(y), x.max(y))) {
                    continue;
                }
                check(
                    self.pieces.len() <= limits::ARRANGEMENT_ATOMS,
                    "Planar segment budget exceeded",
                )?;
                self.boundary.insert(if left { (x, y) } else { (y, x) });
            }
        }
        Ok(self.edges.len())
    }

    /// The number of a point, shared by all points within the tolerance.
    fn name(&mut self, v: Point) -> usize {
        let k = (
            (v[0] / self.eps).round() as i64,
            (v[1] / self.eps).round() as i64,
        );
        // The same intersection can round to adjacent hash cells when
        // evaluated on two different source segments.
        for dx in -1..=1 {
            for dy in -1..=1 {
                let near = self.ids.get(&(k.0 + dx, k.1 + dy)).into_iter().flatten();
                for &id in near {
                    let p = self.points[id];
                    if (p[0] - v[0]).hypot(p[1] - v[1]) <= self.eps {
                        return id;
                    }
                }
            }
        }
        let id = self.points.len();
        self.points.push(v);
        self.ids.entry(k).or_default().push(id);
        id
    }

    /// Makes sure that the kept pieces form closed outlines.
    fn close(&mut self) -> Result<()> {
        if !balanced(&self.boundary) {
            // Near-tangent intersections can generate distinct samples along the
            // same short support. Node those *boundary* overlaps once more, sharing
            // existing vertex identities rather than dropping open fragments.
            self.boundary = node_overlaps(&self.points, &self.boundary, self.eps)?;
        }
        check(balanced(&self.boundary), "Open planar arrangement boundary")
    }

    /// Takes the next closed outline from the boundary.
    fn trace(&mut self) -> Result<Option<Vec<Point>>> {
        let Some((start, next)) = self.boundary.pop_first() else {
            return Ok(None);
        };
        let points = &self.points;
        let mut ring = vec![points[start]];
        let mut at = next;
        let mut previous = start;
        while at != start {
            check(
                ring.len() <= limits::ARRANGEMENT_ATOMS,
                "Planar boundary exceeds budget",
            )?;
            ring.push(points[at]);
            let incoming = sub2(points[at], points[previous]);
            let turn = |end: usize| {
                let d = sub2(points[end], points[at]);
                cross2(incoming, d).atan2(incoming[0] * d[0] + incoming[1] * d[1])
            };
            let mut ways = self.boundary.range((at, 0)..=(at, usize::MAX)).copied();
            let mut edge = ways
                .next()
                .ok_or_else(|| error("Open planar arrangement boundary"))?;
            // Most vertices have one way on; the leftmost turn needs a comparison.
            if let Some(second) = ways.next() {
                let mut best = turn(edge.1);
                for way in std::iter::once(second).chain(ways) {
                    let angle = turn(way.1);
                    if angle.total_cmp(&best).is_gt() {
                        (edge, best) = (way, angle);
                    }
                }
            }
            self.boundary.remove(&edge);
            previous = at;
            at = edge.1;
        }
        Ok(Some(ring))
    }
}

fn balanced(boundary: &BTreeSet<(usize, usize)>) -> bool {
    let mut degree = FxHashMap::<usize, i32>::default();
    for &(a, b) in boundary {
        *degree.entry(a).or_default() += 1;
        *degree.entry(b).or_default() -= 1;
    }
    degree.values().all(|&count| count == 0)
}

/// Removes the points that lie on the line of their neighbours, always the first one that
/// does, until none is left or three points remain.
fn without_collinear(ring: Vec<Point>, eps: f64) -> Vec<Point> {
    let n = ring.len();
    let mut links = Links {
        before: (0..n).map(|i| (i + n - 1) % n).collect(),
        after: (0..n).map(|i| (i + 1) % n).collect(),
        count: n,
    };
    let straight = |i: usize, links: &Links| {
        let (p, v, q) = (ring[links.before[i]], ring[i], ring[links.after[i]]);
        cross2(sub2(v, p), sub2(q, v)).abs()
            < eps * ((v[0] - p[0]).hypot(v[1] - p[1]) + (q[0] - v[0]).hypot(q[1] - v[1]))
    };
    let mut first = 0;
    // Every point before `at` stays with its present neighbours.
    let mut at = first;
    while links.count > 3 {
        if !straight(at, &links) {
            at = links.after[at];
            if at == first {
                break;
            }
        } else if at == first {
            first = links.remove(at);
            at = first;
        } else {
            let previous = links.before[at];
            if links.remove(at) == first {
                // Without the last point the first one has a new neighbour too.
                while links.count > 3 && straight(first, &links) {
                    first = links.remove(first);
                }
            }
            at = previous;
        }
    }
    if links.count == n {
        return ring;
    }
    let mut at = first;
    (0..links.count)
        .map(|_| {
            let point = ring[at];
            at = links.after[at];
            point
        })
        .collect()
}

/// The points left on a ring, each with its neighbours.
struct Links {
    before: Vec<usize>,
    after: Vec<usize>,
    count: usize,
}

impl Links {
    /// Takes a point off the ring and returns the one after it.
    fn remove(&mut self, at: usize) -> usize {
        let (previous, next) = (self.before[at], self.after[at]);
        self.after[previous] = next;
        self.before[next] = previous;
        self.count -= 1;
        next
    }
}

/// Splits boundary pieces that overlap along one line at each other's ends and drops what
/// they cover twice in opposite directions.
fn node_overlaps(
    points: &[Point],
    boundary: &BTreeSet<(usize, usize)>,
    eps: f64,
) -> Result<BTreeSet<(usize, usize)>> {
    let edges: Vec<_> = boundary.iter().copied().collect();
    let mut order: Vec<_> = (0..edges.len()).collect();
    order.sort_by(|&i, &j| {
        points[edges[i].0][0]
            .min(points[edges[i].1][0])
            .total_cmp(&points[edges[j].0][0].min(points[edges[j].1][0]))
    });
    let mut splits: Vec<_> = edges.iter().map(|&(a, b)| vec![(0., a), (1., b)]).collect();
    let mut count = splits.len() * 2;
    for (position, &i) in order.iter().enumerate() {
        let (a, b) = edges[i];
        let (p, q) = (points[a], points[b]);
        let d = sub2(q, p);
        let len = d[0].hypot(d[1]);
        for &j in &order[position + 1..] {
            let (c, e) = edges[j];
            let (r, s) = (points[c], points[e]);
            if r[0].min(s[0]) > p[0].max(q[0]) + eps {
                break;
            }
            if r[1].min(s[1]) > p[1].max(q[1]) + eps || p[1].min(q[1]) > r[1].max(s[1]) + eps {
                continue;
            }
            if cross2(d, sub2(r, p)).abs() > eps * len || cross2(d, sub2(s, p)).abs() > eps * len {
                continue;
            }
            for (edge, from, to, nodes) in [(i, a, b, [c, e]), (j, c, e, [a, b])] {
                let start = points[from];
                let delta = sub2(points[to], start);
                let l2 = delta[0] * delta[0] + delta[1] * delta[1];
                for node in nodes {
                    if node == from || node == to {
                        continue;
                    }
                    let offset = sub2(points[node], start);
                    let t = (offset[0] * delta[0] + offset[1] * delta[1]) / l2;
                    if t > 0. && t < 1. {
                        splits[edge].push((t, node));
                        count += 1;
                    }
                }
            }
            check(
                count <= limits::ARRANGEMENT_SPLIT_POINTS,
                "Planar boundary noding budget exceeded",
            )?;
        }
    }
    let mut out = BTreeSet::new();
    for mut split in splits {
        split.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        split.dedup_by_key(|entry| entry.1);
        for pair in split.windows(2) {
            if pair[0].1 != pair[1].1 {
                out.insert((pair[0].1, pair[1].1));
            }
        }
    }
    let opposite: Vec<_> = out
        .iter()
        .filter(|&&(a, b)| out.contains(&(b, a)))
        .copied()
        .collect();
    for edge in opposite {
        out.remove(&edge);
    }
    Ok(out)
}
