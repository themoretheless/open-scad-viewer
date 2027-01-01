//! One bicubic patch in place of the endless row of patches beside an irregular corner.
use super::*;

/// Halvings of the last cell for the points it is measured at, and every second of those it is
/// fitted to: the largest error lies between the fitted ones.
const FINER: usize = 4;
const FINE: usize = 1 << FINER;
const PARTS: usize = FINE / 2;

/// Places in a square grid counted from its corner `at`, turning the same way everywhere.
fn turned(at: usize, last: usize, i: usize, j: usize) -> (usize, usize) {
    match at {
        0 => (i, j),
        1 => (last - j, i),
        2 => (last - i, last - j),
        _ => (j, last - i),
    }
}

/// A face of the net beside the irregular vertex: its base quad and the corner there.
type Sector = [usize; 2];

/// The part of the net around one vertex, two rows of cells on every side, refined.
fn local(mesh: &Mesh<'_>, sectors: &[Sector]) -> Net {
    let net = mesh.net;
    let n = net.n;
    let mut names = FxHashMap::default();
    let (mut points, mut corner) = (Vec::new(), Vec::new());
    let mut sharp = FxHashSet::default();
    let mut grids = Vec::with_capacity(sectors.len());
    for &[g, at] in sectors {
        let v = |i, j| {
            let (x, y) = turned(at, n, i, j);
            net.at(g, x, y)
        };
        let mut part = Vec::with_capacity(9);
        for j in 0..3 {
            for i in 0..3 {
                part.push(*names.entry(v(i, j)).or_insert_with(|| {
                    points.push(net.points[v(i, j)]);
                    corner.push(net.corner[v(i, j)]);
                    points.len() - 1
                }));
            }
        }
        for j in 0..3 {
            for i in 0..3 {
                for (x, y) in [(i + 1, j), (i, j + 1)] {
                    if x < 3 && y < 3 && mesh.is_sharp(v(i, j), v(x, y)) {
                        sharp.insert(edge(part[i + 3 * j], part[x + 3 * y]));
                    }
                }
            }
        }
        grids.push(part);
    }
    let mut part = Net {
        points,
        n: 2,
        grids,
        sharp,
        corner,
    };
    for _ in 0..FINER {
        part = part.refine();
    }
    part
}

/// Limit place of the vertex, and the normal there when no sharp edge ends at it.
fn limit(mesh: &Mesh<'_>, sectors: &[Sector]) -> (Point, Option<Point>) {
    let net = mesh.net;
    let v = |[g, at]: Sector, i, j| {
        let (x, y) = turned(at, net.n, i, j);
        net.at(g, x, y)
    };
    let centre = v(sectors[0], 0, 0);
    let p = net.points[centre];
    if net.corner[centre] {
        return (p, None);
    }
    // The faces in turn around the vertex, from a sharp edge if there is one.
    let ends: Vec<[usize; 2]> = sectors.iter().map(|&s| [v(s, 1, 0), v(s, 0, 1)]).collect();
    let is_sharp = |b: usize| mesh.is_sharp(centre, b);
    let start = ends.iter().position(|e| is_sharp(e[0])).unwrap_or(0);
    let mut turn = vec![start];
    while let Some(next) = ends
        .iter()
        .position(|e| e[0] == ends[turn[turn.len() - 1]][1])
        .filter(|&s| s != start)
    {
        turn.push(next);
    }
    let sharp: Vec<Point> = mesh.around.next[centre]
        .iter()
        .filter(|&&b| is_sharp(b))
        .map(|&b| net.points[b])
        .collect();
    if let [a, b] = sharp[..] {
        return (
            std::array::from_fn(|k| (4. * p[k] + a[k] + b[k]) / 6.),
            None,
        );
    }
    let n = turn.len();
    let mut ring: Vec<[Point; 2]> = turn
        .iter()
        .map(|&s| [net.points[ends[s][0]], net.points[v(sectors[s], 1, 1)]])
        .collect();
    if sharp.is_empty() {
        let m = n as f64;
        let place = std::array::from_fn(|k| {
            let sum: f64 = ring.iter().map(|[e, f]| 4. * e[k] + f[k]).sum();
            (m * m * p[k] + sum) / (m * (m + 5.))
        });
        return (place, Some(normal(&ring)));
    }
    // One sharp edge ends here: the same rules again and again, the vertex and its ring
    // alone decide where it goes.
    let mut at = p;
    for _ in 0..200 {
        let old = ring.clone();
        let centre = |i: usize| -> Point {
            std::array::from_fn(|k| {
                (at[k] + old[i][0][k] + old[i][1][k] + old[(i + 1) % n][0][k]) / 4.
            })
        };
        let centres: Vec<Point> = (0..n).map(centre).collect();
        for i in 0..n {
            let before = centres[(i + n - 1) % n];
            ring[i][0] = std::array::from_fn(|k| {
                if i == 0 {
                    (at[k] + old[0][0][k]) / 2.
                } else {
                    (at[k] + old[i][0][k] + before[k] + centres[i][k]) / 4.
                }
            });
            ring[i][1] = centres[i];
        }
        let m = n as f64;
        at = std::array::from_fn(|k| {
            let f = centres.iter().map(|c| c[k]).sum::<f64>() / m;
            let r = old.iter().map(|e| e[0][k]).sum::<f64>() / m;
            (f + r + (m - 2.) * at[k]) / m
        });
    }
    (at, None)
}

