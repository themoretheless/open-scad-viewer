//! Outlines of curved faces: the places where a face turns away from the viewer. They are traced on the surface
//! itself, not on its display mesh. Straight ones and arcs are drawn exactly, the rest by cubic spans whose middle
//! was checked. An outline changes its visibility only where it crosses another drawn curve, so one ray per
//! piece between the crossings decides.
use super::{Result, RetainedFace, input, project};
use brep_core::{Model, face_domain::FaceDomain};
use nurbs_core::{curve::Curve, surface::Surface, trim_domain::Location};
use std::{cell::Cell, collections::BTreeMap};

type Flat = [f64; 2];
/// Largest distance of a drawn curve from the outline.
const FIT: f64 = 1e-3;
/// Largest sagitta of the traced polyline, used only to find crossings.
const SAGITTA: f64 = 0.01;
/// Part of the parameter range next to a boundary where the edge itself stands for the outline.
const MARGIN: f64 = 1e-4;
const MAX_SPOTS: usize = 40_000;
const MAX_PAIRS: usize = 40_000_000;

#[derive(Clone, Copy)]
struct Spot {
    uv: Flat,
    point: [f64; 3],
    /// Direction of the outline on the sheet.
    along: Flat,
}
struct Sheet<'a> {
    surface: &'a Surface,
    range: [Flat; 2],
}
/// A part of an outline without turns back on the sheet.
pub(super) struct Outline {
    spots: Vec<Spot>,
    face: usize,
}
pub(super) struct Tracer {
    faces: Vec<(Surface, FaceDomain)>,
    pub outlines: Vec<Outline>,
}

