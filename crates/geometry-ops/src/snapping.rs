//! What a pointer catches: prepared points, chords and arcs, measured where the user sees them.
//!
//! A definite point wins over a relation to the start of the move, a relation over an edge, an
//! edge over the axes. Among equals the one seen closest to the pointer wins.
use crate::Point;
use math_core::{V2, add, cross, dot, dot2, norm, scale, sub, sub2};

/// Two lines cross, and a move reaches a target, when they come this close, in millimetres.
const TOUCHING: f64 = 1e-6;
/// Lines and arcs by the pointer that are tried for crossings.
const MOST_NEAR: usize = 64;
const FULL_TURN: f64 = 360. - 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Vertex,
    Midpoint,
    Center,
    BoundsCenter,
    Quadrant,
    Origin,
    Intersection,
    Tangent,
    Perpendicular,
    Edge,
    Axis,
    Grid,
}

const NAMES: [(Kind, &str); 12] = [
    (Kind::Vertex, "vertex"),
    (Kind::Midpoint, "midpoint"),
    (Kind::Center, "center"),
    (Kind::BoundsCenter, "bounds-center"),
    (Kind::Quadrant, "quadrant"),
    (Kind::Origin, "origin"),
    (Kind::Intersection, "intersection"),
    (Kind::Tangent, "tangent"),
    (Kind::Perpendicular, "perpendicular"),
    (Kind::Edge, "edge"),
    (Kind::Axis, "axis"),
    (Kind::Grid, "grid"),
];

impl Kind {
    pub fn name(self) -> &'static str {
        NAMES[self as usize].1
    }
    pub fn named(name: &str) -> Option<Self> {
        NAMES
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(kind, _)| *kind)
    }
    fn rank(self) -> u8 {
        match self {
            Self::Tangent | Self::Perpendicular => 1,
            Self::Edge => 2,
            Self::Axis | Self::Grid => 3,
            _ => 0,
        }
    }
    /// Points that no corner of a shape marks; the user may switch them off.
    fn is_construction(self) -> bool {
        matches!(
            self,
            Self::Midpoint | Self::Center | Self::BoundsCenter | Self::Quadrant | Self::Origin
        )
    }
    fn is_relation(self) -> bool {
        matches!(
            self,
            Self::Intersection | Self::Tangent | Self::Perpendicular
        )
    }
}

/// Rows that take a point to `[x w, y w, w]`, where `x` and `y` are CSS pixels on the screen.
/// The last row of a parallel view is `[0, 0, 0, 1]`.
#[derive(Clone, Copy, Debug)]
pub struct View(pub [[f64; 4]; 3]);

impl View {
    /// The view of a scene matrix, row by row, that takes a point to `-w..w` across and up.
    pub fn of_scene(matrix: &[f64; 16], [width, height]: [f64; 2]) -> Self {
        let row = |r: usize, k: usize| matrix[4 * r + k];
        Self([
            std::array::from_fn(|k| (row(3, k) + row(0, k)) * width / 2.),
            std::array::from_fn(|k| (row(3, k) - row(1, k)) * height / 2.),
            std::array::from_fn(|k| row(3, k)),
        ])
    }
    /// Where a point is seen and its depth; nothing at or behind the eye.
    fn look(&self, p: Point) -> Option<(V2, f64)> {
        let [x, y, w] = self
            .0
            .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
        (w > 0.).then_some(([x / w, y / w], w))
    }
    pub fn see(&self, p: Point) -> Option<V2> {
        self.look(p).map(|(seen, _)| seen)
    }
    /// The place of a frame that is seen at a point of the screen.
    pub fn onto(&self, frame: &Frame, screen: V2) -> Option<Point> {
        let [x, y, w] = self.0;
        // Each row says that the place is seen in one column or row of pixels.
        let rows = [(x, screen[0]), (y, screen[1])].map(|(row, at)| {
            let r: [f64; 4] = std::array::from_fn(|k| row[k] - at * w[k]);
            let along = |v: Point| r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
            [
                along(frame.u),
                along(frame.v),
                -(along(frame.origin) + r[3]),
            ]
        });
        let [[a, b, p], [c, d, q]] = rows;
        let area = a * d - b * c;
        if area.abs() <= 1e-9 * a.hypot(b) * c.hypot(d) {
            return None;
        }
        let place = frame.place([(p * d - b * q) / area, (a * q - p * c) / area, 0.]);
        self.see(place).map(|_| place)
    }
    /// How a place moves on the screen with a step of its own.
    fn motion(&self, p: Point, step: Point) -> Option<V2> {
        let (seen, depth) = self.look(p)?;
        let [x, y, w] = self
            .0
            .map(|r| r[0] * step[0] + r[1] * step[1] + r[2] * step[2]);
        Some([(x - seen[0] * w) / depth, (y - seen[1] * w) / depth])
    }
    /// The longest that a step of one millimetre from a place is seen.
    fn scale(&self, p: Point) -> Option<f64> {
        let (seen, depth) = self.look(p)?;
        let [x, y, w] = self.0;
        let squares =
            (0..3).map(|k| (x[k] - seen[0] * w[k]).powi(2) + (y[k] - seen[1] * w[k]).powi(2));
        Some(squares.sum::<f64>().sqrt() / depth)
    }
}