/// Normal of the limit surface at a smooth vertex with `ring` edges and diagonals.
fn normal(ring: &[[Point; 2]]) -> Point {
    let n = ring.len();
    let angle = std::f64::consts::TAU / n as f64;
    let a = 1. + angle.cos() + (angle / 2.).cos() * (2. * (9. + angle.cos())).sqrt();
    let mut span = [[0.; 3]; 2];
    for (i, [e, f]) in ring.iter().enumerate() {
        let (here, next) = (angle * i as f64, angle * (i + 1) as f64);
        for (t, [x, y]) in span
            .iter_mut()
            .zip([[here.cos(), next.cos()], [here.sin(), next.sin()]])
        {
            for k in 0..3 {
                t[k] += a * x * e[k] + (x + y) * f[k];
            }
        }
    }
    unit(math_core::cross(span[0], span[1])).unwrap_or_default()
}

fn unit(v: Point) -> Option<Point> {
    let length = math_core::norm(v);
    (length > 1e-12).then(|| v.map(|x| x / length))
}

fn bernstein(t: f64) -> [f64; 4] {
    let s = 1. - t;
    [s * s * s, 3. * t * s * s, 3. * t * t * s, t * t * t]
}

fn slopes(t: f64) -> [f64; 4] {
    let s = 1. - t;
    [
        -3. * s * s,
        3. * s * s - 6. * t * s,
        6. * t * s - 3. * t * t,
        3. * t * t,
    ]
}

fn mix(b: &Bezier, u: [f64; 4], v: [f64; 4]) -> Point {
    let mut out = [0.; 3];
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..3 {
                out[k] += u[i] * v[j] * b[i][j][k];
            }
        }
    }
    out
}

fn place(b: &Bezier, u: f64, v: f64) -> Point {
    mix(b, bernstein(u), bernstein(v))
}

pub(super) fn facing(b: &Bezier, u: f64, v: f64) -> Option<Point> {
    let along = mix(b, slopes(u), bernstein(v));
    let across = mix(b, bernstein(u), slopes(v));
    let cross = math_core::cross(along, across);
    // Two directions along one line, as where a smooth sharp edge turns one face over.
    if math_core::norm(cross) <= 1e-9 * math_core::norm(along) * math_core::norm(across) {
        return None;
    }
    unit(cross)
}

fn degrees(a: Point, b: Point) -> f64 {
    math_core::norm(math_core::cross(a, b))
        .atan2(math_core::dot(a, b))
        .to_degrees()
}

/// Least squares for the one unknown control of a patch.
#[derive(Default)]
struct Fit {
    whole: [[f64; 3]; 3],
    side: Point,
}

impl Fit {
    /// `weight * x` should be `rest`.
    fn place(&mut self, weight: f64, rest: Point) {
        for k in 0..3 {
            self.whole[k][k] += weight * weight;
            self.side[k] += weight * rest[k];
        }
    }