fn minus(a: Flat, b: Flat) -> Flat {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Flat, b: Flat) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn turn(a: Flat, b: Flat) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn length(a: Flat) -> f64 {
    a[0].hypot(a[1])
}
fn mix(a: Flat, b: Flat, t: f64) -> Flat {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn flat(p: [f64; 3]) -> Flat {
    [p[0], p[1]]
}

impl Sheet<'_> {
    fn clamp(&self, uv: Flat) -> Flat {
        std::array::from_fn(|k| uv[k].clamp(self.range[k][0], self.range[k][1]))
    }
    /// Derivatives on the sheet.
    fn slopes(&self, uv: Flat) -> Option<([f64; 3], Flat, Flat)> {
        let at = self.surface.evaluate_validated(uv[0], uv[1]).ok()?;
        let (u, v) = at.first_derivatives()?;
        Some((at.point, flat(u), flat(v)))
    }
    /// Zero where the surface is seen edge-on; its sign tells the side.
    fn facing(&self, uv: Flat) -> f64 {
        self.slopes(uv).map_or(0., |(_, u, v)| turn(u, v))
    }
    fn cut(&self, a: Flat, b: Flat) -> Flat {
        let start = self.facing(a) > 0.;
        let (mut low, mut high) = (0., 1.);
        for _ in 0..60 {
            let middle = (low + high) * 0.5;
            if (self.facing(mix(a, b, middle)) > 0.) == start { low = middle } else { high = middle }
        }
        mix(a, b, (low + high) * 0.5)
    }
    fn spot(&self, uv: Flat) -> Option<Spot> {
        let (point, u, v) = self.slopes(uv)?;
        let along = if length(u) >= length(v) { u } else { v };
        let size = length(along);
        (size > 1e-12).then(|| Spot { uv, point, along: along.map(|x| x / size) })
    }
    /// The outline near the middle of a traced step.
    fn between(&self, a: Flat, b: Flat, t: f64) -> Option<Spot> {
        let middle = mix(a, b, t);
        let step = minus(b, a);
        let side = [-step[1], step[0]];
        let mut reach = 1. / 256.;
        while reach <= 1. {
            let [low, high] = [-reach, reach].map(|s| self.clamp([middle[0] + side[0] * s, middle[1] + side[1] * s]));
            if (self.facing(low) > 0.) != (self.facing(high) > 0.) {
                return self.spot(self.cut(low, high));
            }
            reach *= 4.;
        }
        None
    }
    /// Unit direction on the sheet that leaves the surface.
    fn outward(&self, at: &Spot) -> Flat {
        let normal = [-at.along[1], at.along[0]];
        let Some((_, u, v)) = self.slopes(at.uv) else { return normal };
        let way = [dot(v, at.along), -dot(u, at.along)];
        let size = (way[0] / (self.range[0][1] - self.range[0][0])).hypot(way[1] / (self.range[1][1] - self.range[1][0]));
        let bend: f64 = [-5e-3, 5e-3]
            .iter()
            .filter_map(|h| {
                let uv = self.clamp([at.uv[0] + way[0] * h / size, at.uv[1] + way[1] * h / size]);
                let point = self.surface.evaluate_validated(uv[0], uv[1]).ok()?.point;
                Some(dot(minus(flat(point), flat(at.point)), normal))
            })
            .sum();
        if bend > 0. { normal.map(|x| -x) } else { normal }
    }
    /// Places of the grid: every knot span in parts, away from the knots themselves, where symmetric shapes
    /// have their outlines.
    fn places(knots: &[f64], [low, high]: Flat) -> Vec<f64> {
        let spans: Vec<_> = knots.windows(2).filter(|k| k[0] < k[1] && k[0] >= low && k[1] <= high).collect();
        let parts = (128 / spans.len().max(1)).clamp(2, 12);
        let inset = (high - low) * 1e-7;
        let mut places = vec![low + inset];
        for span in spans {
            places.extend((0..parts).map(|i| span[0] + (span[1] - span[0]) * (i as f64 + 0.4137) / parts as f64));
        }
        places.push(high - inset);
        places
    }
    /// Polylines in the parameters where the surface is seen edge-on.
    fn trace(&self) -> Vec<Vec<Flat>> {
        let places = [Self::places(&self.surface.knots_u, self.range[0]), Self::places(&self.surface.knots_v, self.range[1])];
        let [columns, rows] = [places[0].len(), places[1].len()];
        let node = |i: usize, j: usize| [places[0][i], places[1][j]];
        let values: Vec<f64> = (0..columns * rows).map(|n| self.facing(node(n / rows, n % rows))).collect();
        let largest = values.iter().fold(0f64, |m, v| m.max(v.abs()));
        // Noise of a face seen edge-on as a whole has signs, too.
        let noise = largest.max(self.scale() * 1e-3) * 1e-9;
        if values.iter().filter(|v| v.abs() <= noise).count() * 2 > values.len() {
            return vec![];
        }
        let positive = |i: usize, j: usize| values[i * rows + j] > 0.;
        // A grid edge starts at a node and runs along u (0) or v (1).
        let mut links: BTreeMap<[usize; 3], Vec<[usize; 3]>> = BTreeMap::new();
        for i in 0..columns - 1 {
            for j in 0..rows - 1 {
                let corners = [positive(i, j), positive(i + 1, j), positive(i + 1, j + 1), positive(i, j + 1)];
                let sides = [[i, j, 0], [i + 1, j, 1], [i, j + 1, 0], [i, j, 1]];
                let cut: Vec<usize> = (0..4).filter(|&k| corners[k] != corners[(k + 1) % 4]).collect();
                let pairs: &[[usize; 2]] = match cut.len() {
                    2 => &[[cut[0], cut[1]]],
                    4 => {
                        let center = self.facing(mix(node(i, j), node(i + 1, j + 1), 0.5)) > 0.;
                        if center == corners[0] { &[[0, 1], [2, 3]] } else { &[[3, 0], [1, 2]] }
                    }
                    _ => &[],
                };
                for [a, b] in pairs {
                    links.entry(sides[*a]).or_default().push(sides[*b]);
                    links.entry(sides[*b]).or_default().push(sides[*a]);
                }
            }
        }
        let point = |[i, j, way]: [usize; 3]| self.cut(node(i, j), if way == 0 { node(i + 1, j) } else { node(i, j + 1) });
        let mut chains = vec![];
        // Open lines first: what is left afterwards is closed.
        for ends in [1, 2] {
            let starts: Vec<_> = links.iter().filter(|(_, to)| to.len() == ends).map(|(key, _)| *key).collect();
            for start in starts {
                let mut chain = vec![start];
                let mut at = start;
                while let Some(next) = links.get_mut(&at).and_then(Vec::pop) {
                    if let Some(back) = links.get_mut(&next)
                        && let Some(own) = back.iter().position(|key| *key == at)
                    {
                        back.swap_remove(own);
                    }
                    chain.push(next);
                    at = next;
                }
                if chain.len() > 1 {
                    chains.push(chain.into_iter().map(point).collect());
                }
            }
        }
        chains
    }
    fn scale(&self) -> f64 {
        let spread = |k: usize| {
            let values = || self.surface.control_points.iter().flatten().map(|p| p[k]);
            values().fold(f64::MIN, f64::max) - values().fold(f64::MAX, f64::min)
        };
        let area = (self.range[0][1] - self.range[0][0]) * (self.range[1][1] - self.range[1][0]);
        (spread(0) + spread(1) + spread(2)).powi(2) / area
    }
}

fn inside(domain: &FaceDomain, range: &[Flat; 2], uv: Flat, margin: f64) -> Result<bool> {
    let cell = std::array::from_fn(|k| {
        let slack = (range[k][1] - range[k][0]) * margin;
        [(uv[k] - slack).max(range[k][0]), (uv[k] + slack).min(range[k][1])]
    });
    if margin > 0. && (0..2).any(|k| cell[k][0] <= range[k][0] || cell[k][1] >= range[k][1]) {
        return Ok(false);
    }
    Ok(domain.classify(cell, 4096)?.location == Location::Inside)
}