/// Unit axes of the plane that a sketch is drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub origin: Point,
    pub u: Point,
    pub v: Point,
}

impl Frame {
    pub const WORLD: Self = Self {
        origin: [0.; 3],
        u: [1., 0., 0.],
        v: [0., 1., 0.],
    };
    fn normal(&self) -> Point {
        cross(self.u, self.v)
    }
    pub fn place(&self, p: Point) -> Point {
        let n = self.normal();
        std::array::from_fn(|k| self.origin[k] + p[0] * self.u[k] + p[1] * self.v[k] + p[2] * n[k])
    }
    /// Coordinates along the axes and the normal.
    pub fn local(&self, p: Point) -> Point {
        let d = sub(p, self.origin);
        [dot(d, self.u), dot(d, self.v), dot(d, self.normal())]
    }
    /// Coordinates of a point of the plane itself.
    fn within(&self, p: Point) -> Option<V2> {
        let [x, y, z] = self.local(p);
        (z.abs() <= TOUCHING).then_some([x, y])
    }
}

/// A curve of a shape: a point and the step it makes with the parameter.
pub trait Curve {
    fn at(&self, parameter: f64) -> Option<(Point, Point)>;
}

/// An end of a short part of a curve.
#[derive(Clone, Copy, Debug)]
struct End {
    parameter: f64,
    place: Point,
    /// How far the part that starts here leaves its chord.
    bulge: f64,
}

/// A circle or a part of it, parallel to the plane of its shape. Angles are in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub center: Point,
    pub radius: f64,
    pub start: f64,
    pub sweep: f64,
}

/// What can be caught on one shape, in the coordinates of its frame.
#[derive(Clone, Debug)]
pub struct Targets<C> {
    pub points: Vec<(Point, Kind)>,
    pub lines: Vec<[Point; 2]>,
    pub arcs: Vec<Arc>,
    curves: Vec<(C, Vec<End>)>,
}

impl<C> Default for Targets<C> {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            lines: Vec::new(),
            arcs: Vec::new(),
            curves: Vec::new(),
        }
    }
}

impl<C: Curve> Targets<C> {
    /// Adds a curve cut into short parts at growing parameters; nothing without a point there.
    pub fn curve(&mut self, curve: C, breaks: &[f64]) -> Option<()> {
        let at = |parameter: f64| curve.at(parameter).map(|(place, _)| place);
        let mut ends = Vec::with_capacity(breaks.len());
        for (i, &parameter) in breaks.iter().enumerate() {
            let place = at(parameter)?;
            let mut bulge = 0_f64;
            if let Some(&next) = breaks.get(i + 1) {
                let chord = sub(at(next)?, place);
                for share in [0.25, 0.5, 0.75] {
                    let on = at(parameter + (next - parameter) * share)?;
                    bulge = bulge.max(norm(sub(on, add(place, scale(chord, share)))));
                }
            }
            ends.push(End {
                parameter,
                place,
                // The samples miss the farthest point by little on so short a part.
                bulge: 1.5 * bulge,
            });
        }
        self.curves.push((curve, ends));
        Some(())
    }
    /// How many targets are kept.
    pub fn count(&self) -> usize {
        let ends = self
            .curves
            .iter()
            .map(|(_, ends)| ends.len())
            .sum::<usize>();
        self.points.len() + self.lines.len() + self.arcs.len() + ends
    }
}