    /// `weight * x + known` should lie across `normal`.
    fn flat(&mut self, weight: f64, known: Point, normal: Point) {
        let off = math_core::dot(known, normal);
        for i in 0..3 {
            for j in 0..3 {
                self.whole[i][j] += weight * weight * normal[i] * normal[j];
            }
            self.side[i] -= weight * off * normal[i];
        }
    }

    fn solve(&self) -> Point {
        let [a, b, c] = self.whole;
        let whole = math_core::dot(a, math_core::cross(b, c));
        // The matrix is symmetric, its rows are its columns.
        [
            math_core::dot(self.side, math_core::cross(b, c)) / whole,
            math_core::dot(a, math_core::cross(self.side, c)) / whole,
            math_core::dot(a, math_core::cross(b, self.side)) / whole,
        ]
    }
}

/// How much the slopes count against the places in a fit.
const SLOPE: f64 = 2.;

pub(super) type Cache = FxHashMap<usize, Vec<(Sector, Bezier)>>;

/// The replacement of the cell at corner `at` of a base quad.
pub(super) fn replace(
    mesh: &Mesh<'_>,
    grid: usize,
    at: usize,
    accuracy: &mut LimitAccuracy,
    cache: &mut Cache,
) -> Result<Bezier> {
    let n = mesh.net.n;
    let (x, y) = turned(at, n, 0, 0);
    let centre = mesh.net.at(grid, x, y);
    if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(centre) {
        slot.insert(around(mesh, centre, accuracy)?);
    }
    let found = cache[&centre].iter().find(|(s, _)| *s == [grid, at]);
    let patch = found
        .ok_or_else(|| error("A corner of the cage could not be resolved"))?
        .1;
    accuracy.replaced += 1;
    let mut out = patch;
    for (i, row) in patch.iter().enumerate() {
        for (j, point) in row.iter().enumerate() {
            let (x, y) = turned(at, 3, i, j);
            out[x][y] = *point;
        }
    }
    Ok(out)
}