impl Tracer {
    pub(super) fn new() -> Self {
        Self { faces: vec![], outlines: vec![] }
    }
    fn sheet(&self, face: usize) -> Sheet<'_> {
        sheet(&self.faces[face].0)
    }
    /// Adds the outlines of a body. `skipped` are the edges of modeled turns, whose faces have no outline of their own.
    pub(super) fn add(&mut self, model: &Model, view: &str, skipped: &[bool]) -> Result<()> {
        let mut total: usize = self.outlines.iter().map(|o| o.spots.len()).sum();
        for (index, face) in model.faces.iter().enumerate() {
            let source = &face.surface;
            let coedges = |wire: &usize| model.loops[*wire].coedges.iter();
            if source.degree_u == 1 && source.degree_v == 1 && source.control_points.len() == 2 && source.control_points[0].len() == 2
                || coedges(&face.outer).any(|c| skipped[c.edge])
            {
                continue;
            }
            let mut surface = source.clone();
            for p in surface.control_points.iter_mut().flatten() {
                *p = project(p, view).to_vec();
            }
            surface.validate()?;
            let on = sheet(&surface);
            let chains = on.trace();
            if chains.is_empty() {
                continue;
            }
            let domain = FaceDomain::new(model, index, 1e-9)?;
            let mut found = vec![];
            for chain in chains {
                for part in on.trimmed(&domain, chain)? {
                    found.extend(on.dense(&part));
                }
            }
            total += found.iter().map(Vec::len).sum::<usize>();
            if total > MAX_SPOTS {
                return Err(input("Drawing outline budget exceeded"));
            }
            let own = self.faces.len();
            self.faces.push((surface, domain));
            self.outlines.extend(found.into_iter().map(|spots| Outline { spots, face: own }));
        }
        Ok(())
    }
    /// Projected curves of every outline with their visibility, and whether all of them are exact.
    pub(super) fn draw(&self, lines: &Lines, hits: impl Fn([f64; 3], Flat) -> Result<bool>, show: bool) -> Result<(Vec<(Curve, bool)>, bool)> {
        let (mut drawn, mut exact) = (vec![], true);
        for (index, outline) in self.outlines.iter().enumerate() {
            let on = self.sheet(outline.face);
            let at = |t: f64| on.at(&outline.spots, t);
            let points: Vec<Flat> = outline.spots.iter().map(|s| flat(s.point)).collect();
            let states = if show {
                vec![(0., (points.len() - 1) as f64, false)]
            } else {
                let hidden = |t: f64| {
                    let spot = at(t);
                    let (aside, out) = (lines.aside, on.outward(&spot));
                    hits([spot.point[0] + out[0] * aside, spot.point[1] + out[1] * aside, spot.point[2]], spot.along)
                };
                lines.states(index, &points, |t| Ok(flat(at(t).point)), hidden)?
            };
            for (from, to, hidden) in states {
                let mut spots = vec![at(from)];
                spots.extend(outline.spots.iter().enumerate().filter(|(i, _)| (*i as f64) > from + 1e-9 && (*i as f64) < to - 1e-9).map(|(_, s)| *s));
                spots.push(at(to));
                let (curves, precise) = on.fit(&spots)?;
                exact &= precise;
                drawn.extend(curves.into_iter().map(|c| (c, hidden)));
            }
        }
        Ok((drawn, exact))
    }
}