/// Where a move may go.
#[derive(Clone, Copy, Debug)]
pub enum Path {
    Free,
    Plane(Frame),
    /// Along a coordinate axis through a point.
    Axis(Point, usize),
    /// Along a unit direction from a point; the grid counts steps from there.
    Line(Point, Point),
}

impl Path {
    /// The closest place that the move may take.
    fn hold(&self, p: Point) -> Point {
        match *self {
            Self::Free => p,
            Self::Plane(frame) => {
                let [x, y, _] = frame.local(p);
                frame.place([x, y, 0.])
            }
            Self::Axis(from, axis) => with(from, axis, p[axis]),
            Self::Line(from, along) => add(from, scale(along, dot(sub(p, from), along))),
        }
    }
    fn line(&self) -> Option<(Point, Point)> {
        match *self {
            Self::Axis(from, axis) => Some((from, with([0.; 3], axis, 1.))),
            Self::Line(from, along) => Some((from, along)),
            Self::Free | Self::Plane(_) => None,
        }
    }
}

fn with(mut p: Point, axis: usize, value: f64) -> Point {
    p[axis] = value;
    p
}

pub struct Query {
    /// Where the pointer is before it catches anything.
    pub point: Point,
    pub view: View,
    /// How far from the pointer a target may be seen, in CSS pixels.
    pub radius: f64,
    pub path: Path,
    /// Distance from a target that still counts as reaching it.
    pub reach: f64,
    /// Start of the move, for relations and guides.
    pub anchor: Option<Point>,
    /// Step of the grid, or zero, and the coordinates it holds.
    pub grid: f64,
    pub grid_axes: [bool; 3],
    pub geometry: bool,
    pub construction: bool,
    pub relations: bool,
    pub guides: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub point: Point,
    pub kind: Option<Kind>,
    pub guide: Option<[Point; 2]>,
}

/// The target under the pointer; without one, the closest step of the grid or the place itself.
pub fn resolve<C: Curve>(shapes: &[(&Targets<C>, Frame)], query: &Query) -> Snap {
    let caught = query.view.see(query.point).and_then(|screen| {
        let mut search = Search {
            query,
            screen,
            best: None,
            lines: Vec::new(),
            arcs: Vec::new(),
        };
        if query.geometry {
            for (targets, frame) in shapes {
                search.scan(targets, frame);
            }
            search.crossings();
        }
        if query.guides && !matches!(query.path, Path::Line(..)) {
            search.guides();
        }
        search.best.map(|(_, _, snap)| snap)
    });
    caught.unwrap_or_else(|| on_grid(query))
}

fn rounded(value: f64, step: f64) -> f64 {
    if step > 0. {
        (value / step).round() * step
    } else {
        value
    }
}

fn on_grid(query: &Query) -> Snap {
    let point = match query.path {
        Path::Line(from, along) => {
            let distance = dot(sub(query.point, from), along);
            add(from, scale(along, rounded(distance, query.grid)))
        }
        _ if query.grid > 0. => query.path.hold(std::array::from_fn(|k| {
            let step = if query.grid_axes[k] { query.grid } else { 0. };
            rounded(query.point[k], step)
        })),
        _ => query.point,
    };
    Snap {
        point,
        kind: (query.grid > 0.).then_some(Kind::Grid),
        guide: None,
    }
}

/// An arc where it stands: the frame starts at its center.
#[derive(Clone, Copy)]
struct Placed {
    frame: Frame,
    radius: f64,
    start: f64,
    sweep: f64,
}