/// All the patches around one vertex, every one with the vertex at (0, 0).
fn around(
    mesh: &Mesh<'_>,
    centre: usize,
    accuracy: &mut LimitAccuracy,
) -> Result<Vec<(Sector, Bezier)>> {
    let n = mesh.net.n;
    let lost = || error("A corner of the cage could not be resolved");
    let sectors: Vec<Sector> = mesh.around.faces[centre]
        .iter()
        .map(|&f| {
            let k = mesh.cells[f].iter().position(|&v| v == centre)?;
            Some([f / (n * n), k])
        })
        .collect::<Option<_>>()
        .ok_or_else(lost)?;
    let (limit, flat) = limit(mesh, &sectors);
    let part = local(mesh, &sectors);
    let part = Mesh::new(&part);
    let mut out = Vec::with_capacity(sectors.len());
    let mut truths = Vec::new();
    for (s, &[g, at]) in sectors.iter().enumerate() {
        // A sector between sharp edges can be regular beside another that is not.
        let exact = |i, j| -> Option<Bezier> {
            let (x, y) = turned(at, n - 1, i, j);
            let patch = mesh.regular(g, x, y)?;
            Some(std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    let (x, y) = turned(at, 3, i, j);
                    patch[x][y]
                })
            }))
        };
        if let Some(patch) = exact(0, 0) {
            out.push(([g, at], patch));
            continue;
        }
        let [right, above, beyond] = [(1, 0), (0, 1), (1, 1)].map(|(i, j)| exact(i, j));
        let (right, above) = (right.ok_or_else(lost)?, above.ok_or_else(lost)?);
        beyond.ok_or_else(lost)?;
        let on = |a: Point, b: Point| -> Point { std::array::from_fn(|k| 2. * a[k] - b[k]) };
        let mut patch = [[limit; 4]; 4];
        for j in 0..4 {
            patch[3][j] = right[0][j];
            patch[2][j] = on(right[0][j], right[1][j]);
        }
        for i in 0..2 {
            patch[i][3] = above[i][0];
            patch[i][2] = on(above[i][0], above[i][1]);
        }
        let finer = |a: usize, b: usize| -> Option<(Bezier, f64, f64)> {
            let (i, j) = (a.min(FINE - 1), b.min(FINE - 1));
            let cell = part.regular(s, i, j)?;
            Some((cell, (a - i) as f64, (b - j) as f64))
        };
        let mut truth = Vec::with_capacity((FINE + 1) * (FINE + 1));
        for b in 0..=FINE {
            for a in 0..=FINE {
                if (a, b) == (0, 0) {
                    truth.push((limit, flat));
                    continue;
                }
                let (cell, u, v) = finer(a, b).ok_or_else(lost)?;
                truth.push((place(&cell, u, v), facing(&cell, u, v)));
            }
        }
        let t = |a: usize| a as f64 / PARTS as f64;
        let point = |a: usize, b: usize| truth[2 * a + 2 * b * (FINE + 1)].0;
        let rest = |p: Point, q: Point| -> Point { std::array::from_fn(|k| p[k] - q[k]) };
        let normal = |a: usize, b: usize| truth[2 * a + 2 * b * (FINE + 1)].1;
        for along_u in [true, false] {
            let (i, j) = if along_u { (1, 0) } else { (0, 1) };
            patch[i][j] = [0.; 3];
            let mut fit = Fit::default();
            for a in 1..PARTS {
                let (x, y) = if along_u { (a, 0) } else { (0, a) };
                let (u, v) = (t(x), t(y));
                fit.place(bernstein(t(a))[1], rest(point(x, y), place(&patch, u, v)));
                if let (Some(normal), Some(_)) = (normal(x, y), flat) {
                    let slope = if along_u {
                        mix(&patch, slopes(u), bernstein(v))
                    } else {
                        mix(&patch, bernstein(u), slopes(v))
                    };
                    let known = slope.map(|x| SLOPE * x);
                    fit.flat(SLOPE * slopes(t(a))[1], known, normal);
                }
            }
            let mut best = fit.solve();
            if let Some(normal) = flat {
                let off = math_core::dot(rest(best, limit), normal);
                best = std::array::from_fn(|k| best[k] - off * normal[k]);
            }
            patch[i][j] = best;
        }
        patch[1][1] = [0.; 3];
        let mut fit = Fit::default();
        for b in 1..PARTS {
            for a in 1..PARTS {
                let weight = bernstein(t(a))[1] * bernstein(t(b))[1];
                fit.place(weight, rest(point(a, b), place(&patch, t(a), t(b))));
            }
        }
        // The slope across a spoke decides the angle to the patch behind it.
        for a in 1..PARTS {
            let one = slopes(0.)[1] * bernstein(t(a))[1];
            for (x, y) in [(a, 0), (0, a)] {
                let slope = if y == 0 {
                    mix(&patch, bernstein(t(x)), slopes(0.))
                } else {
                    mix(&patch, slopes(0.), bernstein(t(y)))
                };
                if let Some(normal) = normal(x, y) {
                    let w = SLOPE * (PARTS as f64).sqrt();
                    fit.flat(w * one, slope.map(|x| w * x), normal);
                }
            }
        }
        patch[1][1] = fit.solve();
        truths.push((out.len(), truth));
        out.push(([g, at], patch));
    }
    // All in one plane: the surface is that plane, only its inner division differs.
    let places = truths
        .iter()
        .flat_map(|(_, truth)| truth.iter().map(|(p, _)| p));
    let controls = out.iter().flat_map(|(_, patch)| patch.iter().flatten());
    if flat::in_plane(places.chain(controls)) {
        return Ok(out);
    }
    let mut level = vec![false; out.len()];
    for (own, truth) in &truths {
        let patch = out[*own].1.iter().flatten();
        level[*own] = flat::in_plane(truth.iter().map(|(p, _)| p).chain(patch));
        if !level[*own] {
            measure(&out, *own, truth, accuracy);
            continue;
        }
        // Within its plane only the outline of the finished face can be wrong.
        let [right, above] = [(1, 0), (0, 1)].map(|(i, j)| {
            let (x, y) = turned(out[*own].0[1], n, i, j);
            mesh.is_sharp(centre, mesh.net.at(out[*own].0[0], x, y))
        });
        let mut rim: Vec<(Point, Option<Point>)> = vec![(limit, None); truth.len()];
        for a in 1..=FINE {
            for (at, sharp) in [(a, right), (a * (FINE + 1), above)] {
                if sharp {
                    rim[at].0 = truth[at].0;
                }
            }
        }
        measure(&out, *own, &rim, accuracy);
    }
    seams(mesh, &out, &level, accuracy);
    Ok(out)
}

