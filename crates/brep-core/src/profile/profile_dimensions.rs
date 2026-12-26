//! Dimensions that drive a profile made of any curves.
//!
//! The ends of the curves are the nodes of the profile. An edit moves nodes and
//! carries every curve between them by the similarity that takes its old ends
//! to the new ones: lines stay lines and arcs stay arcs. Smooth joints remain
//! smooth, pieces of one curve remain one curve, and all other dimensions keep
//! their values. Of all such changes the smallest is taken, and first of all
//! one that leaves lines in their places or at least in their directions, and
//! arcs at their radii.
use nurbs_core::{Error, Result, curve::Curve};

type P2 = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    Length {
        a: usize,
        b: usize,
    },
    Horizontal {
        a: usize,
        b: usize,
    },
    Vertical {
        a: usize,
        b: usize,
    },
    /// Degrees from b-a to b-c, counterclockwise.
    Angle {
        a: usize,
        b: usize,
        c: usize,
    },
    /// Radius of the arc that starts at the node.
    Radius {
        a: usize,
    },
}

/// Curves of a profile with all loops in one row.
const MAX_CURVES: usize = 128;
const MAX_DIMENSIONS: usize = 96;
/// Directions that differ less than this are one.
const SMOOTH: f64 = 1e-6;
/// Curvatures that differ by less than this part belong to one curve.
const SAME_CURVATURE: f64 = 1e-4;
/// How much more moving a line aside counts than moving along it.
const ASIDE: f64 = 1e3;

fn refused(message: &str) -> Error {
    Error::new("BREP_PROFILE_DIMENSION", message)
}
fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn side(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

struct Span {
    ends: [usize; 2],
    chord: P2,
    /// Unit directions of travel and curvatures at both ends.
    directions: [P2; 2],
    curvatures: [f64; 2],
    line: bool,
    /// Signed radius of an arc.
    radius: Option<f64>,
}

impl Span {
    fn new(curve: &Curve, ends: [usize; 2], nodes: &[P2]) -> Result<Self> {
        let [low, high] = curve.domain();
        let frame = |part: f64| -> Result<(P2, f64)> {
            let e = curve.evaluate(low * (1. - part) + high * part)?;
            let (Some(d), Some(dd)) = (e.d1, e.d2) else {
                return Err(refused("A profile curve has no direction"));
            };
            let speed = d[0].hypot(d[1]);
            if speed <= 0. {
                return Err(refused("A profile curve has no direction"));
            }
            let turn = side([d[0], d[1]], [dd[0], dd[1]]) / speed.powi(3);
            Ok(([d[0] / speed, d[1] / speed], turn))
        };
        let samples = [0., 0.19, 0.5, 0.77, 1.]
            .into_iter()
            .map(frame)
            .collect::<Result<Vec<_>>>()?;
        let first = samples[0].1;
        let chord = minus(nodes[ends[1]], nodes[ends[0]]);
        let length = chord[0].hypot(chord[1]);
        let line = curve.control_points.iter().all(|p| {
            side(chord, minus([p[0], p[1]], nodes[ends[0]])).abs() <= 1e-9 * length * length.max(1.)
        });
        let round = !line
            && samples
                .iter()
                .all(|s| (s.1 - first).abs() <= 1e-8 * first.abs());
        Ok(Self {
            ends,
            chord,
            directions: [samples[0].0, samples[4].0],
            curvatures: [first, samples[4].1],
            line,
            radius: round.then_some(1. / first),
        })
    }

    fn is_closed(&self) -> bool {
        self.chord[0].hypot(self.chord[1]) <= 1e-9
    }
}

/// A profile prepared for measuring and editing.
pub struct Dimensioned<'a> {
    loops: &'a [Vec<Curve>],
    nodes: Vec<P2>,
    spans: Vec<Span>,
    /// Spans that follow each other smoothly, and whether they are one curve.
    smooth: Vec<(usize, usize, bool)>,
}

