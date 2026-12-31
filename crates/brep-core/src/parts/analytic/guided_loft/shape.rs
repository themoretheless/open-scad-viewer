//! The shape between the sections. Every section has a frame of its own that
//! goes smoothly from one to the next, and in it a smooth curve goes through
//! the places of all sections that belong together. Every section between is
//! then moved so that it meets the guides: shifted for one, also turned and
//! scaled for two, also stretched for more. What is left is spread between
//! neighbouring guides.
use super::ease::{Cardinals, Ease, step};
use super::facing::Facing;
use super::frame::{self, Matrix, Turn, UNIT, apply, mean};
use super::matching::{Anchor, Guided};
use super::path::{Joint, Path};
use super::way::Way;
use super::{Node, V3, distance, minus};
use nurbs_core::Result;

/// A turn of an outline at a joint, in radians, that a smooth face hides.
const HIDDEN: f64 = 2e-5;
/// Places around every section that stand for all of it.
const LOOKS: usize = 32;

pub(super) struct Shape {
    sections: Vec<Path>,
    guided: Guided,
    /// Anchors over one turn of u, from 0.
    pub(super) places: Vec<f64>,
    anchors: Vec<Anchor>,
    /// Lengths along the outlines, by smooth part and section.
    parts: Vec<(f64, Vec<Ease>)>,
    pub(super) stations: Vec<f64>,
    /// Splines through the middles of the sections, and through the rest.
    cardinals: [Cardinals; 2],
    middles: Vec<V3>,
    frames: Vec<Matrix>,
    turns: Vec<Turn>,
    /// Places of all sections in their frames.
    looks: Vec<Vec<V3>>,
    along: Vec<Ease>,
    /// Between tilted sections.
    way: Option<Way>,
    /// By guide: from where it goes through a section to the outline.
    misses: Vec<Vec<V3>>,
    /// Places of the guides around, in order, with their numbers.
    guides: Vec<(f64, usize)>,
}

/// How the section at one height is moved.
pub(super) struct Level {
    weights: Vec<f64>,
    middle: V3,
    frame: Matrix,
    from: V3,
    to: V3,
    map: Matrix,
    left: Vec<V3>,
}

impl Shape {
    pub(super) fn new(sections: Vec<Path>, guided: Guided, anchors: Vec<Anchor>) -> Result<Self> {
        let count = sections.len();
        let turns: Vec<f64> = sections.iter().map(Path::length).collect();
        let places: Vec<f64> = (anchors.iter())
            .map(|a| {
                (0..count)
                    .map(|s| (a.at[s] - anchors[0].at[s]) / turns[s])
                    .sum::<f64>()
                    / count as f64
            })
            .collect();
        let starts: Vec<usize> = (0..anchors.len()).filter(|&i| anchors[i].corner).collect();
        let ease = |nodes: &[(f64, usize, bool)], s: usize, around: bool| {
            let x: Vec<f64> = nodes.iter().map(|n| n.0).collect();
            let y: Vec<f64> = (nodes.iter())
                .map(|&(_, i, again)| anchors[i].at[s] + if again { turns[s] } else { 0. })
                .collect();
            Ease::new(&x, &y, around.then_some([1., turns[s]]))
        };
        let mut parts = Vec::new();
        if starts.is_empty() {
            let nodes: Vec<_> = (0..anchors.len()).map(|i| (places[i], i, false)).collect();
            parts.push((0., (0..count).map(|s| ease(&nodes, s, true)).collect()));
        }
        for (k, &start) in starts.iter().enumerate() {
            let end = starts.get(k + 1).copied().unwrap_or(anchors.len());
            let mut nodes: Vec<_> = (start..end).map(|i| (places[i], i, false)).collect();
            nodes.push(if end < anchors.len() {
                (places[end], end, false)
            } else {
                (1., 0, true)
            });
            let own = (0..count).map(|s| ease(&nodes, s, false)).collect();
            parts.push((places[start], own));
        }
        let mut shape = Self {
            guides: (anchors.iter().zip(&places))
                .filter_map(|(a, u)| Some((*u, a.guide?)))
                .collect(),
            sections,
            guided,
            places,
            anchors,
            parts,
            stations: vec![0.],
            cardinals: [(); 2].map(|()| Cardinals::new(&[0., 1.], &[vec![], vec![]], false)),
            middles: vec![[0.; 3]; count],
            frames: vec![UNIT; count],
            turns: Vec::new(),
            looks: Vec::new(),
            along: Vec::new(),
            way: None,
            misses: Vec::new(),
        };
        shape.set_frames()?;
        let far =
            |s: usize| -> f64 { (shape.looks.iter()).map(|r| distance(r[s], r[s - 1])).sum() };
        let mut way = Way::new(&shape.middles, &shape.frames, &shape.turns);
        let longer = (way.as_ref()).map_or(vec![1.; count - 1], |way| way.longer(&shape.middles));
        let mut stations = vec![0.];
        for s in 1..count {
            stations.push(stations[s - 1] + longer[s - 1] * far(s));
        }
        let whole = stations[count - 1].max(f64::MIN_POSITIVE);
        for v in &mut stations {
            *v /= whole;
        }
        stations[count - 1] = 1.;
        if let Some(way) = &mut way {
            way.join(&stations, &shape.middles);
        }
        shape.way = way;
        for row in &mut shape.looks {
            *row = (row.iter().enumerate())
                .map(|(s, p)| frame::back(&shape.frames[s], minus(*p, shape.middles[s])))
                .collect();
        }
        let middles: Vec<Vec<V3>> = shape.middles.iter().map(|p| vec![*p]).collect();
        let outlines: Vec<Vec<V3>> = (0..count)
            .map(|s| shape.looks.iter().map(|r| r[s]).collect())
            .collect();
        shape.cardinals = [
            Cardinals::new(&stations, &middles, true),
            Cardinals::new(&stations, &outlines, false),
        ];
        shape.stations = stations;
        shape.along = (shape.guided.stations.iter())
            .map(|lengths| Ease::new(&shape.stations, lengths, None))
            .collect();
        for &(u, g) in &shape.guides {
            let points = shape.points(u)?;
            let misses = (points.iter().zip(&shape.guided.stations[g]))
                .map(|(p, at)| Ok(minus(*p, shape.guided.paths[g].at(*at)?)))
                .collect::<Result<_>>()?;
            shape.misses.push(misses);
        }
        Ok(shape)
    }

