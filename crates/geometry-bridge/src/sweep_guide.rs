//! A guide of a sweep: at every station the profile faces the place where the guide crosses the plane
//! normal to the path. A guide that cannot do so is refused with the reason and the place.
use super::{Result, Value, field, input};
use nurbs_core::curve::Curve;
use value_codec::json;

type Point = [f64; 3];

fn along(p: Point, q: Point, t: f64) -> Point {
    std::array::from_fn(|k| p[k] + q[k] * t)
}
fn dot(p: Point, q: Point) -> f64 {
    math_core::dot(p, q)
}
fn unit(p: Point) -> Option<Point> {
    let size = math_core::norm(p);
    (size > 0. && size.is_finite()).then(|| p.map(|x| x / size))
}

/// Why the guide does not lead the profile.
enum Problem {
    /// A closed path needs a closed guide.
    Open,
    /// The guide never crosses the plane of the profile.
    Start { gap: f64 },
    /// The guide ends before the path does.
    Short { gap: f64 },
    /// The guide touches the path, so there is no direction to face.
    Near { distance: f64 },
    /// The plane of the path runs back along the guide.
    Back,
    /// Round a closed path the guide does not come back to its start.
    Seam { gap: f64 },
}
struct Stop {
    station: usize,
    at: Point,
    problem: Problem,
}
type Walk<T> = std::result::Result<T, Stop>;

/// The guide as a walk in the direction of the path; a closed one goes round.
struct Guide<'a> {
    curve: &'a Curve,
    domain: [f64; 2],
    back: bool,
    closed: bool,
    steps: usize,
}
impl Guide<'_> {
    /// Place after `s` lengths of the domain.
    fn at(&self, s: f64) -> Result<Point> {
        let part = if self.closed && s != 1. { s.rem_euclid(1.) } else { s.clamp(0., 1.) };
        let part = if self.back { 1. - part } else { part };
        let p = self.curve.evaluate(self.domain[0] + (self.domain[1] - self.domain[0]) * part)?.point;
        Ok(std::array::from_fn(|k| p.get(k).copied().unwrap_or(0.)))
    }
    /// Distance in front of the plane.
    fn ahead(&self, s: f64, plane: (Point, Point)) -> Result<f64> {
        Ok(dot(along(self.at(s)?, plane.0, -1.), plane.1))
    }
    /// Crossing between two places on both sides of the plane.
    fn cross(&self, mut a: f64, mut b: f64, plane: (Point, Point)) -> Result<f64> {
        for _ in 0..60 {
            let middle = 0.5 * (a + b);
            if middle <= a || middle >= b {
                break;
            }
            if self.ahead(middle, plane)? < 0. { a = middle } else { b = middle }
        }
        Ok(b)
    }
    /// Crossing nearest to the path at its start; a guide drawn towards the start is walked the other way.
    fn start(&mut self, plane: (Point, Point), tolerance: f64) -> Result<Walk<f64>> {
        let mut best: Option<(f64, f64, bool)> = None;
        let mut gap = f64::INFINITY;
        let mut last = self.ahead(0., plane)?;
        for i in 0..=self.steps {
            let s = i as f64 / self.steps as f64;
            let here = self.ahead(s, plane)?;
            gap = gap.min(here.abs());
            let end = !self.closed && (i == 0 || i == self.steps) && here.abs() <= tolerance;
            let found = if end {
                Some((s, i != 0))
            } else if i > 0 && last < 0. && here >= 0. {
                Some((self.cross(s - 1. / self.steps as f64, s, plane)?, false))
            } else if i > 0 && last > 0. && here <= 0. {
                // Seen from the other end the plane is crossed forwards.
                self.back = true;
                let other = self.cross(1. - s, 1. - s + 1. / self.steps as f64, plane);
                self.back = false;
                Some((1. - other?, true))
            } else {
                None
            };
            last = here;
            if let Some((s, back)) = found {
                let far = math_core::norm(along(self.at(s)?, plane.0, -1.));
                if best.is_none_or(|(_, least, _)| far < least - tolerance) {
                    best = Some((s, far, back));
                }
            }
        }
        Ok(match best {
            Some((s, _, back)) => {
                self.back = back;
                Ok(if back { 1. - s } else { s })
            }
            None => Err(Stop { station: 0, at: plane.0, problem: Problem::Start { gap } }),
        })
    }
    /// Next crossing in the walk; `limit` stops a closed guide after one turn.
    fn next(&self, from: f64, plane: (Point, Point), limit: f64, tolerance: f64) -> Result<std::result::Result<f64, Problem>> {
        let first = self.ahead(from, plane)?;
        if first > tolerance {
            return Ok(Err(Problem::Back));
        }
        if first >= 0. {
            return Ok(Ok(from));
        }
        let step = 1. / self.steps as f64;
        let (mut a, mut gap) = (from, -first);
        while a < limit {
            let b = (a + step).min(limit);
            let here = self.ahead(b, plane)?;
            if here >= 0. {
                return Ok(Ok(self.cross(a, b, plane)?));
            }
            gap = gap.min(-here);
            a = b;
        }
        // The last station of an equally long guide may miss its end by rounding.
        let end = -self.ahead(limit, plane)?;
        Ok(if end <= tolerance { Ok(limit) } else { Err(Problem::Short { gap }) })
    }
}