/// Distance and angle from points of the limit surface to the patches. The patch may run
/// through the same places with other parameters, so the nearest place is looked for, also on
/// the patches beside it.
fn measure(
    patches: &[(Sector, Bezier)],
    own: usize,
    truth: &[(Point, Option<Point>)],
    accuracy: &mut LimitAccuracy,
) {
    for (c, &(p, normal)) in truth.iter().enumerate() {
        let start = [c % (FINE + 1), c / (FINE + 1)].map(|a| a as f64 / FINE as f64);
        let mut best = nearest(&patches[own].1, p, start);
        let mut on = own;
        if best.1.iter().any(|&t| t <= 0.) {
            for (other, (_, patch)) in patches.iter().enumerate() {
                for start in [[start[1], start[0]], [0., start[0]], [start[1], 0.]] {
                    let found = nearest(patch, p, start);
                    if other != own && found.0 < best.0 {
                        (best, on) = (found, other);
                    }
                }
            }
        }
        accuracy.distance = accuracy.distance.max(best.0);
        accuracy.samples += 1;
        // Across a sharp edge the normal belongs to the own face.
        let at = if on == own { best.1 } else { start };
        if let (Some(x), Some(y)) = (normal, facing(&patches[own].1, at[0], at[1])) {
            accuracy.normal_degrees = accuracy.normal_degrees.max(degrees(x, y));
        }
    }
}

/// Distance from a point to a patch and the parameters there, from a start close by.
fn nearest(patch: &Bezier, p: Point, start: [f64; 2]) -> (f64, [f64; 2]) {
    let gap = |[u, v]: [f64; 2]| -> Point {
        let q = place(patch, u, v);
        std::array::from_fn(|k| p[k] - q[k])
    };
    let mut at = start;
    let mut best = (math_core::norm(gap(at)), at);
    for _ in 0..6 {
        let along = mix(patch, slopes(at[0]), bernstein(at[1]));
        let across = mix(patch, bernstein(at[0]), slopes(at[1]));
        let away = gap(at);
        let dot = math_core::dot;
        let (a, b, c) = (dot(along, along), dot(along, across), dot(across, across));
        let (x, y) = (dot(along, away), dot(across, away));
        let whole = a * c - b * b;
        if whole <= 1e-18 * a * c {
            break;
        }
        at = [(c * x - b * y) / whole, (a * y - b * x) / whole];
        at = [0, 1].map(|k| (best.1[k] + at[k]).clamp(0., 1.));
        let found = math_core::norm(gap(at));
        if found >= best.0 {
            break;
        }
        best = (found, at);
    }
    best
}

/// The angle that remains between two patches along the smooth edges of the vertex.
/// Between two pieces of one plane there is none.
fn seams(
    mesh: &Mesh<'_>,
    patches: &[(Sector, Bezier)],
    level: &[bool],
    accuracy: &mut LimitAccuracy,
) {
    let net = mesh.net;
    let end = |[g, at]: Sector, i, j| {
        let (x, y) = turned(at, net.n, i, j);
        net.at(g, x, y)
    };
    for (k, (s, patch)) in patches.iter().enumerate() {
        let (centre, tip) = (end(*s, 0, 0), end(*s, 1, 0));
        if mesh.is_sharp(centre, tip) {
            continue;
        }
        let Some(next) = patches.iter().position(|(o, _)| end(*o, 0, 1) == tip) else {
            continue;
        };
        if level[k] && level[next] {
            continue;
        }
        let other = &patches[next].1;
        for a in 0..=PARTS {
            let t = a as f64 / PARTS as f64;
            if let (Some(x), Some(y)) = (facing(patch, t, 0.), facing(other, 0., t)) {
                accuracy.seam_degrees = accuracy.seam_degrees.max(degrees(x, y));
            }
        }
    }
}
