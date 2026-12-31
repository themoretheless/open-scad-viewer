//! A chain of curves measured by its length.
use super::{V3, cross, distance, dot, minus, refused};
use nurbs_core::{Result, curve::Curve};

/// Pieces of every span whose lengths are integrated one by one.
const PIECES: usize = 16;
const GAUSS: [[f64; 2]; 5] = [
    [0., 0.568_888_888_888_888_9],
    [-0.538_469_310_105_683_1, 0.478_628_670_499_366_47],
    [0.538_469_310_105_683_1, 0.478_628_670_499_366_47],
    [-0.906_179_845_938_664, 0.236_926_885_056_189_08],
    [0.906_179_845_938_664, 0.236_926_885_056_189_08],
];

/// A place on a path: the span and its parameter in [0, 1].
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) span: usize,
    pub(super) t: f64,
}

pub(super) struct Path {
    /// Spans over [0, 1], each beginning where the last one ends.
    pub(super) spans: Vec<Curve>,
    /// Length before every piece, and the whole length.
    before: Vec<f64>,
}

fn point(curve: &Curve, t: f64) -> Result<V3> {
    let p = curve.evaluate(t)?.point;
    Ok([p[0], p[1], p[2]])
}

impl Path {
    pub(super) fn new(spans: Vec<Curve>) -> Result<Self> {
        let mut path = Self {
            before: Vec::with_capacity(spans.len() * PIECES + 1),
            spans,
        };
        let mut sum = 0.;
        path.before.push(sum);
        for span in 0..path.spans.len() {
            for i in 0..PIECES {
                let [a, b] = [i, i + 1].map(|i| i as f64 / PIECES as f64);
                sum += path.travel(span, a, b)?;
                path.before.push(sum);
            }
        }
        if !sum.is_finite() || sum <= 0. {
            return Err(refused("A curve of the loft has no length"));
        }
        Ok(path)
    }

    pub(super) fn length(&self) -> f64 {
        self.before[self.before.len() - 1]
    }

    pub(super) fn tangent(&self, at: Place) -> Result<V3> {
        let d = self.spans[at.span].evaluate(at.t)?.d1;
        let d = d.ok_or_else(|| refused("A curve of the loft stands still"))?;
        Ok([d[0], d[1], d[2]])
    }

    fn travel(&self, span: usize, a: f64, b: f64) -> Result<f64> {
        let half = 0.5 * (b - a);
        let mut sum = 0.;
        for [x, weight] in GAUSS {
            let t = a.midpoint(b) + half * x;
            let d = self.tangent(Place { span, t })?;
            sum += weight * half * dot(d, d).sqrt();
        }
        Ok(sum)
    }

    /// Length up to a place.
    pub(super) fn until(&self, at: Place) -> Result<f64> {
        let piece = ((at.t * PIECES as f64) as usize).min(PIECES - 1);
        let from = piece as f64 / PIECES as f64;
        Ok(self.before[at.span * PIECES + piece] + self.travel(at.span, from, at.t)?)
    }

    pub(super) fn locate(&self, length: f64) -> Result<Place> {
        let length = length.clamp(0., self.length());
        let index = self.before.partition_point(|l| *l <= length).max(1) - 1;
        let index = index.min(self.before.len() - 2);
        let (span, piece) = (index / PIECES, index % PIECES);
        let [from, to] = [piece, piece + 1].map(|i| i as f64 / PIECES as f64);
        let (a, b) = (self.before[index], self.before[index + 1]);
        let mut t = from + (to - from) * ((length - a) / (b - a).max(f64::MIN_POSITIVE));
        let (mut low, mut high) = (from, to);
        for _ in 0..60 {
            let off = a + self.travel(span, from, t)? - length;
            if off > 0. {
                high = t;
            } else {
                low = t;
            }
            let d = self.tangent(Place { span, t })?;
            let mut next = t - off / dot(d, d).sqrt().max(f64::MIN_POSITIVE);
            if !(low..=high).contains(&next) {
                next = low.midpoint(high);
            }
            let step = (next - t).abs();
            t = next;
            if step < 1e-15 {
                break;
            }
        }
        Ok(Place { span, t })
    }

    pub(super) fn at(&self, length: f64) -> Result<V3> {
        self.place(self.locate(length)?)
    }

    pub(super) fn place(&self, at: Place) -> Result<V3> {
        point(&self.spans[at.span], at.t)
    }

    /// The same for a closed path, over any number of turns.
    pub(super) fn around(&self, length: f64) -> Result<V3> {
        self.at(length.rem_euclid(self.length()))
    }

    /// Where the path comes closest to a point, and how close.
    pub(super) fn nearest(&self, p: V3) -> Result<(Place, f64)> {
        let mut best = (Place { span: 0, t: 0. }, f64::INFINITY);
        // Every span by itself: the place may lie just behind a joint.
        for span in 0..self.spans.len() {
            let own = self.nearest_on(span, p)?;
            if own.1 < best.1 {
                best = own;
            }
        }
        Ok(best)
    }