/// Which segments pass near a place: the sheet in square-ish cells, each with the segments whose box meets it.
struct Grid {
    low: Flat,
    size: Flat,
    side: usize,
    cells: Vec<Vec<usize>>,
}
impl Grid {
    fn new<'a>(lines: impl Iterator<Item = &'a [Flat; 2]> + Clone) -> Self {
        let side = (lines.clone().count() as f64).sqrt().ceil().clamp(1., 128.) as usize;
        let ends = || lines.clone().flatten();
        let low: Flat = std::array::from_fn(|k| ends().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let high: Flat = std::array::from_fn(|k| ends().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        let size = std::array::from_fn(|k| ((high[k] - low[k]) / side as f64).max(SAGITTA));
        let mut grid = Self { low, size, side, cells: vec![vec![]; side * side] };
        for (index, line) in lines.enumerate() {
            for cell in grid.under(line) {
                grid.cells[cell].push(index);
            }
        }
        grid
    }
    /// Cells under the box of a segment, widened by the distance at which lines still touch.
    fn under(&self, line: &[Flat; 2]) -> Vec<usize> {
        let [columns, rows] = std::array::from_fn(|k| {
            let cell = |x: f64| ((x - self.low[k]) / self.size[k]).clamp(0., (self.side - 1) as f64) as usize;
            cell(line[0][k].min(line[1][k]) - SAGITTA)..=cell(line[0][k].max(line[1][k]) + SAGITTA)
        });
        columns.flat_map(|i| rows.clone().map(move |j| i * self.side + j)).collect()
    }
    fn near(&self, line: &[Flat; 2]) -> Vec<usize> {
        let mut found: Vec<usize> = self.under(line).into_iter().flat_map(|cell| self.cells[cell].iter().copied()).collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// Everything drawn, as polylines: the places where visibility may change.
pub(super) struct Lines {
    /// Owner, segment and which of its ends are ends of the curve.
    segments: Vec<(usize, [Flat; 2], [bool; 2])>,
    grid: Grid,
    /// Curves follow the outlines in the numbering of owners.
    first: usize,
    /// How far beside an outline its visibility is asked.
    aside: f64,
    pairs: Cell<usize>,
}
impl Lines {
    /// `all` says that the visibility of the curves themselves will be asked, too.
    pub(super) fn new(tracer: &Tracer, curves: &[Curve], aside: f64, all: bool) -> Result<Self> {
        let mut segments = vec![];
        let mut add = |owner: usize, points: &[Flat]| {
            let last = points.len() - 2;
            segments.extend(points.windows(2).enumerate().map(|(i, s)| (owner, [s[0], s[1]], [i == 0, i == last])));
        };
        for (index, outline) in tracer.outlines.iter().enumerate() {
            add(index, &outline.spots.iter().map(|s| flat(s.point)).collect::<Vec<_>>());
        }
        let first = tracer.outlines.len();
        for (index, curve) in curves.iter().enumerate() {
            add(first + index, &polyline(curve)?);
        }
        // Refused before the work and not in the middle of it.
        let grid = Grid::new(segments.iter().map(|(_, line, _)| line));
        if all && grid.cells.iter().map(|cell| cell.len().pow(2)).sum::<usize>() > MAX_PAIRS {
            return Err(input("Drawing outline budget exceeded"));
        }
        Ok(Self { segments, grid, first, aside, pairs: Cell::new(0) })
    }
    /// Parts of a drawn curve and whether something hides them. `index` is its place among the curves.
    pub(super) fn split(&self, index: usize, curve: &Curve, hits: impl Fn([f64; 3], Flat) -> Result<bool>) -> Result<Vec<(f64, f64, bool)>> {
        let [start, end] = curve.domain();
        // Seen end-on it is as visible as its nearer end.
        if super::thread_marks::reach(curve) <= 1e-9 {
            let near = curve.control_points.iter().max_by(|a, b| a[2].total_cmp(&b[2])).map_or([0.; 3], |p| [p[0], p[1], p[2]]);
            return Ok(vec![(start, end, hits(near, [1., 0.])?)]);
        }
        let points = polyline(curve)?;
        let last = (points.len() - 1) as f64;
        let parameter = |t: f64| if t >= last { end } else { start + (end - start) * t / last };
        let place = |t: f64| -> Result<[f64; 3]> {
            let p = curve.evaluate(parameter(t))?.point;
            Ok([p[0], p[1], p[2]])
        };
        let hidden = |t: f64| {
            let step = (t as usize).min(points.len() - 2);
            let way = minus(points[step + 1], points[step]);
            let size = length(way);
            hits(place(t)?, if size > 0. { way.map(|x| x / size) } else { [1., 0.] })
        };
        let states = self.states(self.first + index, &points, |t| Ok(flat(place(t)?)), hidden)?;
        Ok(states.into_iter().map(|(a, b, state)| (parameter(a), parameter(b), state)).collect())
    }
    fn states(&self, owner: usize, points: &[Flat], at: impl Fn(f64) -> Result<Flat>, hidden: impl Fn(f64) -> Result<bool>) -> Result<Vec<(f64, f64, bool)>> {
        let last = (points.len() - 1) as f64;
        let mut found = self.crossings(owner, points)?;
        found.push(last);
        found.sort_unstable_by(f64::total_cmp);
        // Crossings of one place stand for one.
        let mut cuts = vec![0.];
        let mut places = vec![at(0.)?];
        for t in found {
            let place = at(t)?;
            let apart = length(minus(place, places[places.len() - 1])) >= 2. * SAGITTA || t - cuts[cuts.len() - 1] >= 1.;
            if apart {
                cuts.push(t);
                places.push(place);
            } else if t == last && cuts.len() > 1 {
                cuts.pop();
                cuts.push(last);
            }
        }
        if cuts[cuts.len() - 1] < last {
            cuts.push(last);
        }
        let mut states: Vec<(f64, f64, bool)> = vec![];
        for pair in cuts.windows(2) {
            let state = hidden((pair[0] + pair[1]) / 2.)?;
            match states.last_mut() {
                Some((_, end, before)) if *before == state => *end = pair[1],
                _ => states.push((pair[0], pair[1], state)),
            }
        }
        // The polylines put a crossing only near its place.
        for i in 1..states.len() {
            let edge = states[i].0;
            let near = |other: f64| edge + (other - edge).clamp(-0.5, 0.5);
            let (mut low, mut high) = (near((states[i - 1].0 + edge) / 2.), near((states[i].1 + edge) / 2.));
            let state = states[i].2;
            if hidden(low)? == state || hidden(high)? != state {
                continue;
            }
            for _ in 0..24 {
                let middle = (low + high) / 2.;
                if hidden(middle)? == state { high = middle } else { low = middle }
            }
            states[i - 1].1 = high;
            states[i].0 = high;
        }
        Ok(states)
    }
    /// Places where the polyline meets the other lines.
    fn crossings(&self, owner: usize, points: &[Flat]) -> Result<Vec<f64>> {
        let mut found = vec![];
        for (i, step) in points.windows(2).enumerate() {
            let [a, b] = [step[0], step[1]];
            let way = minus(b, a);
            let size = length(way);
            if size == 0. {
                continue;
            }
            let far = |k: usize, [c, d]: &[Flat; 2]| c[k].max(d[k]) < a[k].min(b[k]) - SAGITTA || c[k].min(d[k]) > a[k].max(b[k]) + SAGITTA;
            let near = self.grid.near(&[a, b]);
            self.pairs.set(self.pairs.get() + near.len());
            if self.pairs.get() > MAX_PAIRS {
                return Err(input("Drawing outline budget exceeded"));
            }
            for (_, line, ends) in near.iter().map(|i| &self.segments[*i]).filter(|(own, line, _)| *own != owner && !far(0, line) && !far(1, line)) {
                let other = minus(line[1], line[0]);
                let base = turn(way, other);
                // A curve that ends near this one may touch it.
                for (end, _) in line.iter().zip(ends).filter(|(_, ends)| **ends) {
                    let from = minus(*end, a);
                    let part = dot(from, way) / (size * size);
                    if turn(way, from).abs() <= SAGITTA * size && (-0.01..=1.01).contains(&part) {
                        found.push(i as f64 + part.clamp(0., 1.));
                    }
                }
                if base.abs() > 1e-12 * size * length(other) {
                    let from = minus(line[0], a);
                    let (t, s) = (turn(from, other) / base, turn(from, way) / base);
                    if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&s) {
                        found.push(i as f64 + t);
                    }
                }
            }
        }
        Ok(found)
    }
}

fn sheet(surface: &Surface) -> Sheet<'_> {
    let s = surface;
    let range = [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ];
    Sheet { surface, range }
}

impl Sheet<'_> {
    fn at(&self, spots: &[Spot], t: f64) -> Spot {
        let index = (t.max(0.) as usize).min(spots.len() - 2);
        let part = t - index as f64;
        let [a, b] = [spots[index], spots[index + 1]];
        if part <= 0. {
            return a;
        }
        if part >= 1. {
            return b;
        }
        self.between(a.uv, b.uv, part).unwrap_or(Spot {
            uv: mix(a.uv, b.uv, part),
            point: std::array::from_fn(|k| a.point[k] + (b.point[k] - a.point[k]) * part),
            along: a.along,
        })
    }
    /// Parts of a chain inside the face, without those that run along its boundary.
    fn trimmed(&self, domain: &FaceDomain, chain: Vec<Flat>) -> Result<Vec<Vec<Flat>>> {
        let mut chain = chain;
        // The grid stops just before the ends of the range.
        for at in [0, chain.len() - 1] {
            for k in 0..2 {
                let [low, high] = self.range[k];
                let slack = (high - low) * 2e-7;
                if chain[at][k] - low < slack { chain[at][k] = low } else if high - chain[at][k] < slack { chain[at][k] = high }
            }
        }
        // Places between the traced ones, on the outline itself.
        let on = &|a: Flat, b: Flat, t: f64| self.between(a, b, t).map_or_else(|| mix(a, b, t), |spot| spot.uv);
        let holds = |uv: Flat| inside(domain, &self.range, uv, 0.);
        let mut parts: Vec<Vec<Flat>> = vec![];
        let mut open: Option<Vec<Flat>> = None;
        let refined: Vec<Flat> = chain.windows(2).flat_map(|s| (0..4).map(move |i| if i == 0 { s[0] } else { on(s[0], s[1], f64::from(i) / 4.) })).chain(chain.last().copied()).collect();
        // A middle place decides for each step, so that the ends may lie on the boundary.
        let states = refined.windows(2).map(|s| holds(mix(s[0], s[1], 0.5))).collect::<Result<Vec<_>>>()?;
        for (i, step) in refined.windows(2).enumerate() {
            let was = i > 0 && states[i - 1];
            if states[i] != was {
                // Between the middles of the two steps.
                let (mut out, mut own) = if i == 0 { (step[0], step[0]) } else { (on(refined[i - 1], step[0], 0.5), on(step[0], step[1], 0.5)) };
                if was {
                    std::mem::swap(&mut out, &mut own);
                }
                for _ in 0..if i == 0 { 0 } else { 40 } {
                    let middle = on(out, own, 0.5);
                    if holds(middle)? { own = middle } else { out = middle }
                }
                if was {
                    if let Some(mut part) = open.take() {
                        part.push(own);
                        parts.push(part);
                    }
                } else {
                    open = Some(vec![own]);
                }
            } else if states[i] && i % 4 == 0 && let Some(part) = &mut open {
                part.push(step[0]);
            }
        }
        if let Some(mut part) = open {
            part.extend(refined.last().copied());
            parts.push(part);
        }
        let mut kept = vec![];
        for part in parts {
            let middle = part.windows(2).map(|s| inside(domain, &self.range, mix(s[0], s[1], 0.5), MARGIN)).collect::<Result<Vec<_>>>()?;
            if middle.contains(&true) {
                kept.push(part);
            }
        }
        Ok(kept)
    }
    /// Spots close enough for the crossings, in parts that do not turn back on the sheet.
    fn dense(&self, chain: &[Flat]) -> Vec<Vec<Spot>> {
        let mut spots: Vec<Spot> = vec![];
        let ends = chain.iter().enumerate().filter_map(|(i, uv)| {
            // An end may lie at a pole, where the surface has no directions.
            self.spot(*uv).or_else(|| {
                let next = if i == 0 { *chain.get(1)? } else { chain[i - 1] };
                let point = self.surface.evaluate_validated(uv[0], uv[1]).ok()?.point;
                Some(Spot { uv: *uv, point, ..self.spot(mix(*uv, next, 1e-4))? })
            })
        });
        for spot in ends {
            if let Some(last) = spots.last().copied() {
                self.refine(&last, &spot, 0, &mut spots);
            }
            spots.push(spot);
        }
        let mut parts: Vec<Vec<Spot>> = vec![];
        for mut spot in spots {
            let Some(part) = parts.last_mut() else {
                parts.push(vec![spot]);
                continue;
            };
            let last = part[part.len() - 1];
            let step = minus(flat(spot.point), flat(last.point));
            if length(step) < 1e-9 {
                continue;
            }
            if dot(spot.along, step) < 0. {
                spot.along = spot.along.map(|x| -x);
            }
            if part.len() == 1 {
                if dot(last.along, step) < 0. {
                    part[0].along = last.along.map(|x| -x);
                }
            } else if dot(minus(flat(last.point), flat(part[part.len() - 2].point)), step) < 0. {
                let along = if dot(last.along, step) < 0. { last.along.map(|x| -x) } else { last.along };
                parts.push(vec![Spot { along, ..last }, spot]);
                continue;
            }
            part.push(spot);
        }
        parts.retain(|part| part.len() > 1);
        parts
    }
    fn refine(&self, a: &Spot, b: &Spot, depth: usize, spots: &mut Vec<Spot>) {
        let chord = minus(flat(b.point), flat(a.point));
        if depth >= 7 || length(chord) < SAGITTA {
            return;
        }
        let Some(middle) = self.between(a.uv, b.uv, 0.5) else { return };
        let from = minus(flat(middle.point), flat(a.point));
        let part = dot(from, chord) / dot(chord, chord);
        if (0.1..0.9).contains(&part) && turn(chord, from).abs() <= SAGITTA * 0.5 * length(chord) {
            return;
        }
        self.refine(a, &middle, depth + 1, spots);
        spots.push(middle);
        self.refine(&middle, b, depth + 1, spots);
    }
    /// One line, arcs of one circle or checked cubic spans.
    fn fit(&self, spots: &[Spot]) -> Result<(Vec<Curve>, bool)> {
        let points: Vec<Flat> = spots.iter().map(|s| flat(s.point)).collect();
        let [first, last] = [points[0], points[points.len() - 1]];
        let chord = minus(last, first);
        let size = length(chord);
        if size <= 1e-6 && points.iter().all(|p| length(minus(*p, first)) <= 1e-6) {
            return Ok((vec![], true));
        }
        if points.iter().all(|p| turn(chord, minus(*p, first)).abs() <= 1e-7 * size.max(1.) * size) {
            return Ok((vec![Curve::from_polyline(vec![lift(first), lift(last)])?], true));
        }
        if let Some(arcs) = arcs(&points) {
            return Ok((arcs, true));
        }
        let mut curves = vec![];
        self.spans(spots, &mut curves)?;
        Ok((curves, false))
    }
    /// The longest cubics that pass every spot closely enough.
    fn spans(&self, spots: &[Spot], curves: &mut Vec<Curve>) -> Result<()> {
        let [a, b] = [&spots[0], &spots[spots.len() - 1]];
        let turns: f64 = spots.windows(2).map(|s| turn(s[0].along, s[1].along).atan2(dot(s[0].along, s[1].along)).abs()).sum();
        if spots.len() == 2 {
            return self.span(a, b, 0, curves);
        }
        if turns < 1.2 {
            let control = hermite(a, b);
            if spots[1..spots.len() - 1].iter().all(|spot| offset(&control, spot) <= FIT) {
                curves.push(cubic(control));
                return Ok(());
            }
        }
        let middle = spots.len() / 2;
        self.spans(&spots[..=middle], curves)?;
        self.spans(&spots[middle..], curves)
    }
    fn span(&self, a: &Spot, b: &Spot, depth: usize, curves: &mut Vec<Curve>) -> Result<()> {
        let [start, end] = [flat(a.point), flat(b.point)];
        let chord = minus(end, start);
        let middle = self.between(a.uv, b.uv, 0.5).filter(|_| length(chord) > FIT && depth < 8);
        let Some(mut middle) = middle else {
            curves.push(Curve::from_polyline(vec![lift(start), lift(end)])?);
            return Ok(());
        };
        if dot(middle.along, chord) < 0. {
            middle.along = middle.along.map(|x| -x);
        }
        let control = hermite(a, b);
        if offset(&control, &middle) <= FIT {
            curves.push(cubic(control));
            return Ok(());
        }
        self.span(a, &middle, depth + 1, curves)?;
        self.span(&middle, b, depth + 1, curves)
    }
}

