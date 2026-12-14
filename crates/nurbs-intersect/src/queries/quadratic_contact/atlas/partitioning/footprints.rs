//! Polygonal and elliptic trims live in the native UV of their carrier. Pull
//! them back through the exact chart clocks, cut at *finite* segment ends
//! and intersections, then classify one interior witness per open panel.
use super::*;
mod rings;
use rings::{Point, Ring, edges, inside};

#[derive(Clone, Debug, PartialEq)]
pub struct RuledPolygon {
    pub surface: usize,
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuledFootprint {
    Polygon(RuledPolygon),
    /// C + axis_u cos(t) + axis_v sin(t) in native UV. The vectors
    /// need not be orthogonal. Only the part on the finite chart remains.
    Ellipse {
        surface: usize,
        center: [f64; 2],
        axis_u: [f64; 2],
        axis_v: [f64; 2],
    },
}
impl From<RuledPolygon> for RuledFootprint {
    fn from(p: RuledPolygon) -> Self {
        Self::Polygon(p)
    }
}
impl RuledFootprint {
    pub fn surface(&self) -> usize {
        match self {
            Self::Polygon(p) => p.surface,
            Self::Ellipse { surface, .. } => *surface,
        }
    }
}

fn ellipse([x, y]: Point, [a, b]: Point, [c, d]: Point) -> Option<Grid> {
    // ||adj([u v]) (p - C)||² - det([u v])². Do not form the
    // inverse or round principal axes before finding intersections.
    let det = &a * &d - &b * &c;
    if det.is_zero() {
        return None;
    }
    let aa = &b * &b + &d * &d;
    let ab = -(&a * &b + &c * &d);
    let bb = &a * &a + &c * &c;
    let u = &aa * &x + &ab * &y;
    let v = &ab * &x + &bb * &y;
    let k = &u * &x + &v * &y - &det * &det;
    Some(Grid(vec![
        vec![k, -int(2) * v, bb],
        vec![-int(2) * u, int(2) * ab, Q::zero()],
        vec![aa, Q::zero(), Q::zero()],
    ]))
}

pub(super) struct Windows {
    rings: Vec<(usize, Vec<Ring>)>,
    pub conics: Vec<(usize, Grid)>,
    cost: usize,
}
pub(super) struct Span {
    lo: Q,
    hi: Q,
    pub law: Branch,
}
impl Span {
    pub fn active(&self, x: &Q) -> bool {
        self.lo < *x && *x < self.hi
    }
}

impl Windows {
    pub fn new(input: &[RuledFootprint], clocks: &Clocks, work: &mut Work) -> Result<Self> {
        let invalid = || {
            Error::new(
                "NURBS_RULED_FOOTPRINT",
                "Expected up to 16 native UV footprints, nonsingular ellipses or simple polygons with disjoint interior holes and at most 128 total points",
            )
        };
        if input.len() > 16 {
            return Err(invalid());
        }
        let mut sets = vec![];
        let mut conics = vec![];
        let mut count = 0;
        for (i, item) in input.iter().enumerate() {
            let f = match item {
                RuledFootprint::Polygon(p) => p,
                RuledFootprint::Ellipse {
                    surface,
                    center,
                    axis_u,
                    axis_v,
                } => {
                    let c = clocks.project(*surface, *center).ok_or_else(invalid)?;
                    let u = clocks.vector(*surface, *axis_u).ok_or_else(invalid)?;
                    let v = clocks.vector(*surface, *axis_v).ok_or_else(invalid)?;
                    work.charge(16).ok_or_else(refuse)?;
                    conics.push((i, ellipse(c, u, v).ok_or_else(invalid)?));
                    continue;
                }
            };
            if f.holes.len() > 32 {
                return Err(invalid());
            }
            let mut rings = vec![];
            for src in std::iter::once(&f.outer).chain(&f.holes) {
                let mut vertices = src.as_slice();
                if !vertices.is_empty() && vertices.first() == vertices.last() {
                    vertices = &vertices[..vertices.len() - 1];
                }
                if !(3..=128).contains(&vertices.len()) {
                    return Err(invalid());
                }
                count += vertices.len();
                if count > 128 {
                    return Err(invalid());
                }
                rings.push(
                    vertices
                        .iter()
                        .map(|&p| clocks.project(f.surface, p))
                        .collect::<Option<Ring>>()
                        .ok_or_else(invalid)?,
                );
            }
            let n = rings.iter().map(Vec::len).sum::<usize>();
            work.charge(n * n).ok_or_else(refuse)?;
            rings::validate(&rings).ok_or_else(invalid)?;
            sets.push((i, rings));
        }
        Ok(Self {
            rings: sets,
            cost: count + 9 * conics.len(),
            conics,
        })
    }
    pub fn empty(&self) -> bool {
        self.cost == 0
    }