impl<'a> Dimensioned<'a> {
    pub fn new(loops: &'a [Vec<Curve>]) -> Result<Self> {
        let count = loops.iter().map(Vec::len).sum::<usize>();
        if count == 0 || count > MAX_CURVES || loops.iter().any(Vec::is_empty) {
            return Err(refused("A dimensioned profile has 1 to 128 curves"));
        }
        let mut nodes = Vec::with_capacity(count);
        for curve in loops.iter().flatten() {
            let p = curve
                .control_points
                .first()
                .filter(|p| p.len() >= 2)
                .ok_or_else(|| refused("A profile curve has no points"))?;
            nodes.push([p[0], p[1]]);
        }
        let mut spans = Vec::with_capacity(count);
        let mut smooth = Vec::new();
        let mut start = 0;
        for wire in loops {
            for (i, curve) in wire.iter().enumerate() {
                let ends = [start + i, start + (i + 1) % wire.len()];
                spans.push(Span::new(curve, ends, &nodes)?);
            }
            for i in 0..wire.len() {
                let (a, b) = (start + i, start + (i + 1) % wire.len());
                if a == b {
                    continue;
                }
                let (u, v) = (spans[a].directions[1], spans[b].directions[0]);
                if side(u, v).abs() > SMOOTH || dot(u, v) <= 0. {
                    continue;
                }
                let (k, l) = (spans[a].curvatures[1], spans[b].curvatures[0]);
                let least = 1e-9 + SAME_CURVATURE * k.abs().max(l.abs());
                let one = !spans[a].line && !spans[b].line && (k - l).abs() <= least;
                smooth.push((a, b, one));
            }
            start += wire.len();
        }
        Ok(Self {
            loops,
            nodes,
            spans,
            smooth,
        })
    }

    pub fn nodes(&self) -> &[P2] {
        &self.nodes
    }

    /// Centre, radius and middle point of the arc that starts at a node.
    pub fn arc(&self, node: usize) -> Option<(P2, f64, P2)> {
        let span = self.spans.get(node)?;
        let radius = span.radius?;
        let (p, d) = (self.nodes[node], span.directions[0]);
        let centre = [p[0] - radius * d[1], p[1] + radius * d[0]];
        let curve = self.loops.iter().flatten().nth(node)?;
        let [low, high] = curve.domain();
        let middle = curve.evaluate((low + high) / 2.).ok()?.point;
        Some((centre, radius.abs(), [middle[0], middle[1]]))
    }

    fn check(&self, dimension: Dimension) -> Result<()> {
        let inside = |i: usize| i < self.nodes.len();
        let valid = match dimension {
            Dimension::Length { a, b }
            | Dimension::Horizontal { a, b }
            | Dimension::Vertical { a, b } => inside(a) && inside(b) && a != b,
            Dimension::Angle { a, b, c } => {
                inside(a) && inside(b) && inside(c) && a != b && b != c && a != c
            }
            Dimension::Radius { a } => self.spans.get(a).is_some_and(|s| s.radius.is_some()),
        };
        if valid {
            Ok(())
        } else {
            Err(refused("A dimension refers to no node or arc"))
        }
    }

    pub fn value(&self, dimension: Dimension) -> Result<f64> {
        self.check(dimension)?;
        Ok(self.measure(dimension, &self.nodes))
    }

    fn measure(&self, dimension: Dimension, at: &[P2]) -> f64 {
        match dimension {
            Dimension::Length { a, b } => {
                let d = minus(at[b], at[a]);
                d[0].hypot(d[1])
            }
            Dimension::Horizontal { a, b } => at[b][0] - at[a][0],
            Dimension::Vertical { a, b } => at[b][1] - at[a][1],
            Dimension::Angle { a, b, c } => {
                let (u, w) = (minus(at[a], at[b]), minus(at[c], at[b]));
                side(u, w).atan2(dot(u, w)).to_degrees()
            }
            Dimension::Radius { a } => {
                let span = &self.spans[a];
                let radius = span.radius.unwrap_or(0.).abs();
                if span.is_closed() {
                    return radius;
                }
                let d = minus(at[span.ends[1]], at[span.ends[0]]);
                radius * d[0].hypot(d[1]) / span.chord[0].hypot(span.chord[1])
            }
        }
    }