/// Unit direction to the guide and the distance to it.
fn facing(at: Point, plane: (Point, Point), tolerance: f64) -> std::result::Result<(Point, f64), Problem> {
    let way = along(at, plane.0, -1.);
    let flat = along(way, plane.1, -dot(way, plane.1));
    let distance = math_core::norm(flat);
    if distance <= tolerance {
        return Err(Problem::Near { distance });
    }
    unit(flat).map(|r| (r, distance)).ok_or(Problem::Near { distance })
}

struct Led {
    directions: Vec<Point>,
    distances: Vec<f64>,
    /// Largest distance between the straight wall and the profile halfway between two stations.
    deviation: f64,
    turn: f64,
}
struct Path {
    origins: Vec<Point>,
    tangents: Vec<Point>,
    closed: bool,
    radius: f64,
    scaled: bool,
    tolerance: f64,
}
fn lead(curve: &Curve, path: &Path) -> Result<Walk<Led>> {
    let domain = curve.domain();
    let ends = [curve.evaluate(domain[0])?.point, curve.evaluate(domain[1])?.point];
    let apart = ends[0].iter().zip(&ends[1]).map(|(p, q)| (p - q).powi(2)).sum::<f64>().sqrt();
    let closed = curve.periodic || apart <= path.tolerance;
    let planes: Vec<(Point, Point)> = path.origins.iter().copied().zip(path.tangents.iter().copied()).collect();
    if path.closed && !closed {
        let at = std::array::from_fn(|k| ends[0].get(k).copied().unwrap_or(0.));
        return Ok(Err(Stop { station: 0, at, problem: Problem::Open }));
    }
    let steps = (32 * curve.control_points.len()).clamp(128, 4096);
    let mut guide = Guide { curve, domain, back: false, closed, steps };
    let first = match guide.start(planes[0], path.tolerance)? {
        Ok(s) => s,
        Err(stop) => return Ok(Err(stop)),
    };
    let limit = if closed { first + 1. } else { 1. };
    let mut led = Led { directions: vec![], distances: vec![], deviation: 0., turn: 0. };
    let mut s = first;
    let mut last: Option<(usize, Point, f64)> = None;
    // Halfway between stations the profile is compared with the straight wall.
    for i in 0..2 * planes.len() - 1 {
        let station = i.div_ceil(2);
        let plane = if i % 2 == 0 {
            planes[i / 2]
        } else {
            let (p, q) = (planes[i / 2], planes[i / 2 + 1]);
            match unit(along(p.1, q.1, 1.)) {
                Some(t) => (along(p.0, q.0, 1.).map(|x| 0.5 * x), t),
                None => return Err(input("Sweep path turns back")),
            }
        };
        let stop = |at, problem| Ok(Err(Stop { station, at, problem }));
        // A closed path ends in the plane it started from, one turn of the guide later.
        let seam = path.closed && i == 2 * planes.len() - 2;
        if i > 0 {
            s = match guide.next(s, plane, limit, path.tolerance)? {
                Ok(s) => s,
                Err(problem) => return stop(plane.0, problem),
            };
        }
        let at = guide.at(s)?;
        let (direction, distance) = match facing(at, plane, path.tolerance) {
            Ok(found) => found,
            Err(problem) => return stop(at, problem),
        };
        if seam {
            let gap = math_core::norm(along(at, guide.at(first)?, -1.));
            if gap > path.tolerance {
                return stop(at, Problem::Seam { gap });
            }
        }
        if i % 2 == 0 {
            let (r, d) = if seam { (led.directions[0], led.distances[0]) } else { (direction, distance) };
            led.directions.push(r);
            led.distances.push(d);
        }
        last = match (i % 2, last) {
            (1, _) => Some((i / 2, direction, distance)),
            (_, Some((k, middle, far))) => {
                let size = |d: f64| if path.scaled { d / led.distances[0] } else { 1. };
                let (p, q) = (led.directions[k], led.directions[k + 1]);
                let wall = along(p.map(|x| x * size(led.distances[k])), q, size(led.distances[k + 1])).map(|x| 0.5 * x);
                let off = path.radius * math_core::norm(along(middle.map(|x| x * size(far)), wall, -1.));
                led.deviation = led.deviation.max(off);
                led.turn = led.turn.max(math_core::norm(along(p, q, -1.)));
                None
            }
            (_, None) => None,
        };
    }
    Ok(Ok(led))
}

