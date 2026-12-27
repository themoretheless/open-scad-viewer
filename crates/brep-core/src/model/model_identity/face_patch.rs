//! One trimmed face prepared for the search of shared regions.
use super::ancestry::{Point, ROUNDING, bounds, distance, dot, size, sub};
use crate::Model;
use nurbs_core::{curve::CurveSampler, surface::SurfaceRefSampler};
use std::cell::OnceCell;

type Uv = [f64; 2];

/// Where straight lines cross the region in search of its inside.
const LINES: [f64; 3] = [0.2313, 0.5171, 0.8089];
/// Trimming curves near which the inside is looked for too.
const BORDERS: usize = 24;
/// Half the size of a compared group of points, as a part of the region.
const GROUP: f64 = 0.03;

/// A chord of a trimming curve and how far the curve leaves it.
struct Chord {
    ends: [Uv; 2],
    sag: f64,
}

/// Points strictly inside a face: the middle first, then two on either side
/// along both parameters.
struct Witness {
    uv: Uv,
    points: [Point; 5],
}

/// A surface with straight, evenly spaced parameters has a direct inverse.
struct Flat {
    origin: Point,
    along: [Point; 2],
}

struct Grid {
    points: Vec<(Uv, Point)>,
    /// Longest step between neighbouring points.
    step: f64,
}

pub(super) struct Patch<'m> {
    surface: SurfaceRefSampler<'m>,
    domain: [[f64; 2]; 2],
    flat: Option<Flat>,
    chords: Vec<Chord>,
    /// Middle of every trimming curve and the direction there.
    borders: Vec<[Uv; 2]>,
    /// Bounds of the region in the parameter plane.
    low: Uv,
    high: Uv,
    size: f64,
    grid: OnceCell<Option<Grid>>,
    witnesses: OnceCell<Vec<Witness>>,
}