    /// The profile with one or more dimensions at new values.
    pub fn edit(
        &self,
        dimensions: &[Dimension],
        edits: &[(usize, f64)],
    ) -> Result<Vec<Vec<Curve>>> {
        if dimensions.len() > MAX_DIMENSIONS {
            return Err(refused("Too many dimensions"));
        }
        let mut targets = Vec::with_capacity(dimensions.len());
        for d in dimensions {
            targets.push((*d, self.value(*d)?));
        }
        let mut anchor = None;
        let mut resized = vec![false; self.spans.len()];
        for &(index, value) in edits {
            let Some(target) = targets.get_mut(index) else {
                return Err(refused("Unknown dimension"));
            };
            let valid = match target.0 {
                Dimension::Length { .. } | Dimension::Radius { .. } => {
                    (1e-6..=1e6).contains(&value)
                }
                Dimension::Angle { .. } => (-180. ..=180.).contains(&value),
                _ => value.abs() <= 1e6,
            };
            if !valid {
                return Err(refused("A dimension value is out of range"));
            }
            target.1 = value;
            match target.0 {
                Dimension::Length { a, .. }
                | Dimension::Horizontal { a, .. }
                | Dimension::Vertical { a, .. } => anchor = anchor.or(Some(a)),
                Dimension::Angle { b, .. } => anchor = anchor.or(Some(b)),
                Dimension::Radius { a } => {
                    if self.spans[a].is_closed() {
                        return Err(refused("A closed curve has no ends to move"));
                    }
                    resized[a] = true;
                }
            }
        }
        // The other pieces of a resized arc change with it.
        for _ in 0..self.spans.len() {
            for &(a, b, one) in &self.smooth {
                if one && resized[a] != resized[b] {
                    (resized[a], resized[b]) = (true, true);
                }
            }
        }
        let mut message = "The dimensions contradict each other";
        for (directions, radii, places) in [
            (true, true, true),
            (true, true, false),
            (true, false, true),
            (true, false, false),
            (false, true, true),
            (false, true, false),
            (false, false, true),
            (false, false, false),
        ] {
            let keep = Keep {
                places,
                directions,
                radii,
            };
            let Some(nodes) = self.solve(&targets, anchor, &resized, keep) else {
                continue;
            };
            let moved = self.rebuild(&nodes);
            if crate::bezier_profile::validate_profile(&moved, 1e-7).is_ok() {
                return Ok(moved);
            }
            message = "The profile would cross itself at this value";
        }
        Err(refused(message))
    }

    /// Ratio of the new chord of a span to the old one, as a complex number.
    fn ratio(&self, span: usize, at: &[P2]) -> P2 {
        let s = &self.spans[span];
        if s.is_closed() {
            return [1., 0.];
        }
        let c = minus(at[s.ends[1]], at[s.ends[0]]);
        let square = dot(s.chord, s.chord);
        [dot(s.chord, c) / square, side(s.chord, c) / square]
    }

    /// Derivatives of the parts of the ratio by the end of a span; those by
    /// its start are opposite.
    fn slopes(&self, span: usize) -> [P2; 2] {
        let s = &self.spans[span];
        if s.is_closed() {
            return [[0.; 2]; 2];
        }
        let square = dot(s.chord, s.chord);
        let c = [s.chord[0] / square, s.chord[1] / square];
        [c, [-c[1], c[0]]]
    }

