//! Simplified threads of a drawing after ISO 6410-1: a three-quarter circle of the nominal diameter in the end
//! view, two lines of that diameter and the end of the thread in a side view. The turns of a modeled thread are
//! left out: the bore of an internal one is drawn at the minor diameter. An external thread is drawn the other
//! way round, by thick lines of the nominal diameter and thin ones of the minor diameter. Visibility is decided as for every other curve.
use super::{Result, Value, field, input, project};
use nurbs_core::curve::Curve;

const MAX_THREADS: usize = 256;
pub(super) type Point = [f64; 3];

pub(super) struct Thread {
    body: String,
    origin: Point,
    axis: Point,
    span: [f64; 2],
    /// Nominal and minor radius.
    radii: [f64; 2],
    through: bool,
    pub modeled: bool,
    external: bool,
    /// Where a conical start leaves the core of a hole or the end of a rod: its depth and radius there.
    lead_in: Option<[f64; 2]>,
    /// The plain wall of modeled turns starts this far beyond the end of the thread.
    run_out: f64,
}

fn unit(v: Point) -> Option<Point> {
    let length = dot(v, v).sqrt();
    (length.is_finite() && length > 1e-9).then(|| v.map(|x| x / length))
}
pub(super) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(super) fn toward(view: &str) -> Point {
    match view {
        "top" => [0., 0., 1.],
        "front" => [0., -1., 0.],
        _ => [1., 0., 0.],
    }
}
/// Extent of the projected control points.
pub(super) fn reach(c: &Curve) -> f64 {
    let spread = |k: usize| {
        let values = || c.control_points.iter().map(|p| p[k]);
        values().fold(f64::MIN, f64::max) - values().fold(f64::MAX, f64::min)
    };
    spread(0).max(spread(1))
}
/// A conic arc for three points, a segment for two.
fn curve(points: &[Point], view: &str) -> Curve {
    let degree = points.len() - 1;
    let mut weights = vec![1.; points.len()];
    if degree == 2 {
        weights[1] = std::f64::consts::FRAC_1_SQRT_2;
    }
    let knots = [vec![0.; degree + 1], vec![1.; degree + 1]].concat();
    let control_points = points.iter().map(|p| project(p, view).to_vec()).collect();
    Curve { degree, knots, control_points, weights, periodic: false }
}

pub(super) fn read(v: &Value) -> Result<Vec<Thread>> {
    if v.get("threads").is_none() {
        return Ok(vec![]);
    }
    let rows: Vec<Value> = field(v, "threads")?;
    if rows.len() > MAX_THREADS {
        return Err(input("A drawing holds at most 256 threads"));
    }
    let thread = |v: &Value| {
        let diameters: [f64; 2] = [field(v, "diameterMm")?, field(v, "minorDiameterMm")?];
        let thread = Thread {
            body: field(v, "bodyId")?,
            origin: field(v, "originMm")?,
            axis: unit(field(v, "direction")?).ok_or_else(|| input("A thread needs an axis"))?,
            span: field(v, "spanMm")?,
            radii: diameters.map(|d| d / 2.),
            through: field(v, "through")?,
            modeled: field(v, "modeled")?,
            external: v["external"].as_bool() == Some(true),
            lead_in: if v.get("leadInMm").is_none() { None } else { Some(field(v, "leadInMm")?) },
            run_out: if v.get("runOutMm").is_none() { 0. } else { field(v, "runOutMm")? },
        };
        let [major, minor] = thread.radii;
        if !(thread.run_out >= 0. && thread.run_out < 1e6) {
            return Err(input("Invalid thread of a drawing"));
        }
        let finite = thread.origin.iter().chain(&thread.span).all(|x| x.is_finite());
        if !finite || !(minor > 0. && major > minor && major < 1e6) || thread.span[1] <= thread.span[0] {
            return Err(input("Invalid thread of a drawing"));
        }
        if let Some([depth, radius]) = thread.lead_in {
            let inside = depth > 0. && depth < thread.span[1] && radius > 0. && radius <= minor;
            if !inside {
                return Err(input("Invalid thread of a drawing"));
            }
        }
        Ok(thread)
    };
    rows.iter().map(thread).collect()
}

pub(super) fn modeled<'a>(threads: &'a [Thread], body: &Value) -> Vec<&'a Thread> {
    threads.iter().filter(|t| t.modeled && body["id"].as_str() == Some(&t.body)).collect()
}

