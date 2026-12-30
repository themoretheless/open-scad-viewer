//! Edges that go on smoothly, as one curve with a clock that runs evenly at their joints.
use super::*;

/// A use of an edge in the loop of a face.
#[derive(Clone, Copy, Debug)]
pub(super) struct Use {
    pub(super) face: usize,
    pub(super) wire: usize,
    pub(super) slot: usize,
}

pub(super) struct Link {
    pub(super) edge: usize,
    /// The edge runs along the chain.
    pub(super) forward: bool,
    /// On the left of the chain, seen from outside, and on the right.
    pub(super) uses: [Use; 2],
    /// Clock of the chain at the start, and how long the link lasts.
    pub(super) start: f64,
    pub(super) length: f64,
    /// Speeds of the share of the edge against the share of the clock at both ends.
    speeds: [f64; 2],
    /// What the direction lacks at both ends to the mean one of both links there.
    bends: [V3; 2],
}

/// So many knots of one edge are kept as they are.
const KEPT: usize = 12;

pub(super) struct Spine<'m> {
    pub(super) model: &'m Model,
    pub(super) links: Vec<Link>,
    pub(super) closed: bool,
    pub(super) total: f64,
}

/// A place of the spine.
pub(super) struct Place {
    pub(super) point: V3,
    pub(super) along: V3,
    /// Parameter of the edge.
    pub(super) t: f64,
}

/// Both uses of an edge, the one that runs along the chain first.
fn uses(model: &Model, edge: usize, forward: bool) -> Result<[Use; 2]> {
    let mut found: [Option<Use>; 2] = [None; 2];
    let mut count = 0;
    for (face, record) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&record.outer).chain(&record.holes) {
            for (slot, c) in model.loops[wire].coedges.iter().enumerate() {
                if c.edge == edge {
                    let along = (c.reversed ^ face_reversed(model, face)) != forward;
                    found[usize::from(!along)] = Some(Use { face, wire, slot });
                    count += 1;
                }
            }
        }
    }
    match (found, count) {
        ([Some(a), Some(b)], 2) => Ok([a, b]),
        _ => Err(refused("The edge does not join two faces")),
    }
}

impl<'m> Spine<'m> {
    /// The chain of all edges that go on smoothly from one.
    pub(super) fn new(model: &'m Model, edge: usize) -> Result<Self> {
        let mut chain = vec![(edge, true)];
        let mut closed = false;
        let ends = model.edges[edge].vertices;
        if ends[0] == ends[1] {
            let curve = &model.edges[edge].curve;
            let [a, b] = curve.domain();
            let (from, to) = (heading(curve, a)?, heading(curve, b)?);
            if dot(from, to) < 1. - SMOOTH * SMOOTH {
                return Err(refused("The edge has a corner where it closes"));
            }
            closed = true;
        }
        for front in [true, false] {
            while !closed {
                let (last, along) = if front {
                    chain[chain.len() - 1]
                } else {
                    chain[0]
                };
                let v = model.edges[last].vertices[usize::from(along == front)];
                let Some(e) = next(model, last, v)? else {
                    break;
                };
                if chain.iter().any(|x| x.0 == e) {
                    closed = true;
                    break;
                }
                let away = model.edges[e].vertices[0] == v;
                if front {
                    chain.push((e, away));
                } else {
                    chain.insert(0, (e, !away));
                }
            }
        }
        let mut links = Vec::new();
        let mut total = 0.;
        for (edge, forward) in chain {
            let curve = &model.edges[edge].curve;
            let [a, b] = curve.domain();
            let mut length = 0.;
            let mut last = piece_of(curve, a)?;
            for i in 1..=64 {
                let p = piece_of(curve, a + (b - a) * f64::from(i) / 64.)?;
                length += dist(last, p);
                last = p;
            }
            let speed = |t: f64| -> Result<f64> {
                let fast = norm(super::super::super::contacts::moving(curve, t)?.1) * (b - a);
                if fast * 2.5 < length {
                    return Err(refused("An edge almost stands still at its end"));
                }
                Ok(length / fast)
            };
            let speeds = if forward {
                [speed(a)?, speed(b)?]
            } else {
                [speed(b)?, speed(a)?]
            };
            links.push(Link {
                edge,
                forward,
                uses: uses(model, edge, forward)?,
                start: total,
                length,
                speeds,
                bends: [[0.; 3]; 2],
            });
            total += length;
        }
        let mut out = Self {
            model,
            links,
            closed,
            total,
        };
        out.even()?;
        Ok(out)
    }

    /// Edges that only go on smoothly within what counts as smooth share one direction at
    /// their joint. So every place off the spine has a clock.
    fn even(&mut self) -> Result<()> {
        let n = self.links.len();
        let heads = |l: &Link| -> Result<[V3; 2]> {
            let curve = &self.model.edges[l.edge].curve;
            let [a, b] = curve.domain();
            let ends = [heading(curve, a)?, heading(curve, b)?];
            Ok(if l.forward {
                ends
            } else {
                [scale(ends[1], -1.), scale(ends[0], -1.)]
            })
        };
        let all: Vec<[V3; 2]> = self.links.iter().map(heads).collect::<Result<_>>()?;
        for i in 0..if self.closed { n } else { n - 1 } {
            let j = (i + 1) % n;
            let half = scale(sub(all[j][0], all[i][1]), 0.5);
            self.links[i].bends[1] = half;
            self.links[j].bends[0] = scale(half, -1.);
        }
        Ok(())
    }