    /// All conditions on the nodes, as rows of a linear system about `at`.
    fn conditions(
        &self,
        targets: &[(Dimension, f64)],
        anchor: Option<usize>,
        resized: &[bool],
        keep: Keep,
        at: &[P2],
        size: f64,
    ) -> Vec<Row> {
        let mut rows = Vec::new();
        let ratios: Vec<P2> = (0..self.spans.len()).map(|i| self.ratio(i, at)).collect();
        // A combination of ratio parts: (span, factor of the real part, of the other).
        let combine = |parts: &[(usize, P2)], residual: f64| {
            let mut row = Row::new(residual * size);
            for &(span, factor) in parts {
                let [re, im] = self.slopes(span);
                let g = std::array::from_fn(|k| (factor[0] * re[k] + factor[1] * im[k]) * size);
                row.add(self.spans[span].ends[1], g);
                row.add(self.spans[span].ends[0], [-g[0], -g[1]]);
            }
            row
        };
        for &(a, b, one) in &self.smooth {
            let (u, v) = (ratios[a], ratios[b]);
            if one {
                rows.push(combine(&[(a, [1., 0.]), (b, [-1., 0.])], u[0] - v[0]));
                rows.push(combine(&[(a, [0., 1.]), (b, [0., -1.])], u[1] - v[1]));
            } else {
                rows.push(combine(
                    &[(a, [v[1], -v[0]]), (b, [-u[1], u[0]])],
                    side(u, v),
                ));
            }
        }
        for (i, span) in self.spans.iter().enumerate() {
            let u = ratios[i];
            if span.is_closed() {
                // Its one node may move only as a whole, which changes nothing.
                continue;
            }
            if span.line && keep.directions {
                rows.push(combine(&[(i, [0., 1.])], u[1]));
            }
            if span.radius.is_some() && keep.radii && !resized[i] {
                let square = dot(u, u);
                rows.push(combine(&[(i, [2. * u[0], 2. * u[1]])], square - 1.));
            }
        }
        for &(dimension, value) in targets {
            let now = self.measure(dimension, at);
            let mut row = Row::new(now - value);
            match dimension {
                Dimension::Length { a, b } => {
                    let d = minus(at[b], at[a]);
                    let u = [d[0] / now, d[1] / now];
                    row.add(b, u);
                    row.add(a, [-u[0], -u[1]]);
                }
                Dimension::Horizontal { a, b } => {
                    row.add(b, [1., 0.]);
                    row.add(a, [-1., 0.]);
                }
                Dimension::Vertical { a, b } => {
                    row.add(b, [0., 1.]);
                    row.add(a, [0., -1.]);
                }
                Dimension::Angle { a, b, c } => {
                    let error = (now - value + 180.).rem_euclid(360.) - 180.;
                    row.residual = error.to_radians() * size;
                    let turn = |p: usize| -> P2 {
                        let d = minus(at[p], at[b]);
                        let square = dot(d, d);
                        [-d[1] / square * size, d[0] / square * size]
                    };
                    let (u, w) = (turn(a), turn(c));
                    row.add(c, w);
                    row.add(a, [-u[0], -u[1]]);
                    row.add(b, [u[0] - w[0], u[1] - w[1]]);
                }
                Dimension::Radius { a } => {
                    let span = &self.spans[a];
                    if span.is_closed() {
                        continue;
                    }
                    let d = minus(at[span.ends[1]], at[span.ends[0]]);
                    let square = dot(d, d);
                    let u = [now * d[0] / square, now * d[1] / square];
                    row.add(span.ends[1], u);
                    row.add(span.ends[0], [-u[0], -u[1]]);
                }
            }
            rows.push(row);
        }
        if let Some(node) = anchor {
            for k in 0..2 {
                let mut row = Row::new(at[node][k] - self.nodes[node][k]);
                row.add(node, std::array::from_fn(|i| f64::from(u8::from(i == k))));
                rows.push(row);
            }
        }
        if keep.places {
            // Last, so that a line leaves its place only where all else needs it.
            for span in self.spans.iter().filter(|s| s.line) {
                let length = span.chord[0].hypot(span.chord[1]);
                let normal = [-span.chord[1] / length, span.chord[0] / length];
                for node in span.ends {
                    let mut row = Row::new(dot(normal, minus(at[node], self.nodes[node])));
                    row.add(node, normal);
                    row.wish = true;
                    rows.push(row);
                }
            }
        }
        rows
    }