impl Thread {
    /// The curve lies in the threaded part of the hole. Points of every span decide: the control points of an
    /// arc stand outside its circle.
    pub(super) fn holds(&self, curve: &Curve) -> bool {
        let slack = self.radii[0] * 1e-2;
        let inside = |t: f64| {
            curve.evaluate(t).is_ok_and(|at| {
                let p = at.point;
                let v = [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]];
                let along = dot(v, self.axis);
                along >= self.span[0] - slack
                    && along <= self.span[1] + self.run_out + slack
                    && (dot(v, v) - along * along).max(0.).sqrt() <= self.radii[0] + slack
            })
        };
        let [start, end] = curve.domain();
        let spans = curve.knots.windows(2).filter(|k| k[0] < k[1] && k[0] >= start && k[1] <= end);
        inside(end) && spans.into_iter().all(|k| inside(k[0]) && inside((k[0] + k[1]) / 2.))
    }
    /// The walls that stand for the turns of a modeled thread: a bore at the minor diameter or a rod at the
    /// nominal one.
    pub(super) fn bore(&self, view: &str) -> Vec<Curve> {
        self.outline(view, self.radii[usize::from(!self.external)], 4)
    }
    pub(super) fn marks(&self, view: &str) -> Vec<Curve> {
        self.outline(view, self.radii[usize::from(self.external)], 3)
    }
    fn outline(&self, view: &str, radius: f64, quarters: usize) -> Vec<Curve> {
        let toward = toward(view);
        let facing = dot(self.axis, toward);
        // The lines of an external thread lie on its near side, so that its own body does not hide them.
        let near = if facing < -0.5 { 1e-3 } else { 1.001 };
        let lift = toward.map(|x| if self.external { x * self.radii[0] * near } else { 0. });
        let place = |along: f64, side: Point, radius: f64| -> Point {
            std::array::from_fn(|i| self.origin[i] + self.axis[i] * along + side[i] * radius + lift[i])
        };
        let at = |along: f64, side: Point| place(along, side, radius);
        if self.external && facing > 1. - 1e-9 {
            // The rest of the body hides the thread from behind.
            return vec![];
        }
        if facing.abs() > 1. - 1e-9 {
            // The open quarter is the upper right one, as in the figures of the standard.
            let (right, up) = match view {
                "top" => ([1., 0., 0.], [0., 1., 0.]),
                "front" => ([1., 0., 0.], [0., 0., 1.]),
                _ => ([0., 1., 0.], [0., 0., 1.]),
            };
            // From the far side only a through hole shows its thread.
            let along = if facing > 0. && self.through { self.span[1] } else { self.span[0] };
            let point = |[x, y]: [f64; 2]| at(along, std::array::from_fn(|i| right[i] * x + up[i] * y));
            let turns = [[0., 1.], [-1., 0.], [0., -1.], [1., 0.], [0., 1.]];
            let arc = |pair: &[[f64; 2]]| {
                let corner = [pair[0][0] + pair[1][0], pair[0][1] + pair[1][1]];
                curve(&[point(pair[0]), point(corner), point(pair[1])], view)
            };
            return turns.windows(2).take(quarters).map(arc).collect();
        }
        if facing.abs() >= 1e-9 {
            return vec![];
        }
        let side = cross(self.axis, toward);
        let [left, right] = [side.map(|x| -x), side];
        let thick = quarters == 4;
        let start = match self.lead_in {
            None => self.span[0],
            // The chamfer of a rod passes the thin lines of the core, then it reaches the nominal diameter.
            Some([depth, end]) if self.external && !thick => {
                self.span[0] + depth * (self.radii[1] - end) / (self.radii[0] - end)
            }
            Some([depth, _]) if self.external => self.span[0] + depth,
            Some([depth, _]) if thick => depth,
            Some(_) => self.span[0],
        };
        // The run-out itself is not shown: the thin lines end with the thread and the plain wall comes up to them.
        let far = self.span[1] + if thick { self.run_out } else { 0. };
        let mut lines = vec![[at(start, left), at(far, left)], [at(start, right), at(far, right)]];
        if let (Some([_, end]), true, true) = (self.lead_in, self.external, thick) {
            let corner = |side: Point| place(self.span[0], side, end);
            lines.extend([
                [corner(left), at(start, left)],
                [corner(right), at(start, right)],
                [corner(left), corner(right)],
                [at(start, left), at(start, right)],
            ]);
        }
        // Thick lines close an external thread at both ends; an internal one ends inside its hole.
        let closed = match (self.external, quarters) {
            (true, 4) if self.lead_in.is_none() => &self.span[..],
            (true, 4) => &self.span[1..],
            // The turns of a modeled thread already end with a line.
            (true, _) if self.modeled => &[],
            (true, _) => &self.span[1..],
            (false, _) if self.through => &[],
            (false, _) => &self.span[1..],
        };
        // The end of the thread spans its nominal diameter.
        let nominal = self.radii[0];
        lines.extend(closed.iter().map(|&z| [place(z, left, nominal), place(z, right, nominal)]));
        lines.iter().map(|line| curve(line, view)).collect()
    }
}