    fn nearest_on(&self, span: usize, p: V3) -> Result<(Place, f64)> {
        const STEPS: usize = 32;
        let mut best = (Place { span, t: 0. }, f64::INFINITY);
        for i in 0..=STEPS {
            let t = i as f64 / STEPS as f64;
            let at = Place { span, t };
            let d = distance(self.place(at)?, p);
            if d < best.1 {
                best = (at, d);
            }
        }
        // The way to the point stands across the path at the nearest place.
        let ahead = |t| -> Result<f64> {
            let at = Place { span, t };
            Ok(dot(minus(p, self.place(at)?), self.tangent(at)?))
        };
        let [mut a, mut b] = [-1., 1.].map(|s| (best.0.t + s / STEPS as f64).clamp(0., 1.));
        if ahead(a)? >= 0. && ahead(b)? <= 0. {
            for _ in 0..60 {
                let t = a.midpoint(b);
                if ahead(t)? > 0. {
                    a = t;
                } else {
                    b = t;
                }
            }
            let t = a.midpoint(b);
            let at = Place { span, t };
            let d = distance(self.place(at)?, p);
            if d <= best.1 {
                best = (at, d);
            }
        }
        Ok(best)
    }

    /// Places where the path goes through a plane, its ends included when they
    /// are as near as `near`.
    pub(super) fn through(&self, origin: V3, normal: V3, near: f64) -> Result<Vec<Place>> {
        const STEPS: usize = 64;
        let height = |at| -> Result<f64> { Ok(dot(minus(self.place(at)?, origin), normal)) };
        let mut found = Vec::new();
        for (span, t) in [(0, 0.), (self.spans.len() - 1, 1.)] {
            let at = Place { span, t };
            if height(at)?.abs() <= near {
                found.push(at);
            }
        }
        for span in 0..self.spans.len() {
            let mut last = height(Place { span, t: 0. })?;
            for i in 1..=STEPS {
                let [mut a, mut b] = [i - 1, i].map(|i| i as f64 / STEPS as f64);
                let next = height(Place { span, t: b })?;
                if (last < 0.) != (next < 0.) {
                    for _ in 0..60 {
                        let t = a.midpoint(b);
                        if (height(Place { span, t })? < 0.) == (last < 0.) {
                            a = t;
                        } else {
                            b = t;
                        }
                    }
                    found.push(Place {
                        span,
                        t: a.midpoint(b),
                    });
                }
                last = next;
            }
        }
        Ok(found)
    }

    /// How spans meet: at the end of every span with the one after it.
    pub(super) fn joints(&self, closed: bool) -> Result<Vec<Joint>> {
        let n = self.spans.len();
        let mut out = Vec::with_capacity(n);
        for span in 0..if closed { n } else { n - 1 } {
            let next = (span + 1) % n;
            let [a, b] = [(span, 1.), (next, 0.)].map(|(span, t)| self.bend(Place { span, t }));
            let ((ta, ka), (tb, kb)) = (a?, b?);
            let sideways = cross(ta, tb);
            let kink = dot(sideways, sideways).sqrt();
            out.push(if kink > CORNER || dot(ta, tb) < 0. {
                Joint::Corner
            } else if kink > EVEN {
                Joint::Kink(kink)
            } else if distance(ka, kb) * self.length() <= 1e-6 {
                Joint::Smooth
            } else {
                Joint::Bend
            });
        }
        Ok(out)
    }

    /// Unit tangent and curvature at an end of a span. With a handle drawn
    /// back into the end, the way goes to the next control point.
    fn bend(&self, at: Place) -> Result<(V3, V3)> {
        let curve = &self.spans[at.span];
        let d1 = self.tangent(at)?;
        let speed = dot(d1, d1).sqrt();
        if speed <= 1e-9 * self.length() {
            let points: Vec<V3> = (curve.control_points.iter())
                .map(|p| [p[0], p[1], p[2]])
                .collect();
            let here = self.place(at)?;
            let start = at.t < 0.5;
            let next = |p: &&V3| distance(**p, here) > 1e-9 * self.length();
            let other = if start {
                points.iter().find(next)
            } else {
                points.iter().rev().find(next)
            };
            let other = other.ok_or_else(|| refused("A curve of the loft has no length"))?;
            let way = if start {
                minus(*other, here)
            } else {
                minus(here, *other)
            };
            let size = dot(way, way).sqrt();
            // The curvature is unknown there and unlike that of any neighbour.
            return Ok((way.map(|c| c / size), [f64::INFINITY; 3]));
        }
        let d2 = curve.evaluate(at.t)?.d2;
        let d2 = d2.map_or([0.; 3], |d| [d[0], d[1], d[2]]);
        let t = d1.map(|c| c / speed);
        let along = dot(d2, t);
        let k = std::array::from_fn(|i| (d2[i] - along * t[i]) / (speed * speed));
        Ok((t, k))
    }

    pub(super) fn end_of(&self, span: usize) -> f64 {
        self.before[(span + 1) * PIECES]
    }
}

/// Turns above this, in radians, are corners that belong to corners of the
/// other outlines. Smaller ones come from rounded coordinates.
const CORNER: f64 = 0.01;
const EVEN: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Joint {
    Corner,
    /// The tangent turns by a little.
    Kink(f64),
    /// One tangent, but the curvature jumps.
    Bend,
    Smooth,
}