    /// Lets the guides around go on so that their places face each other. Where
    /// they bend otherwise, every one finds its own speed within the part
    /// `beside` of the way. Without it they go by their share of length.
    /// False when nothing was changed.
    pub(super) fn face_guides(&mut self, beside: Option<f64>) -> Result<bool> {
        self.along = (self.guided.stations.iter())
            .map(|lengths| Ease::new(&self.stations, lengths, None))
            .collect();
        let Some(beside) = beside.filter(|_| self.guides.len() > 1) else {
            return Ok(false);
        };
        let first = self.turns[0].normal;
        let normals: Vec<V3> = self.frames.iter().map(|m| apply(m, first)).collect();
        let own: Vec<usize> = self.guides.iter().map(|g| g.1).collect();
        let paths: Vec<&Path> = own.iter().map(|&g| &self.guided.paths[g]).collect();
        let stations: Vec<&[f64]> = (own.iter())
            .map(|&g| &self.guided.stations[g][..])
            .collect();
        let along: Vec<&Ease> = own.iter().map(|&g| &self.along[g]).collect();
        let level = |v: f64| {
            let (_, frame, weights) = self.standing(v);
            (apply(&frame, first), weights)
        };
        let facing = Facing::new(paths, along, &stations, &normals)?;
        let Some(nodes) = facing.nodes(&self.stations, &stations, beside, level)? else {
            return Ok(false);
        };
        let heights: Vec<f64> = nodes.iter().map(|n| n.0).collect();
        let eases: Vec<Ease> = (0..own.len())
            .map(|i| {
                let lengths: Vec<f64> = nodes.iter().map(|n| n.1[i]).collect();
                Ease::new(&heights, &lengths, None)
            })
            .collect();
        for (g, ease) in own.into_iter().zip(eases) {
            self.along[g] = ease;
        }
        Ok(true)
    }

    /// Middle, frame and parts of the sections before the guides are met.
    fn standing(&self, v: f64) -> (V3, Matrix, Vec<f64>) {
        let [middles, weights] = [0, 1].map(|i| self.cardinals[i].at(v));
        if let Some(way) = &self.way {
            let (middle, frame) = way.at(v);
            return (middle, frame, weights);
        }
        let mut frame = UNIT;
        for (s, turn) in self.turns.iter().enumerate() {
            // Zero before the section, one after the next.
            let share: f64 = weights[s + 1..].iter().sum();
            frame = frame::product(&turn.part(share), &frame);
        }
        (mixed(&middles, &self.middles), frame, weights)
    }

    /// Leaves the places around all sections in `looks`.
    fn set_frames(&mut self) -> Result<()> {
        for i in 0..LOOKS {
            self.looks.push(self.points(i as f64 / LOOKS as f64)?);
        }
        let own: Vec<Vec<V3>> = (0..self.sections.len())
            .map(|s| self.looks.iter().map(|r| r[s]).collect())
            .collect();
        self.middles = own.iter().map(|points| mean(points)).collect();
        for s in 1..own.len() {
            let turn = Turn::between(&own[s - 1], &own[s], s)?;
            let part = turn.part(1.);
            self.frames[s] = frame::product(&part, &self.frames[s - 1]);
            self.turns.push(turn);
        }
        Ok(())
    }

    fn part(&self, u: f64) -> &(f64, Vec<Ease>) {
        let i = self.parts.partition_point(|p| p.0 <= u).max(1) - 1;
        &self.parts[i]
    }

    /// Places of all sections that belong together. `u` may be 1 for the end
    /// of the last part.
    fn points(&self, u: f64) -> Result<Vec<V3>> {
        let (_, eases) = self.part(u);
        (self.sections.iter().zip(eases))
            .map(|(path, ease)| path.around(ease.at(u)))
            .collect()
    }