    /// The vertex before a link; after the last one with its number.
    pub(super) fn joint(&self, i: usize) -> usize {
        let (link, end) = if i < self.links.len() {
            (&self.links[i], 0)
        } else {
            (&self.links[i - 1], 1)
        };
        self.model.edges[link.edge].vertices[usize::from((end == 1) == link.forward)]
    }

    /// How much the spine bends at a joint.
    pub(super) fn bend(&self, i: usize) -> f64 {
        let link = &self.links[i % self.links.len()];
        2. * norm(link.bends[0])
    }

    /// Clock at a joint.
    pub(super) fn clock(&self, i: usize) -> f64 {
        self.links.get(i).map_or(self.total, |l| l.start)
    }

    fn wrapped(&self, s: f64) -> f64 {
        if self.closed && !(0. ..=self.total).contains(&s) {
            s.rem_euclid(self.total)
        } else {
            s
        }
    }

    /// Point and direction; past an open end the spine goes on straight.
    pub(super) fn at(&self, s: f64) -> Result<Place> {
        let s = self.wrapped(s);
        let inner = s.clamp(0., self.total);
        let link = (self.links.iter())
            .rposition(|l| l.start <= inner)
            .unwrap_or(0);
        let l = &self.links[link];
        let x = ((inner - l.start) / l.length).clamp(0., 1.);
        let [m, n] = l.speeds;
        // Of a cubic from 0 to 1.
        let y = x * (m + x * ((3. - 2. * m - n) + x * (m + n - 2.)));
        let curve = &self.model.edges[l.edge].curve;
        let [a, b] = curve.domain();
        let t = if x == 0. || x == 1. {
            if (x == 0.) == l.forward { a } else { b }
        } else if l.forward {
            a + (b - a) * y
        } else {
            b - (b - a) * y
        };
        let (mut point, mut along) = (piece_of(curve, t)?, heading(curve, t)?);
        if !l.forward {
            along = scale(along, -1.);
        }
        // Weights with no slope at both ends.
        let w = [(1. - x) * (1. - x) * (1. + 2. * x), x * x * (3. - 2. * x)];
        let turned = (0..2).fold(along, |m, k| add(m, scale(l.bends[k], w[k])));
        along = unit(turned).ok_or_else(|| refused("The edge has no direction"))?;
        if s != inner {
            point = add(point, scale(along, s - inner));
        }
        Ok(Place { point, along, t })
    }

    /// Clock where the plane across the spine passes through a point.
    pub(super) fn under(&self, p: V3, start: f64) -> Result<f64> {
        let mut s = start;
        // Over the middle of an arc every plane passes the point; the first place counts.
        let mut first = None;
        let mut last: Option<Uv> = None;
        for _ in 0..60 {
            let at = self.at(s)?;
            let by = dot(at.along, sub(p, at.point));
            if by.abs() <= 1e-14 * self.total {
                return Ok(s);
            }
            if by.abs() <= 0.5 * self.model.tolerance_mm {
                first.get_or_insert(s);
            }
            // The spine turns towards the point or away from it.
            let slope = last.map_or(-1., |[t, was]| (by - was) / (s - t));
            let slope = if slope.is_finite() {
                slope.clamp(-8., -0.2)
            } else {
                -1.
            };
            last = Some([s, by]);
            s -= (by / slope).clamp(-0.05 * self.total, 0.05 * self.total);
        }
        let at = self.at(s)?;
        if dot(at.along, sub(p, at.point)).abs() <= 1e-11 * self.total {
            return Ok(s);
        }
        first.ok_or_else(|| {
            refused("The edge bends too sharply for this size; choose a smaller one")
        })
    }

    /// Joints and knots of the edges between two clocks.
    pub(super) fn breaks(&self, [low, high]: Uv) -> Result<Vec<f64>> {
        let mut all = vec![low, high];
        let mut turn = |s: f64| {
            let turns: &[f64] = if self.closed { &[-1., 0., 1.] } else { &[0.] };
            for k in turns {
                let s = s + k * self.total;
                if low < s && s < high {
                    all.push(s);
                }
            }
        };
        turn(0.);
        turn(self.total);
        for l in &self.links {
            turn(l.start);
            let curve = &self.model.edges[l.edge].curve;
            let [a, b] = curve.domain();
            let mut inner: Vec<f64> = (curve.knots.iter().copied())
                .filter(|k| a < *k && *k < b)
                .collect();
            inner.dedup();
            // The new curves need not repeat every smooth knot of a long edge.
            if inner.len() > KEPT {
                inner.retain(|k| curve.knots.iter().filter(|x| *x == k).count() >= curve.degree);
            }
            for k in inner {
                let (mut from, mut to) = (0., l.length);
                for _ in 0..60 {
                    let middle = f64::midpoint(from, to);
                    if (self.at(l.start + middle)?.t < k) == l.forward {
                        from = middle;
                    } else {
                        to = middle;
                    }
                }
                turn(l.start + f64::midpoint(from, to));
            }
        }
        all.sort_by(f64::total_cmp);
        let close = 1e-6 * self.total;
        let mut out: Vec<f64> = vec![low];
        for s in all {
            if s - out[out.len() - 1] > close && high - s > close {
                out.push(s);
            }
        }
        out.push(high);
        Ok(out)
    }
}