    pub fn at(&self, axis: usize, x: &Q, y: &Q, work: &mut Work) -> Option<Vec<usize>> {
        work.charge(self.cost)?;
        let mut result = vec![];
        if self.empty() {
            return Some(result);
        }
        let mut p: Point = [x.clone(), y.clone()];
        if axis == 0 {
            p.swap(0, 1)
        }
        for (i, rings) in &self.rings {
            let mut keep = inside(&rings[0], &p)?;
            for hole in &rings[1..] {
                keep &= !inside(hole, &p)?;
            }
            if keep {
                result.push(*i)
            }
        }
        for (i, g) in &self.conics {
            let s = g.eval(&p[0], &p[1]);
            if s.is_zero() {
                return None;
            }
            if s.is_negative() {
                result.push(*i);
            }
        }
        result.sort_unstable();
        Some(result)
    }

    /// The line of a finite trim is meaningful only between endpoints.
    /// Extrapolation would add false events and unrelated sliver panels.
    pub fn overlay(
        &self,
        axis: usize,
        rows: &[(usize, Vec<Branch>)],
        pieces: &[Piece],
        cuts: &mut events::Cuts,
        work: &mut Work,
    ) -> Option<Vec<Span>> {
        let x = 1 - axis;
        let mut spans = Vec::<Span>::new();
        for (a, b) in self
            .rings
            .iter()
            .flat_map(|(_, rings)| rings)
            .flat_map(edges)
        {
            work.charge(1)?;
            let (a, b) = if a[x] < b[x] { (a, b) } else { (b, a) };
            if b[x] <= cuts.range[0] || a[x] >= cuts.range[1] {
                continue;
            }
            cuts.mark(&a[x])?;
            cuts.mark(&b[x])?;
            if a[x] == b[x] {
                continue;
            }
            let lo = a[x].clone().max(cuts.range[0].clone());
            let hi = b[x].clone().min(cuts.range[1].clone());
            let slope = (&b[axis] - &a[axis]) / (&b[x] - &a[x]);
            let law = Branch {
                num: profiles::trim(vec![&a[axis] - &slope * &a[x], slope]),
                den: vec![Q::one()],
                radical: None,
            };
            for prior in &spans {
                let l = (&lo).max(&prior.lo);
                let h = (&hi).min(&prior.hi);
                if l < h {
                    cuts.on_span(law.difference(&prior.law), l, h, work)?;
                }
            }
            for (i, graphs) in rows {
                let domain = &pieces[*i].rect[axis];
                if (&a[axis]).min(&b[axis]) > &domain[1] || (&a[axis]).max(&b[axis]) < &domain[0] {
                    continue;
                }
                for bound in domain {
                    cuts.on_span(
                        law.difference(&Branch::constant(bound.clone())),
                        &lo,
                        &hi,
                        work,
                    )?;
                }
                for g in graphs {
                    cuts.on_span(law.difference(g), &lo, &hi, work)?;
                }
            }
            spans.push(Span { lo, hi, law });
        }
        Some(spans)
    }
}