impl<'m> Patch<'m> {
    pub(super) fn new(model: &'m Model, face: usize) -> Option<Self> {
        let face = model.faces.get(face)?;
        let definition = &face.surface;
        let surface = SurfaceRefSampler::new(definition).ok()?;
        let domain = [
            [
                definition.knots_u[definition.degree_u],
                definition.knots_u[definition.control_points.len()],
            ],
            [
                definition.knots_v[definition.degree_v],
                definition.knots_v[definition.control_points[0].len()],
            ],
        ];
        let mut out = Self {
            surface,
            domain,
            flat: Flat::new(definition, domain),
            chords: vec![],
            borders: vec![],
            low: [f64::INFINITY; 2],
            high: [f64::NEG_INFINITY; 2],
            size: 0.,
            grid: OnceCell::new(),
            witnesses: OnceCell::new(),
        };
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops.get(wire)?.coedges {
                let curve = CurveSampler::new(&coedge.pcurve).ok()?;
                let [a, b] = coedge
                    .trim()
                    .map_or(curve.domain(), |trim| trim.pcurve_parameter);
                out.add_border(&curve, [a, b])?;
                let edge = model.edges.get(coedge.edge)?;
                out.size = out.size.max(size(&bounds(edge.curve.control_points.iter())));
            }
        }
        (0..2)
            .all(|axis| out.low[axis] < out.high[axis])
            .then_some(out)
    }

    fn add_border(&mut self, curve: &CurveSampler, [a, b]: [f64; 2]) -> Option<()> {
        let definition = curve.definition();
        let spans = definition.knots.windows(2).filter(|k| k[0] < k[1]).count();
        let count = if definition.degree == 1 && spans == 1 {
            1
        } else {
            (8 * spans).clamp(16, 256)
        };
        let at = |step: f64| curve.point2(a + (b - a) * (step / count as f64).min(1.)).ok();
        let mut from = at(0.)?;
        for step in 0..count {
            let middle = at(step as f64 + 0.5)?;
            let to = at(step as f64 + 1.)?;
            let half = [0.5 * (from[0] + to[0]), 0.5 * (from[1] + to[1])];
            self.chords.push(Chord {
                ends: [from, to],
                sag: 2. * (middle[0] - half[0]).hypot(middle[1] - half[1]),
            });
            for axis in 0..2 {
                self.low[axis] = self.low[axis].min(from[axis]).min(to[axis]);
                self.high[axis] = self.high[axis].max(from[axis]).max(to[axis]);
            }
            if step == count / 2 {
                self.borders
                    .push([middle, [to[0] - from[0], to[1] - from[1]]]);
            }
            from = to;
        }
        Some(())
    }

    /// Whether the two faces share an open part of one surface.
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        let rounding = ROUNDING * self.size.min(other.size);
        self.lies_on(other, rounding) || other.lies_on(self, rounding)
    }

    fn lies_on(&self, other: &Self, rounding: f64) -> bool {
        self.witnesses().iter().any(|witness| {
            let [middle, around @ ..] = &witness.points;
            // A group this small cannot tell a surface from its tangent.
            let arm = around
                .iter()
                .map(|point| distance(*point, *middle))
                .fold(f64::INFINITY, f64::min);
            arm * arm > 8. * self.size * rounding
                && other
                    .find(*middle, witness.uv, rounding)
                    .into_iter()
                    .any(|uv| {
                        other.contains(uv)
                            && around
                                .iter()
                                .all(|point| other.refine(*point, uv, rounding).is_some())
                    })
        })
    }

    /// Whether a place is inside the region for certain, on any lap of a
    /// periodic surface.
    fn contains(&self, uv: Uv) -> bool {
        let definition = self.surface.definition();
        let laps = |periodic: bool, [a, b]: [f64; 2]| {
            if periodic {
                vec![0., b - a, a - b]
            } else {
                vec![0.]
            }
        };
        let turns = laps(definition.periodic_u, self.domain[0]);
        let steps = laps(definition.periodic_v, self.domain[1]);
        turns.iter().any(|du| {
            steps
                .iter()
                .any(|dv| self.contains_exactly([uv[0] + du, uv[1] + dv]))
        })
    }

    fn contains_exactly(&self, uv: Uv) -> bool {
        let mut inside = false;
        for Chord { ends: [a, b], sag } in &self.chords {
            if *sag > 0. && chord_distance(*a, *b, uv) <= *sag {
                return false;
            }
            if (a[1] > uv[1]) != (b[1] > uv[1])
                && a[0] + (uv[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > uv[0]
            {
                inside = !inside;
            }
        }
        inside
    }

    /// Stretches of a line `uv[axis] = value` inside the region.
    fn stretches(&self, axis: usize, value: f64) -> Vec<[f64; 2]> {
        let along = 1 - axis;
        let mut cuts: Vec<f64> = self
            .chords
            .iter()
            .filter(|chord| (chord.ends[0][axis] > value) != (chord.ends[1][axis] > value))
            .map(|Chord { ends: [a, b], .. }| {
                a[along] + (value - a[axis]) / (b[axis] - a[axis]) * (b[along] - a[along])
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        cuts.as_chunks::<2>().0.to_vec()
    }

    fn witnesses(&self) -> &[Witness] {
        self.witnesses.get_or_init(|| {
            let mut places = Vec::new();
            for axis in 0..2 {
                for line in LINES {
                    let value = self.low[axis] + line * (self.high[axis] - self.low[axis]);
                    let mut stretches = self.stretches(axis, value);
                    stretches.sort_by(|a, b| (b[1] - b[0]).total_cmp(&(a[1] - a[0])));
                    for [from, to] in stretches.into_iter().take(2) {
                        let mut uv = [value; 2];
                        uv[1 - axis] = 0.5 * (from + to);
                        places.push(uv);
                    }
                }
            }
            places.extend(self.near_borders());
            places
                .into_iter()
                .filter_map(|uv| self.witness(uv))
                .collect()
        })
    }

    /// Places just inside the middles of the trimming curves: every part of a
    /// joined region keeps some of its border.
    fn near_borders(&self) -> Vec<Uv> {
        let extent = [self.high[0] - self.low[0], self.high[1] - self.low[1]];
        let every = self.borders.len().div_ceil(BORDERS).max(1);
        self.borders
            .iter()
            .step_by(every)
            .filter_map(|[middle, direction]| {
                // The normal in a plane where the region is one unit wide.
                let normal = [-direction[1] / extent[1], direction[0] / extent[0]];
                let length = normal[0].hypot(normal[1]);
                [0.02, 0.002].into_iter().find_map(|depth| {
                    [depth, -depth].into_iter().find_map(|depth| {
                        let uv = std::array::from_fn(|axis| {
                            middle[axis] + depth * normal[axis] / length * extent[axis]
                        });
                        self.contains_exactly(uv).then_some(uv)
                    })
                })
            })
            .collect()
    }

    fn witness(&self, uv: Uv) -> Option<Witness> {
        if !self.contains_exactly(uv) {
            return None;
        }
        // Reach along each parameter to stay inside the region.
        let mut arms = [0.; 2];
        for axis in 0..2 {
            let room = self
                .stretches(1 - axis, uv[1 - axis])
                .into_iter()
                .find(|[from, to]| (*from..=*to).contains(&uv[axis]))
                .map(|[from, to]| (uv[axis] - from).min(to - uv[axis]))?;
            arms[axis] = (0.4 * room).min(GROUP * (self.high[axis] - self.low[axis]));
        }
        let at = |du: f64, dv: f64| self.surface.point(uv[0] + du, uv[1] + dv).ok();
        Some(Witness {
            uv,
            points: [
                at(0., 0.)?,
                at(arms[0], 0.)?,
                at(-arms[0], 0.)?,
                at(0., arms[1])?,
                at(0., -arms[1])?,
            ],
        })
    }

    /// Parameters of a point of this surface; two on a seam.
    fn find(&self, point: Point, hint: Uv, rounding: f64) -> Vec<Uv> {
        if self.flat.is_some() {
            return self.refine(point, hint, rounding).into_iter().collect();
        }
        // A piece usually keeps the parameters of its source.
        if (0..2).all(|axis| self.low[axis] <= hint[axis] && hint[axis] <= self.high[axis])
            && self
                .surface
                .point(hint[0], hint[1])
                .is_ok_and(|here| distance(here, point) <= rounding)
        {
            return vec![hint];
        }
        let Some(grid) = self.grid.get_or_init(|| self.grid()) else {
            return vec![];
        };
        let mut starts: Vec<(f64, Uv)> = grid
            .points
            .iter()
            .map(|(uv, start)| (distance(*start, point), *uv))
            .filter(|(away, _)| *away <= grid.step + rounding)
            .collect();
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        starts
            .into_iter()
            .take(4)
            .filter_map(|(_, uv)| self.refine(point, uv, rounding))
            .collect()
    }

    fn grid(&self) -> Option<Grid> {
        let definition = self.surface.definition();
        let count = |degree: usize, knots: &[f64]| {
            let spans = knots.windows(2).filter(|k| k[0] < k[1]).count();
            if degree == 1 {
                (2 * spans).clamp(2, 32)
            } else {
                (4 * spans).clamp(8, 32)
            }
        };
        let rows = count(definition.degree_u, &definition.knots_u);
        let columns = count(definition.degree_v, &definition.knots_v);
        let at = |[a, b]: [f64; 2], part: f64| a + (b - a) * part.min(1.);
        let mut points = Vec::with_capacity((rows + 1) * (columns + 1));
        for i in 0..=rows {
            for j in 0..=columns {
                let uv = [
                    at(self.domain[0], i as f64 / rows as f64),
                    at(self.domain[1], j as f64 / columns as f64),
                ];
                points.push((uv, self.surface.point(uv[0], uv[1]).ok()?));
            }
        }
        let mut step = 0f64;
        for i in 0..rows {
            for j in 0..columns {
                let corner = |a: usize, b: usize| points[(i + a) * (columns + 1) + j + b].1;
                step = step
                    .max(distance(corner(0, 0), corner(1, 1)))
                    .max(distance(corner(0, 1), corner(1, 0)));
            }
        }
        Some(Grid { points, step })
    }

    /// Parameters of a point of this surface near the given ones.
    fn refine(&self, point: Point, mut uv: Uv, rounding: f64) -> Option<Uv> {
        if let Some(flat) = &self.flat {
            return flat.find(point, self.domain, rounding);
        }
        for _ in 0..24 {
            let (here, du, dv) = self.surface.evaluate_first(uv[0], uv[1]).ok()?;
            let missing = sub(point, here);
            if dot(missing, missing).sqrt() <= rounding {
                return Some(uv);
            }
            let step = least_squares([du, dv], missing)?;
            let next: Uv = std::array::from_fn(|axis| {
                (uv[axis] + step[axis]).clamp(self.domain[axis][0], self.domain[axis][1])
            });
            if !next.iter().all(|value| value.is_finite()) || next == uv {
                return None;
            }
            uv = next;
        }
        None
    }
}

impl Flat {
    fn new(surface: &nurbs_core::surface::Surface, domain: [[f64; 2]; 2]) -> Option<Self> {
        let points = &surface.control_points;
        let weight = surface.weights[0][0];
        if surface.degree_u != 1
            || surface.degree_v != 1
            || points.len() != 2
            || points.iter().any(|row| row.len() != 2)
            || surface.weights.iter().flatten().any(|w| *w != weight)
            || domain.iter().any(|[a, b]| a >= b)
        {
            return None;
        }
        let corner = |i: usize, j: usize| -> Point { std::array::from_fn(|k| points[i][j][k]) };
        let origin = corner(0, 0);
        let along = [sub(corner(1, 0), origin), sub(corner(0, 1), origin)];
        let far = sub(corner(1, 1), origin);
        let bend = (0..3)
            .map(|k| (far[k] - along[0][k] - along[1][k]).abs())
            .fold(0., f64::max);
        let scale = points
            .iter()
            .flatten()
            .flatten()
            .map(|value| value.abs())
            .fold(0., f64::max);
        (bend <= 1e-13 * scale).then_some(Self { origin, along })
    }

    fn find(&self, point: Point, domain: [[f64; 2]; 2], rounding: f64) -> Option<Uv> {
        let from = sub(point, self.origin);
        let part = least_squares(self.along, from)?;
        let off: Point = std::array::from_fn(|k| {
            from[k] - part[0] * self.along[0][k] - part[1] * self.along[1][k]
        });
        (dot(off, off).sqrt() <= rounding).then(|| {
            std::array::from_fn(|axis| {
                domain[axis][0] + part[axis] * (domain[axis][1] - domain[axis][0])
            })
        })
    }
}

/// Parts of two directions that come closest to a vector.
fn least_squares([u, v]: [Point; 2], target: Point) -> Option<[f64; 2]> {
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let determinant = uu * vv - uv * uv;
    if determinant.is_nan() || determinant <= 1e-20 * uu * vv {
        return None;
    }
    let (x, y) = (dot(u, target), dot(v, target));
    Some([
        (vv * x - uv * y) / determinant,
        (uu * y - uv * x) / determinant,
    ])
}

fn chord_distance(a: Uv, b: Uv, point: Uv) -> f64 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let from = [point[0] - a[0], point[1] - a[1]];
    let length = along[0] * along[0] + along[1] * along[1];
    let part = if length > 0. {
        ((from[0] * along[0] + from[1] * along[1]) / length).clamp(0., 1.)
    } else {
        0.
    };
    (from[0] - part * along[0]).hypot(from[1] - part * along[1])
}