    /// The same in the frames of the sections.
    pub(super) fn across(&self, u: f64) -> Result<Vec<V3>> {
        let points = self.points(u)?;
        Ok((points.iter().enumerate())
            .map(|(s, p)| frame::back(&self.frames[s], minus(*p, self.middles[s])))
            .collect())
    }

    /// Where outlines are less smooth, with the angle by which they turn there.
    pub(super) fn joints_around(&self) -> Result<Vec<(f64, Node, f64)>> {
        let mut out = Vec::new();
        for (s, path) in self.sections.iter().enumerate() {
            for (i, joint) in path.joints(true)?.into_iter().enumerate() {
                if joint == Joint::Corner {
                    continue;
                }
                let first = self.anchors[0].at[s];
                let at = first + (path.end_of(i) - first).rem_euclid(path.length());
                let part = (self.parts.iter())
                    .rfind(|(from, eases)| eases[s].at(*from) <= at)
                    .unwrap_or(&self.parts[0]);
                let u = part.1[s].inverse(at);
                if u > 0. && u < 1. {
                    out.push(match joint {
                        Joint::Kink(turn) if turn > HIDDEN => (u, Node::Face, turn),
                        Joint::Smooth => (u, Node::Smooth, 0.),
                        _ => (u, Node::Bend, 0.),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Places along the way, with true for a jump of the curvature.
    pub(super) fn joints_along(&self) -> Result<Vec<(f64, bool)>> {
        let bent = self.cardinals.iter().any(|c| c.bent) || self.way.is_some();
        let mut out: Vec<(f64, bool)> = self.stations.iter().map(|v| (*v, bent)).collect();
        for (path, ease) in self.guided.paths.iter().zip(&self.along) {
            for (i, joint) in path.joints(false)?.into_iter().enumerate() {
                let at = path.end_of(i);
                if ease.at(0.) < at && at < ease.at(1.) {
                    out.push((ease.inverse(at), joint != Joint::Smooth));
                }
            }
        }
        Ok(out)
    }

    pub(super) fn level(&self, v: f64) -> Result<Level> {
        let (middle, frame, weights) = self.standing(v);
        let mut level = Level {
            middle,
            weights,
            frame,
            from: [0.; 3],
            to: [0.; 3],
            map: UNIT,
            left: Vec::new(),
        };
        if self.guides.is_empty() {
            return Ok(level);
        }
        let mut own = Vec::with_capacity(self.guides.len());
        let mut goal = Vec::with_capacity(self.guides.len());
        for (&(u, g), misses) in self.guides.iter().zip(&self.misses) {
            own.push(level.blend(&self.across(u)?));
            let p = self.guided.paths[g].at(self.along[g].at(v))?;
            let off = mixed(&level.weights, misses);
            goal.push(std::array::from_fn(|k| p[k] + off[k]));
        }
        (level.from, level.to) = (mean(&own), mean(&goal));
        let a: Vec<V3> = own.iter().map(|p| minus(*p, level.from)).collect();
        let b: Vec<V3> = goal.iter().map(|p| minus(*p, level.to)).collect();
        let outline: Vec<V3> = (self.looks.iter())
            .map(|r| minus(level.blend(r), level.from))
            .collect();
        level.map = frame::moved(&a, &b, &outline);
        level.left = (a.iter().zip(&b))
            .map(|(a, b)| minus(*b, apply(&level.map, *a)))
            .collect();
        Ok(level)
    }

    /// The place at a height, from the places of all sections at the same u.
    pub(super) fn place(&self, u: f64, across: &[V3], level: &Level) -> V3 {
        let p = level.blend(across);
        if self.guides.is_empty() {
            return p;
        }
        let moved = apply(&level.map, minus(p, level.from));
        let mut out: V3 = std::array::from_fn(|k| moved[k] + level.to[k]);
        let n = self.guides.len();
        if n > 1 {
            let i = self.guides.partition_point(|g| g.0 <= u);
            let (before, after) = ((i + n - 1) % n, i % n);
            let start = self.guides[before].0 - if i == 0 { 1. } else { 0. };
            let end = self.guides[after].0 + if i == n { 1. } else { 0. };
            let t = step((u - start) / (end - start));
            for k in 0..3 {
                out[k] += (1. - t) * level.left[before][k] + t * level.left[after][k];
            }
        }
        out
    }

    /// Length of the longest outline.
    pub(super) fn size(&self) -> f64 {
        self.sections.iter().map(Path::length).fold(0., f64::max)
    }

    pub(super) fn guide_gap(&self) -> f64 {
        self.guided.gap
    }
}

impl Level {
    fn blend(&self, across: &[V3]) -> V3 {
        let own = apply(&self.frame, mixed(&self.weights, across));
        std::array::from_fn(|k| self.middle[k] + own[k])
    }
}

fn mixed(weights: &[f64], points: &[V3]) -> V3 {
    std::array::from_fn(|k| weights.iter().zip(points).map(|(w, p)| w * p[k]).sum())
}