    /// Places of the nodes that meet all conditions with the least movement.
    fn solve(
        &self,
        targets: &[(Dimension, f64)],
        anchor: Option<usize>,
        resized: &[bool],
        keep: Keep,
    ) -> Option<Vec<P2>> {
        let size = self
            .nodes
            .iter()
            .flat_map(|p| minus(*p, self.nodes[0]))
            .fold(1e-3_f64, |s, v| s.max(v.abs()));
        let metric = Metric::new(self)?;
        let start: Vec<(Dimension, f64)> = targets
            .iter()
            .map(|t| (t.0, self.measure(t.0, &self.nodes)))
            .collect();
        // Far values are reached in several steps.
        'steps: for steps in [1, 6, 36] {
            let mut at = self.nodes.clone();
            for step in 1..=steps {
                let part = step as f64 / steps as f64;
                let goal: Vec<(Dimension, f64)> = targets
                    .iter()
                    .zip(&start)
                    .map(|(t, s)| {
                        (
                            t.0,
                            if step == steps {
                                t.1
                            } else {
                                s.1 + part * (t.1 - s.1)
                            },
                        )
                    })
                    .collect();
                let mut met = false;
                for _ in 0..40 {
                    let rows = self.conditions(&goal, anchor, resized, keep, &at, size);
                    let worst = rows
                        .iter()
                        .filter(|r| !r.wish)
                        .fold(0_f64, |s, r| s.max(r.residual.abs()));
                    if !worst.is_finite() {
                        continue 'steps;
                    }
                    if worst <= 1e-11 * size.max(1.) {
                        met = true;
                        break;
                    }
                    let moved = metric.least(&rows, &at, &self.nodes);
                    at = self
                        .nodes
                        .iter()
                        .zip(moved.as_chunks::<2>().0)
                        .map(|(p, d)| [p[0] + d[0], p[1] + d[1]])
                        .collect();
                }
                if !met {
                    continue 'steps;
                }
            }
            let upright = |&(a, b, _): &(usize, usize, bool)| {
                dot(self.ratio(a, &at), self.ratio(b, &at)) > 0.
            };
            let kept = |i: usize| {
                let r = self.ratio(i, &at);
                r[0].hypot(r[1]) > 1e-6 && !(keep.directions && self.spans[i].line && r[0] <= 0.)
            };
            if self.smooth.iter().all(upright) && (0..self.spans.len()).all(kept) {
                return Some(at);
            }
        }
        None
    }

    /// Every curve carried by the similarity between its old and new ends.
    fn rebuild(&self, nodes: &[P2]) -> Vec<Vec<Curve>> {
        let mut spans = self.spans.iter().enumerate();
        let mut moved = self.loops.to_vec();
        for (curve, (i, span)) in moved.iter_mut().flatten().zip(&mut spans) {
            let r = self.ratio(i, nodes);
            let (from, to) = (self.nodes[span.ends[0]], nodes[span.ends[0]]);
            for p in &mut curve.control_points {
                let d = [p[0] - from[0], p[1] - from[1]];
                p[0] = to[0] + r[0] * d[0] - r[1] * d[1];
                p[1] = to[1] + r[1] * d[0] + r[0] * d[1];
            }
            let last = curve.control_points.len() - 1;
            curve.control_points[0][..2].copy_from_slice(&to);
            curve.control_points[last][..2].copy_from_slice(&nodes[span.ends[1]]);
        }
        moved
    }
}