/// Control points that follow a circular arc when both tangents belong to one.
fn hermite(a: &Spot, b: &Spot) -> [Flat; 4] {
    let [start, end] = [flat(a.point), flat(b.point)];
    let bend = turn(a.along, b.along).atan2(dot(a.along, b.along));
    let handle = length(minus(end, start)) / (3. * (bend / 4.).cos().powi(2));
    [
        start,
        std::array::from_fn(|k| start[k] + a.along[k] * handle),
        std::array::from_fn(|k| end[k] - b.along[k] * handle),
        end,
    ]
}
fn cubic(control: [Flat; 4]) -> Curve {
    Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: control.map(lift).to_vec(),
        weights: vec![1.; 4],
        periodic: false,
    }
}
/// Distance between a spot and the cubic, across the outline.
fn offset(control: &[Flat; 4], spot: &Spot) -> f64 {
    let at = |t: f64| -> Flat {
        let s = 1. - t;
        let weights = [s * s * s, 3. * s * s * t, 3. * s * t * t, t * t * t];
        std::array::from_fn(|k| (0..4).map(|i| weights[i] * control[i][k]).sum())
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..40 {
        let t = (low + high) / 2.;
        if dot(minus(at(t), flat(spot.point)), spot.along) < 0. { low = t } else { high = t }
    }
    length(minus(at(low), flat(spot.point)))
}

fn lift(p: Flat) -> Vec<f64> {
    vec![p[0], p[1], 0.]
}

/// Rational arcs if every point lies on one circle.
fn arcs(points: &[Flat]) -> Option<Vec<Curve>> {
    let count = points.len();
    if count < 4 {
        return None;
    }
    let [a, b, c] = [points[0], points[count / 3], points[count * 2 / 3]];
    let [p, q] = [minus(b, a), minus(c, a)];
    let base = 2. * turn(p, q);
    if base.abs() <= 1e-9 * dot(p, p).max(dot(q, q)) {
        return None;
    }
    let [pp, qq] = [dot(p, p), dot(q, q)];
    let center = [a[0] + (q[1] * pp - p[1] * qq) / base, a[1] + (p[0] * qq - q[0] * pp) / base];
    let radius = length(minus(a, center));
    if points.iter().any(|p| (length(minus(*p, center)) - radius).abs() > 1e-7 * radius.max(1.)) {
        return None;
    }
    let steps = points.windows(2).map(|s| {
        let [p, q] = [minus(s[0], center), minus(s[1], center)];
        turn(p, q).atan2(dot(p, q))
    });
    let sweep: f64 = steps.sum();
    let from = minus(a, center);
    let from = from[1].atan2(from[0]);
    let parts = (sweep.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.);
    let step = sweep / parts;
    let at = |angle: f64, r: f64| lift([center[0] + r * angle.cos(), center[1] + r * angle.sin()]);
    let half = (step / 2.).cos();
    Some(
        (0..parts as usize)
            .map(|i| {
                let start = from + step * i as f64;
                Curve {
                    degree: 2,
                    knots: vec![0., 0., 0., 1., 1., 1.],
                    control_points: vec![at(start, radius), at(start + step / 2., radius / half), at(start + step, radius)],
                    weights: vec![1., half, 1.],
                    periodic: false,
                }
            })
            .collect(),
    )
}

fn polyline(curve: &Curve) -> Result<Vec<Flat>> {
    let steps = if curve.degree == 1 && curve.control_points.len() == 2 {
        1
    } else {
        ((super::thread_marks::reach(curve) / SAGITTA).sqrt() * 0.7).ceil().clamp(8., 128.) as usize
    };
    let [a, b] = curve.domain();
    (0..=steps)
        .map(|i| {
            let p = curve.evaluate(if i == steps { b } else { a + (b - a) * i as f64 / steps as f64 })?.point;
            Ok([p[0], p[1]])
        })
        .collect()
}

/// A face, or one boundary edge, with the box of its hull: most of them are far from a place or behind it.
pub(super) struct Shade {
    face: RetainedFace,
    low: Flat,
    high: Flat,
    /// The nearest it comes to the viewer.
    top: f64,
}
impl Shade {
    pub(super) fn all(faces: Vec<RetainedFace>) -> Vec<Self> {
        let single = faces.into_iter().flat_map(|face| match face {
            RetainedFace::Boundary(edges) => edges.into_iter().map(|edge| RetainedFace::Boundary(vec![edge])).collect(),
            face => vec![face],
        });
        single
            .map(|face| {
                let hull: Vec<[f64; 3]> = match &face {
                    RetainedFace::Boundary(edges) => edges.iter().flat_map(|e| &e.control_points).map(|p| [p[0], p[1], p[2]]).collect(),
                    RetainedFace::Curved { surface, .. } => surface.control_points.iter().flatten().map(|p| [p[0], p[1], p[2]]).collect(),
                    RetainedFace::Planar(face) => face.corners().to_vec(),
                };
                let edge = |k: usize, start: f64, pick: fn(f64, f64) -> f64| hull.iter().map(|p| p[k]).fold(start, pick);
                Self {
                    low: [0, 1].map(|k| edge(k, f64::INFINITY, f64::min)),
                    high: [0, 1].map(|k| edge(k, f64::NEG_INFINITY, f64::max)),
                    top: edge(2, f64::NEG_INFINITY, f64::max),
                    face,
                }
            })
            .collect()
    }
    fn may_cover(&self, at: [f64; 3], tolerance: f64) -> bool {
        self.top > at[2] + tolerance && (0..2).all(|k| self.low[k] - 1e-6 <= at[k] && at[k] <= self.high[k] + 1e-6)
    }
}

/// Whether something stands before a place.
pub(super) fn covered(at: [f64; 3], along: Flat, triangles: &[[[f64; 3]; 3]], faces: &[Shade], tolerance: f64, work: &mut usize) -> Result<bool> {
    for t in triangles {
        let sides: [f64; 3] = std::array::from_fn(|k| turn(minus(flat(t[(k + 1) % 3]), flat(t[k])), minus(flat(at), flat(t[k]))));
        let area = sides.iter().sum::<f64>();
        if area.abs() > 1e-16 && sides.iter().all(|s| s * area > 0.) {
            let depth: f64 = (0..3).map(|k| t[k][2] * sides[(k + 1) % 3] / area).sum();
            if depth > at[2] + tolerance {
                return Ok(true);
            }
        }
    }
    let end = [at[0] + along[0] * 1e-6, at[1] + along[1] * 1e-6, at[2]];
    let mark = Curve::from_polyline(vec![at.to_vec(), end.to_vec()])?;
    // Lines right above one another differ by the closeness of their curves, so a flat face hides only what is
    // inside it by more than the band.
    let square = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[x, y]| vec![at[0] + x * tolerance, at[1] + y * tolerance, at[2]]);
    let square = Curve::from_polyline(square.to_vec())?;
    *work += faces.len() / 64;
    for Shade { face, .. } in faces.iter().filter(|shade| shade.may_cover(at, tolerance)) {
        let mark = if matches!(face, RetainedFace::Planar(_)) { &square } else { &mark };
        if face.state(mark, tolerance, work)? == 1 {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    #[test]
    fn the_grid_misses_no_segment_whose_box_is_near() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 40) as f64 / (1u64 << 24) as f64
        };
        let mut lines: Vec<[Flat; 2]> = (0..400)
            .map(|i| {
                let a = [next() * 50., next() * 3.];
                let reach = if i % 20 == 0 { 50. } else { 1. };
                [a, [a[0] + (next() - 0.5) * reach, a[1] + (next() - 0.5) * reach]]
            })
            .collect();
        lines.push([[10., 1.], [10., 1.]]);
        let grid = Grid::new(lines.iter());
        for a in &lines {
            let near = grid.near(a);
            for (i, b) in lines.iter().enumerate() {
                let apart = (0..2).any(|k| b[0][k].max(b[1][k]) < a[0][k].min(a[1][k]) - SAGITTA || b[0][k].min(b[1][k]) > a[0][k].max(a[1][k]) + SAGITTA);
                assert!(apart || near.contains(&i));
            }
        }
    }
}