impl Placed {
    fn new(arc: &Arc, frame: &Frame) -> Self {
        Self {
            frame: Frame {
                origin: frame.place(arc.center),
                ..*frame
            },
            radius: arc.radius,
            start: arc.start,
            sweep: arc.sweep,
        }
    }
    fn covers(&self, [x, y]: V2) -> bool {
        let angle = y.atan2(x).to_degrees() - self.start;
        let turn = (if self.sweep < 0. { -angle } else { angle }).rem_euclid(360.);
        self.sweep.abs() >= FULL_TURN || turn <= self.sweep.abs() + 1e-7 || turn >= 360. - 1e-7
    }
    fn place(&self, [x, y]: V2) -> Point {
        self.frame.place([x, y, 0.])
    }
}

impl Curve for Placed {
    /// The parameter is a share of the sweep.
    fn at(&self, share: f64) -> Option<(Point, Point)> {
        let turn = self.sweep.to_radians();
        let (sin, cos) = (self.start.to_radians() + turn * share).sin_cos();
        let step = self.radius * turn;
        let [u, v] = [self.frame.u, self.frame.v];
        let point = self.place([self.radius * cos, self.radius * sin]);
        Some((point, add(scale(u, -step * sin), scale(v, step * cos))))
    }
}

struct Search<'a> {
    query: &'a Query,
    screen: V2,
    /// Rank, squared distance on the screen and the target.
    best: Option<(u8, f64, Snap)>,
    lines: Vec<[Point; 2]>,
    arcs: Vec<Placed>,
}

fn squared(a: V2, b: V2) -> f64 {
    let d = sub2(a, b);
    dot2(d, d)
}