/// What an edit leaves alone.
#[derive(Clone, Copy)]
struct Keep {
    /// Every line that the dimensions let stay.
    places: bool,
    directions: bool,
    radii: bool,
}

/// One condition: its present error and its derivatives by the nodes.
struct Row {
    residual: f64,
    slopes: Vec<(usize, P2)>,
    /// Met only if the conditions before it allow.
    wish: bool,
}

impl Row {
    fn new(residual: f64) -> Self {
        Self {
            residual,
            slopes: Vec::with_capacity(4),
            wish: false,
        }
    }
    fn add(&mut self, node: usize, slope: P2) {
        self.slopes.push((node, slope));
    }
}

/// Lower triangle of the Cholesky factor of the cost of moving the nodes.
struct Metric {
    size: usize,
    factor: Vec<f64>,
}

impl Metric {
    fn new(profile: &Dimensioned) -> Option<Self> {
        let size = 2 * profile.nodes.len();
        let mut cost = vec![0.; size * size];
        for i in 0..size {
            cost[i * size + i] = 1.;
        }
        for span in profile.spans.iter().filter(|s| s.line) {
            let length = span.chord[0].hypot(span.chord[1]);
            let normal = [-span.chord[1] / length, span.chord[0] / length];
            for node in span.ends {
                for (i, a) in normal.iter().enumerate() {
                    for (j, b) in normal.iter().enumerate() {
                        cost[(2 * node + i) * size + 2 * node + j] += ASIDE * a * b;
                    }
                }
            }
        }
        for i in 0..size {
            for j in 0..=i {
                let known: f64 = (0..j)
                    .map(|k| cost[i * size + k] * cost[j * size + k])
                    .sum();
                let rest = cost[i * size + j] - known;
                cost[i * size + j] = if i == j {
                    if rest <= 0. {
                        return None;
                    }
                    rest.sqrt()
                } else {
                    rest / cost[j * size + j]
                };
            }
        }
        Some(Self { size, factor: cost })
    }

    /// The cheapest displacement from `from` that meets the linear conditions
    /// about `at`. Conditions that follow from others are passed over.
    fn least(&self, rows: &[Row], at: &[P2], from: &[P2]) -> Vec<f64> {
        let n = self.size;
        let mut basis: Vec<(Vec<f64>, f64)> = Vec::new();
        for row in rows {
            let mut v = vec![0.; n];
            let mut wanted = -row.residual;
            for &(node, g) in &row.slopes {
                for k in 0..2 {
                    v[2 * node + k] += g[k];
                    wanted += g[k] * (at[node][k] - from[node][k]);
                }
            }
            // In coordinates where the cost is the plain square.
            for i in 0..n {
                let known: f64 = (0..i).map(|k| self.factor[i * n + k] * v[k]).sum();
                v[i] = (v[i] - known) / self.factor[i * n + i];
            }
            let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            for _ in 0..2 {
                for (q, value) in &basis {
                    let along: f64 = q.iter().zip(&v).map(|(a, b)| a * b).sum();
                    v.iter_mut().zip(q).for_each(|(x, q)| *x -= along * q);
                    wanted -= along * value;
                }
            }
            let rest = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if rest <= 1e-7 * length {
                continue;
            }
            v.iter_mut().for_each(|x| *x /= rest);
            basis.push((v, wanted / rest));
        }
        let mut result = vec![0.; n];
        for (q, value) in &basis {
            result.iter_mut().zip(q).for_each(|(x, q)| *x += value * q);
        }
        for i in (0..n).rev() {
            let known: f64 = (i + 1..n).map(|k| self.factor[k * n + i] * result[k]).sum();
            result[i] = (result[i] - known) / self.factor[i * n + i];
        }
        result
    }
}

#[cfg(test)]
#[path = "profile_dimensions_tests.rs"]
mod tests;