/// `{guide, origins, tangents, closed, radius, scaled, tolerance}` gives the direction and the distance at every
/// station, or `problem` with its kind, station, place and gap.
pub(crate) fn dispatch(v: Value) -> Result<Value> {
    let curve: Curve = field(&v, "guide")?;
    curve.validate()?;
    let path = Path {
        origins: field(&v, "origins")?,
        tangents: field(&v, "tangents")?,
        closed: field(&v, "closed")?,
        radius: field(&v, "radius")?,
        scaled: field(&v, "scaled")?,
        tolerance: field(&v, "tolerance")?,
    };
    let count = path.origins.len();
    let finite = |points: &[Point]| points.iter().flatten().all(|x| x.is_finite());
    if !(2..=10_001).contains(&count) || path.tangents.len() != count || !finite(&path.origins) || !finite(&path.tangents) {
        return Err(input("Invalid sweep guide stations"));
    }
    if ![path.radius, path.tolerance].iter().all(|x| x.is_finite() && *x > 0.) {
        return Err(input("Invalid sweep guide tolerance"));
    }
    Ok(match lead(&curve, &path)? {
        Ok(led) => json!({
            "directions": led.directions, "distances": led.distances, "deviation": led.deviation,
            "largestTurn": 2. * (0.5 * led.turn).min(1.).asin(), "problem": null,
        }),
        Err(stop) => {
            let (kind, gap) = match stop.problem {
                Problem::Open => ("open", 0.),
                Problem::Start { gap } => ("start", gap),
                Problem::Short { gap } => ("short", gap),
                Problem::Near { distance } => ("near", distance),
                Problem::Back => ("back", 0.),
                Problem::Seam { gap } => ("seam", gap),
            };
            json!({
                "directions": [], "distances": [], "deviation": 0., "largestTurn": 0.,
                "problem": {"kind": kind, "station": stop.station, "at": stop.at, "gap": gap},
            })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(points: &[Point]) -> Value {
        let n = points.len();
        let mut knots = vec![0.];
        knots.extend((0..n).map(|i| i as f64));
        knots.push(n as f64 - 1.);
        json!({"degree": 1, "knots": knots, "controlPoints": points.to_vec(), "weights": vec![1.; n], "periodic": false})
    }
    /// Stations on a straight path up to a height of ten.
    fn ask(guide: Value, scaled: bool) -> Value {
        let origins: Vec<Point> = (0..=20).map(|i| [0., 0., 0.5 * i as f64]).collect();
        let tangents = vec![[0., 0., 1.]; origins.len()];
        dispatch(json!({"guide": guide, "origins": origins, "tangents": tangents, "closed": false, "radius": 1., "scaled": scaled, "tolerance": 1e-6})).unwrap()
    }
    fn problem(v: &Value) -> (String, u64) {
        (v["problem"]["kind"].as_str().unwrap().to_string(), v["problem"]["station"].as_u64().unwrap())
    }
    #[test]
    fn stations_face_the_place_of_the_guide_in_their_own_plane() {
        // The guide bends at a third of its parameter, so equal parts of both curves would not meet.
        let points = [[2., 0., 0.], [2., 0., 1.], [2., 2., 10.]];
        for turned in [false, true] {
            let mut points = points;
            if turned {
                points.reverse();
            }
            let led = ask(line(&points), true);
            assert!(led["problem"].is_null(), "{led:?}");
            let directions: Vec<Point> = value_codec::from_value(led["directions"].clone()).unwrap();
            let distances: Vec<f64> = value_codec::from_value(led["distances"].clone()).unwrap();
            for i in 0..=20 {
                let y = (2. * (0.5 * i as f64 - 1.) / 9.).max(0.);
                assert!((distances[i] - y.hypot(2.)).abs() < 1e-9);
                assert!((directions[i][1] - y / y.hypot(2.)).abs() < 1e-9);
            }
            // Scaled walls follow a straight guide, except next to its bend, which here is a station.
            assert!(led["deviation"].as_f64().unwrap() < 1e-9);
        }
        assert!(ask(line(&points), false)["deviation"].as_f64().unwrap() > 1e-6);
    }
    #[test]
    fn a_useless_guide_is_named_with_its_place() {
        assert_eq!(problem(&ask(line(&[[2., 0., 0.], [2., 0., 6.2]]), false)), ("short".into(), 13));
        assert_eq!(problem(&ask(line(&[[2., 0., 3.], [2., 0., 10.]]), false)), ("start".into(), 0));
        let near = ask(line(&[[2., 0., 0.], [-2., 0., 10.]]), false);
        assert_eq!(problem(&near), ("near".into(), 10));
        // The guide goes up to 8, back to 4 and up again: the plane at 8.5 is reached only by going back.
        let folded = ask(line(&[[2., 0., 0.], [2., 0., 8.], [3., 0., 4.], [4., 0., 10.]]), false);
        assert!(folded["problem"].is_null(), "the walk goes on to the next crossing");
        assert!(folded["deviation"].as_f64().unwrap() < 1e-9);
    }
    #[test]
    fn a_ring_needs_a_guide_that_comes_back() {
        let ring = |r: f64, z: f64| -> Vec<Point> {
            (0..=24).map(|i| { let a = std::f64::consts::TAU * (i % 24) as f64 / 24.; [r * a.cos(), r * a.sin(), z] }).collect()
        };
        let tangents: Vec<Point> = ring(1., 0.).iter().map(|p| [-p[1], p[0], 0.]).collect();
        let go = |guide: Value| dispatch(json!({"guide": guide, "origins": ring(10., 0.), "tangents": tangents.clone(), "closed": true, "radius": 1., "scaled": false, "tolerance": 1e-6})).unwrap();
        for start in [0, 7] {
            for back in [false, true] {
                let mut points = ring(10., 3.);
                points.pop();
                points.rotate_left(start);
                points.push(points[0]);
                if back { points.reverse() }
                let led = go(line(&points));
                assert!(led["problem"].is_null(), "{led:?}");
                let directions: Vec<Point> = value_codec::from_value(led["directions"].clone()).unwrap();
                assert_eq!(directions.len(), 25);
                assert!(directions.iter().all(|r| r[2] > 1. - 1e-9));
            }
        }
        assert_eq!(problem(&go(line(&ring(10., 3.)[..20]))).0, "open");
    }
}