impl Search<'_> {
    fn wins(&self, kind: Kind, distance: f64) -> bool {
        distance <= self.query.radius * self.query.radius
            && self
                .best
                .is_none_or(|(rank, least, _)| (kind.rank(), distance) < (rank, least))
    }

    fn offer(&mut self, target: Point, kind: Kind, guide: Option<[Point; 2]>) {
        let query = self.query;
        if kind.is_construction() && !query.construction || kind.is_relation() && !query.relations {
            return;
        }
        // A move must reach the target, not only seem to on the screen.
        if norm(sub(target, query.path.hold(target))) > query.reach {
            return;
        }
        let Some(seen) = query.view.see(target) else {
            return;
        };
        let distance = squared(seen, self.screen);
        if self.wins(kind, distance) {
            let snap = Snap {
                point: target,
                kind: Some(kind),
                guide,
            };
            self.best = Some((kind.rank(), distance, snap));
        }
    }

    fn scan<C: Curve>(&mut self, targets: &Targets<C>, frame: &Frame) {
        for &(point, kind) in &targets.points {
            self.offer(frame.place(point), kind, None);
        }
        for line in &targets.lines {
            self.line(line.map(|p| frame.place(p)));
        }
        for (curve, ends) in &targets.curves {
            for part in ends.array_windows() {
                self.curve(part, &Shifted(curve, frame), frame);
            }
        }
        for arc in &targets.arcs {
            self.arc(Placed::new(arc, frame));
        }
    }

    /// How far from the pointer a chord is seen, and the share of it that is closest.
    fn passes(&self, [a, b]: [Point; 2]) -> Option<(f64, f64)> {
        let ((from, near), (to, far)) = (self.query.view.look(a)?, self.query.view.look(b)?);
        let step = sub2(to, from);
        let length = dot2(step, step);
        let share = if length > 0. {
            (dot2(sub2(self.screen, from), step) / length).clamp(0., 1.)
        } else {
            0.
        };
        let closest = [from[0] + step[0] * share, from[1] + step[1] * share];
        // Equal steps on the screen are longer in space where the chord is deeper.
        let place = share * near / (share * near + (1. - share) * far);
        Some((squared(closest, self.screen).sqrt(), place))
    }

    fn line(&mut self, line: [Point; 2]) {
        let [a, b] = line;
        let along = sub(b, a);
        if let Some((from, direction)) = self.query.path.line()
            && let Some(meeting) = meeting(line, [from, add(from, direction)], false)
        {
            self.offer(self.query.path.hold(meeting), Kind::Edge, None);
        }
        if let Some((distance, share)) = self.passes(line)
            && distance <= self.query.radius
        {
            self.offer(add(a, scale(along, share)), Kind::Edge, None);
            if self.lines.len() < MOST_NEAR {
                self.lines.push(line);
            }
        }
        if let Some(anchor) = self.query.anchor {
            let share = dot(along, sub(anchor, a)) / dot(along, along);
            if (0. ..=1.).contains(&share) {
                let foot = add(a, scale(along, share));
                self.offer(foot, Kind::Perpendicular, Some([anchor, foot]));
            }
        }
    }

    fn curve(&mut self, [from, to]: &[End; 2], curve: &impl Curve, frame: &Frame) {
        let chord = [from, to].map(|end| frame.place(end.place));
        let Some((distance, _)) = self.passes(chord) else {
            return;
        };
        let bulge = from.bulge * self.query.view.scale(chord[0]).unwrap_or(0.);
        // Evaluated only where the curve can come closer than what is caught already.
        let least = (distance - bulge).max(0.);
        if self.wins(Kind::Edge, least * least)
            && let Some((point, _)) = curve.at(self.closest(curve, from.parameter, to.parameter))
        {
            self.offer(point, Kind::Edge, None);
        }
    }

    /// The parameter seen closest to the pointer, for a part that turns by less than half a turn.
    fn closest(&self, curve: &impl Curve, mut from: f64, mut to: f64) -> f64 {
        // Positive once the point moves away from the pointer.
        let leaves = |t: f64| {
            curve
                .at(t)
                .and_then(|(p, step)| {
                    let motion = self.query.view.motion(p, step)?;
                    Some(dot2(motion, sub2(self.query.view.see(p)?, self.screen)))
                })
                .is_some_and(|slope| slope > 0.)
        };
        if leaves(from) {
            return from;
        }
        if !leaves(to) {
            return to;
        }
        for _ in 0..52 {
            let middle = (from + to) / 2.;
            if leaves(middle) {
                to = middle;
            } else {
                from = middle;
            }
        }
        from
    }

    fn arc(&mut self, arc: Placed) {
        const PARTS: usize = 64;
        let share = |k: usize| k as f64 / PARTS as f64;
        let distance = |k: usize| {
            arc.at(share(k))
                .and_then(|(p, _)| self.query.view.see(p))
                .map_or(f64::INFINITY, |seen| squared(seen, self.screen))
        };
        let nearest = (0..=PARTS)
            .map(|k| (distance(k), k))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0, |(_, k)| k);
        let [from, to] = if arc.sweep.abs() >= FULL_TURN {
            [share(nearest) - share(1), share(nearest) + share(1)]
        } else {
            [
                share(nearest.saturating_sub(1)),
                share((nearest + 1).min(PARTS)),
            ]
        };
        if let Some((point, _)) = arc.at(self.closest(&arc, from, to)) {
            self.offer(point, Kind::Edge, None);
            if self.arcs.len() < MOST_NEAR && self.is_near(point) {
                self.arcs.push(arc);
            }
        }
        if let Some(anchor) = self.query.anchor
            && let Some([x, y]) = arc.frame.within(anchor)
        {
            let (far, near) = (x * x + y * y, arc.radius * arc.radius);
            if far > near + 1e-10 {
                for side in [-1., 1.] {
                    let (k, h) = (near / far, side * arc.radius * (far - near).sqrt() / far);
                    let touch = [k * x - h * y, k * y + h * x];
                    if arc.covers(touch) {
                        let touch = arc.place(touch);
                        self.offer(touch, Kind::Tangent, Some([anchor, touch]));
                    }
                }
            }
        }
    }

    fn is_near(&self, p: Point) -> bool {
        self.query
            .view
            .see(p)
            .is_some_and(|seen| squared(seen, self.screen) <= self.query.radius * self.query.radius)
    }

    fn crossings(&mut self) {
        let (lines, arcs) = (
            std::mem::take(&mut self.lines),
            std::mem::take(&mut self.arcs),
        );
        for (i, a) in lines.iter().enumerate() {
            for b in &lines[i + 1..] {
                if let Some(point) = meeting(*a, *b, true) {
                    self.offer(point, Kind::Intersection, None);
                }
            }
        }
        for (i, arc) in arcs.iter().enumerate() {
            for line in &lines {
                self.arc_and_line(arc, *line);
            }
            for other in &arcs[i + 1..] {
                self.two_arcs(arc, other);
            }
        }
    }

    fn arc_and_line(&mut self, arc: &Placed, line: [Point; 2]) {
        let (Some(from), Some(to)) = (arc.frame.within(line[0]), arc.frame.within(line[1])) else {
            return;
        };
        let step = sub2(to, from);
        let (a, b) = (dot2(step, step), dot2(from, step));
        let left = b * b - a * (dot2(from, from) - arc.radius * arc.radius);
        if a < 1e-16 || left < 0. {
            return;
        }
        for side in [-1., 1.] {
            let share = (-b + side * left.sqrt()) / a;
            let hit = [from[0] + step[0] * share, from[1] + step[1] * share];
            if (0. ..=1.).contains(&share) && arc.covers(hit) {
                self.offer(arc.place(hit), Kind::Intersection, None);
            }
        }
    }

    fn two_arcs(&mut self, a: &Placed, b: &Placed) {
        let Some([x, y]) = a.frame.within(b.frame.origin) else {
            return;
        };
        let apart = x.hypot(y);
        if norm(cross(a.frame.normal(), b.frame.normal())) > 1e-9
            || apart < 1e-9
            || apart > a.radius + b.radius
            || apart < (a.radius - b.radius).abs()
        {
            return;
        }
        let along = (a.radius * a.radius - b.radius * b.radius + apart * apart) / (2. * apart);
        let aside = (a.radius * a.radius - along * along).max(0.).sqrt();
        for side in [-1., 1.] {
            let (s, t) = (along / apart, side * aside / apart);
            let hit = [s * x - t * y, s * y + t * x];
            let point = a.place(hit);
            if a.covers(hit) && b.frame.within(point).is_some_and(|hit| b.covers(hit)) {
                self.offer(point, Kind::Intersection, None);
            }
        }
    }

    /// Places level with the start of the move along each axis.
    fn guides(&mut self) {
        let Some(anchor) = self.query.anchor else {
            return;
        };
        for axis in (0..3).filter(|&k| self.query.grid_axes[k]) {
            let place = with(
                anchor,
                axis,
                rounded(self.query.point[axis], self.query.grid),
            );
            self.offer(place, Kind::Axis, Some([anchor, place]));
        }
    }
}

struct Shifted<'a, C>(&'a C, &'a Frame);

impl<C: Curve> Curve for Shifted<'_, C> {
    fn at(&self, parameter: f64) -> Option<(Point, Point)> {
        let (point, step) = self.0.at(parameter)?;
        let turned = Frame {
            origin: [0.; 3],
            ..*self.1
        };
        Some((self.1.place(point), turned.place(step)))
    }
}

/// Where a segment crosses a line, or a segment when `ends` hold for both.
fn meeting([a, b]: [Point; 2], [c, d]: [Point; 2], ends: bool) -> Option<Point> {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let (uw, vw) = (dot(u, w), dot(v, w));
    let area = uu * vv - uv * uv;
    if area <= 1e-12 * uu * vv {
        return None;
    }
    let t = (uv * vw - vv * uw) / area;
    let s = (uu * vw - uv * uw) / area;
    let on = |share: f64| (-1e-9..=1. + 1e-9).contains(&share);
    if !on(t) || ends && !on(s) {
        return None;
    }
    let hit = add(a, scale(u, t.clamp(0., 1.)));
    (norm(sub(hit, add(c, scale(v, s)))) <= TOUCHING).then_some(hit)
}

#[cfg(test)]
mod tests;
