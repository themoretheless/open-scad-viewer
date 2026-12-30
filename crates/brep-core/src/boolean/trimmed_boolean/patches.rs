//! Bezier pieces of the carriers with bounds on their place and direction.
//! Dividing them until every pair is either apart or crosses transversally
//! finds all sections of two surfaces and all points of a curve on a surface:
//! two graphs over a common plane whose normals differ everywhere in a cell
//! meet there in one arc at most.
use super::contacts::nearest;
use super::*;
use nurbs_core::{curve::Curve, surface::Surface};

pub(super) type Uv = [f64; 2];

mod bent;
use bent::Skirt;

/// Cells of one pair of faces, or of one edge and one face.
const CELLS: usize = 60_000;
/// So many cells are looked at with planes alone.
const EASY: usize = 200;
/// Cells that turn less are told apart by bent walls: those need no long sides.
const WALLED: f64 = 0.4;
/// Largest spread of directions inside a cell that counts as one arc.
const SPREAD: f64 = 0.35;
/// Smallest angle between two normals that is still a crossing.
const CROSSING: f64 = 2e-3;
/// The same for the small cells of two faces that nearly touch.
const GRAZING: f64 = 1e-5;
/// A side this much shorter than the other is not divided for its bend.
const SHORT: f64 = 1e-2;
/// Smallest cell relative to its surface piece.
const DEPTH: usize = 64;

const TOUCHING: &str = "Two faces touch along a line or at a point instead of crossing";

/// Whether a refusal says that two faces have a common point without crossing there.
pub(super) fn is_touching(error: &Error) -> bool {
    error.message.starts_with(TOUCHING)
}

/// Directions around an axis, up to an angle.
#[derive(Clone, Copy)]
struct Cone {
    axis: V3,
    spread: f64,
}

impl Cone {
    /// Vectors below the noise come from a side that is one point.
    fn around(all: &[V3], noise: f64) -> Option<Self> {
        let mut sum = [0.; 3];
        for d in all {
            let length = norm(*d);
            if length > noise {
                sum = add(sum, scale(*d, 1. / length));
            }
        }
        let axis = unit(sum)?;
        let mut spread = 0f64;
        for d in all {
            let length = norm(*d);
            if length > noise {
                spread = spread.max(norm(cross(axis, *d)).atan2(dot(axis, *d)));
            }
        }
        Some(Self { axis, spread })
    }
}

/// A rational Bezier net in homogeneous coordinates.
#[derive(Clone)]
pub(super) struct Patch {
    net: Vec<Vec<[f64; 4]>>,
    pub(super) range: [Uv; 2],
    hull: Vec<V3>,
    normal: Option<Cone>,
    /// How much each derivative turns.
    turns: Uv,
    pub(super) depth: usize,
    /// Size of the undivided piece.
    root: f64,
}

#[derive(Clone)]
pub(super) struct Arc {
    net: Vec<[f64; 4]>,
    pub(super) range: Uv,
    pub(super) hull: Vec<V3>,
    tangent: Option<Cone>,
    pub(super) depth: usize,
}

/// Neighbours share their border: a point closer than this belongs to both.
const BORDER: f64 = 1e-9;

/// The same in parameters, for a side of the given length.
fn slack([a, b]: Uv, length: f64) -> f64 {
    let share = (1e-7 * (b - a)).max(1e-13 * a.abs().max(b.abs()));
    if length > 0. {
        share.max((b - a) * (BORDER / length).min(0.5))
    } else {
        share
    }
}

fn lift(p: &[f64], w: f64) -> [f64; 4] {
    [p[0] * w, p[1] * w, p[2] * w, w]
}

fn drop(p: &[f64; 4]) -> V3 {
    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
}

fn halves(net: &[[f64; 4]]) -> [Vec<[f64; 4]>; 2] {
    let mut row = net.to_vec();
    let (mut first, mut second) = (vec![row[0]], vec![row[row.len() - 1]]);
    while row.len() > 1 {
        row = (row.windows(2))
            .map(|w| std::array::from_fn(|k| 0.5 * (w[0][k] + w[1][k])))
            .collect();
        first.push(row[0]);
        second.push(row[row.len() - 1]);
    }
    second.reverse();
    [first, second]
}

/// Rounding error of a difference of poles.
fn noise<'a>(all: impl Iterator<Item = &'a [f64; 4]>) -> f64 {
    1e-14 * all.fold(0., |m, p| p.iter().fold(m, |m, x| x.abs().max(m)))
}

/// The derivative of a rational curve is a combination with positive factors
/// of the differences of its poles, later minus earlier.
fn differences(rows: &[Vec<[f64; 4]>]) -> Vec<V3> {
    let mut out = Vec::new();
    for i in 0..rows.len() {
        for j in i + 1..rows.len() {
            for k in 0..rows[i].len() {
                for l in k..rows[i].len() {
                    let step = |a: &[f64; 4], b: &[f64; 4]| -> V3 {
                        std::array::from_fn(|x| b[x] * a[3] - a[x] * b[3])
                    };
                    out.push(add(
                        step(&rows[i][k], &rows[j][l]),
                        step(&rows[i][l], &rows[j][k]),
                    ));
                }
            }
        }
    }
    out
}

fn transposed(net: &[Vec<[f64; 4]>]) -> Vec<Vec<[f64; 4]>> {
    (0..net[0].len())
        .map(|j| net.iter().map(|r| r[j]).collect())
        .collect()
}

impl Patch {
    fn new(net: Vec<Vec<[f64; 4]>>, range: [Uv; 2], depth: usize) -> Self {
        let hull = net.iter().flatten().map(drop).collect();
        let noise = noise(net.iter().flatten());
        let along = Cone::around(&differences(&net), noise);
        let across = Cone::around(&differences(&transposed(&net)), noise);
        let normal = along.zip(across).and_then(|(u, v)| {
            let product = cross(u.axis, v.axis);
            let sine = norm(product);
            let slack = u.spread + v.spread + u.spread * v.spread;
            (slack < sine).then(|| Cone {
                axis: scale(product, 1. / sine),
                spread: (slack / sine).asin(),
            })
        });
        let turn = |c: Option<Cone>| c.map_or(std::f64::consts::PI, |c| c.spread);
        let mut out = Self {
            net,
            range,
            hull,
            normal,
            turns: [turn(along), turn(across)],
            depth,
            root: 0.,
        };
        out.root = out.size();
        out
    }

    /// Poles along both sides.
    pub(super) fn poles(&self) -> [usize; 2] {
        [self.net.len(), self.net[0].len()]
    }

    /// Parameters of a grid with the borders.
    pub(super) fn grid(&self, [n, m]: [usize; 2]) -> impl Iterator<Item = Uv> + use<> {
        let [u, v] = self.range;
        let at = |[a, b]: Uv, i: usize, n: usize| a + (b - a) * i as f64 / (n - 1) as f64;
        (0..n * m).map(move |i| [at(u, i / m, n), at(v, i % m, m)])
    }

    /// Corners of the box around the piece.
    pub(super) fn bounds(&self) -> [V3; 2] {
        nodes::around(&self.hull)
    }

    pub(super) fn middle(&self) -> Uv {
        self.range.map(|[a, b]| a.midpoint(b))
    }

    pub(super) fn size(&self) -> f64 {
        let first = self.hull[0];
        self.hull.iter().fold(0., |m, p| dist(first, *p).max(m))
    }

    fn spread(&self) -> f64 {
        self.normal.map_or(std::f64::consts::PI, |n| n.spread)
    }

    /// The point at a share of both sides.
    fn inner(&self, [u, v]: Uv) -> V3 {
        let at = |mut row: Vec<[f64; 4]>, t: f64| {
            while row.len() > 1 {
                row = (row.windows(2))
                    .map(|w| std::array::from_fn(|k| (1. - t) * w[0][k] + t * w[1][k]))
                    .collect();
            }
            row[0]
        };
        drop(&at(self.net.iter().map(|r| at(r.clone(), v)).collect(), u))
    }

    /// Lengths of the two sides.
    fn sides(&self) -> Uv {
        let length = |rows: &[Vec<[f64; 4]>]| {
            let of = |r: &Vec<[f64; 4]>| -> f64 {
                r.windows(2).map(|w| dist(drop(&w[0]), drop(&w[1]))).sum()
            };
            rows.iter().map(of).fold(0., f64::max)
        };
        [length(&transposed(&self.net)), length(&self.net)]
    }

    /// The side along which the surface bends more, unless it is already
    /// short; else the longer one.
    fn unbend(&self) -> [Self; 2] {
        let ([a, b], [u, v]) = (self.turns, self.sides());
        let along = if a > 1.5 * b && u > SHORT * v {
            true
        } else if b > 1.5 * a && v > SHORT * u {
            false
        } else {
            u >= v
        };
        self.halved(along)
    }

    /// Longer side first.
    pub(super) fn split(&self) -> [Self; 2] {
        let [u, v] = self.sides();
        self.halved(u >= v)
    }

    fn halved(&self, along: bool) -> [Self; 2] {
        let turned = transposed(&self.net);
        let [u, v] = self.range;
        let mut out = if along {
            let parts: Vec<_> = turned.iter().map(|r| halves(r)).collect();
            let m = u[0].midpoint(u[1]);
            [(0, [u[0], m]), (1, [m, u[1]])].map(|(i, range)| {
                let rows: Vec<_> = parts.iter().map(|p| p[i].clone()).collect();
                Self::new(transposed(&rows), [range, v], self.depth + 1)
            })
        } else {
            let parts: Vec<_> = self.net.iter().map(|r| halves(r)).collect();
            let m = v[0].midpoint(v[1]);
            [(0, [v[0], m]), (1, [m, v[1]])].map(|(i, range)| {
                let rows = parts.iter().map(|p| p[i].clone()).collect();
                Self::new(rows, [u, range], self.depth + 1)
            })
        };
        for half in &mut out {
            half.root = self.root;
        }
        out
    }

    fn holds(&self, uv: Uv) -> bool {
        let sides = self.sides();
        (0..2).all(|k| {
            let [a, b] = self.range[k];
            let slack = slack(self.range[k], sides[k]);
            (a - slack..=b + slack).contains(&uv[k])
        })
    }
}

impl Arc {
    fn new(net: Vec<[f64; 4]>, range: Uv, depth: usize) -> Self {
        let rows: Vec<_> = net.iter().map(|p| vec![*p]).collect();
        Self {
            hull: net.iter().map(drop).collect(),
            tangent: Cone::around(&differences(&rows), noise(net.iter())),
            net,
            range,
            depth,
        }
    }

    /// The direction across two arcs.
    pub(super) fn across(&self, other: &Self) -> Option<V3> {
        self.tangent
            .zip(other.tangent)
            .and_then(|(a, b)| unit(cross(a.axis, b.axis)))
    }

    /// Whether the directions of two arcs differ everywhere.
    pub(super) fn crosses(&self, other: &Self) -> bool {
        (self.tangent.zip(other.tangent)).is_some_and(|(a, b)| {
            let angle = norm(cross(a.axis, b.axis)).atan2(dot(a.axis, b.axis).abs());
            a.spread.max(b.spread) < SPREAD && angle > a.spread + b.spread + CROSSING
        })
    }

    pub(super) fn reaches(&self, t: f64) -> bool {
        let [a, b] = self.range;
        let slack = slack(self.range, self.size());
        (a - slack..=b + slack).contains(&t)
    }

    pub(super) fn size(&self) -> f64 {
        dist(self.hull[0], self.hull[self.hull.len() - 1])
    }

    pub(super) fn split(&self) -> [Self; 2] {
        let [first, second] = halves(&self.net);
        let [a, b] = self.range;
        let m = a.midpoint(b);
        [
            Self::new(first, [a, m], self.depth + 1),
            Self::new(second, [m, b], self.depth + 1),
        ]
    }
}

/// Whether some direction shows both hulls on different sides.
pub(super) fn divided(p: &[V3], q: &[V3], axes: &[Option<V3>], margin: f64) -> bool {
    let reach = |all: &[V3], axis: V3| {
        all.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| {
            let d = dot(axis, *x);
            [r[0].min(d), r[1].max(d)]
        })
    };
    let fixed = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    fixed
        .into_iter()
        .chain(axes.iter().flatten().copied())
        .any(|axis| {
            let ([a, b], [c, d]) = (reach(p, axis), reach(q, axis));
            b + margin < c || d + margin < a
        })
}

/// Whether a plane passes between two pieces with a margin.
pub(super) fn apart(p: &Patch, q: &Patch, margin: f64) -> bool {
    let axes = [p.normal.map(|n| n.axis), q.normal.map(|n| n.axis)];
    divided(&p.hull, &q.hull, &axes, margin)
}

/// Largest number of box pairs that are compared for one pair of faces.
const PAIRS: usize = 1 << 26;

/// The pieces of two faces whose boxes meet; none when there are too many.
pub(super) fn meeting(
    first: &[[V3; 2]],
    second: &[[V3; 2]],
    margin: f64,
) -> Option<Vec<(usize, usize)>> {
    let meets = |a: &[V3; 2], b: &[V3; 2]| {
        (0..3).all(|k| a[0][k] <= b[1][k] + margin && b[0][k] <= a[1][k] + margin)
    };
    let around = |all: &mut dyn Iterator<Item = &[V3; 2]>| {
        all.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |m, b| {
            [
                std::array::from_fn(|k| m[0][k].min(b[0][k])),
                std::array::from_fn(|k| m[1][k].max(b[1][k])),
            ]
        })
    };
    let near = |all: &[[V3; 2]], whole: [V3; 2]| -> Vec<usize> {
        (0..all.len()).filter(|&i| meets(&all[i], &whole)).collect()
    };
    let left = near(first, around(&mut second.iter()));
    let right = near(second, around(&mut left.iter().map(|&i| &first[i])));
    if left.len().saturating_mul(right.len()) > PAIRS {
        return None;
    }
    let mut out = Vec::new();
    for &i in &left {
        for &j in &right {
            if meets(&first[i], &second[j]) {
                out.push((i, j));
                if out.len() > CELLS {
                    return None;
                }
            }
        }
    }
    Some(out)
}

/// The middle of the box that two hulls have in common.
fn common_middle(p: &[V3], q: &[V3]) -> V3 {
    std::array::from_fn(|k| {
        let reach = |all: &[V3]| {
            (all.iter()).fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| {
                [r[0].min(x[k]), r[1].max(x[k])]
            })
        };
        let ([a, b], [c, d]) = (reach(p), reach(q));
        a.max(c).midpoint(b.min(d))
    })
}

/// The knots inside a range with its ends. A knot next to an end replaces it.
fn stations(knots: &[f64], [low, high]: Uv) -> Vec<f64> {
    let near = 1e-12 * (high - low);
    let snap = |x: f64| {
        (knots.iter().copied())
            .find(|k| (k - x).abs() <= near)
            .unwrap_or(x)
    };
    let (low, high) = (snap(low), snap(high));
    let mut all = vec![low];
    all.extend(knots.iter().copied().filter(|&k| low < k && k < high));
    all.push(high);
    all.dedup();
    all
}

/// The part of a surface over a rectangle, piece by piece.
pub(super) fn patches(surface: &Surface, [u, v]: [Uv; 2]) -> Result<Vec<Patch>> {
    let mut out = Vec::new();
    let rows = stations(&surface.knots_v, v);
    let v = [rows[0], rows[rows.len() - 1]];
    for a in stations(&surface.knots_u, u).windows(2) {
        let column = surface.trim([a[0], a[1], v[0], v[1]])?;
        for b in rows.windows(2) {
            let piece = column.trim([a[0], a[1], b[0], b[1]])?;
            let net: Vec<Vec<_>> = (piece.control_points.iter().zip(&piece.weights))
                .map(|(r, w)| r.iter().zip(w).map(|(p, w)| lift(p, *w)).collect())
                .collect();
            if net.len() != surface.degree_u + 1 || net[0].len() != surface.degree_v + 1 {
                return Err(unsupported("A surface has no Bezier pieces"));
            }
            out.push(Patch::new(net, [[a[0], a[1]], [b[0], b[1]]], 0));
        }
    }
    Ok(out)
}

pub(super) fn arcs(curve: &Curve, range: Uv) -> Result<Vec<Arc>> {
    (stations(&curve.knots, range).windows(2))
        .map(|w| {
            let piece = curve.trim(w[0], w[1])?;
            let net: Vec<_> = (piece.control_points.iter().zip(&piece.weights))
                .map(|(p, w)| lift(p, *w))
                .collect();
            Ok(Arc::new(net, [w[0], w[1]], 0))
        })
        .collect()
}

/// A cell in which two surfaces cross once, with a point of the crossing.
pub(super) struct Cell {
    pub(super) uv: [Uv; 2],
}

/// A point of the section of two surfaces inside two of their cells: the one
/// in the given plane, or the middle of the stretch that both cells share.
fn within(
    carriers: [&Carrier; 2],
    cells: [&Patch; 2],
    (mut start, mut at, along): ([Uv; 2], V3, V3),
) -> Result<Option<[Uv; 2]>> {
    for _ in 0..3 {
        let Some(uv) = Carrier::across(carriers, start, at, along)? else {
            return Ok(None);
        };
        if (0..2).all(|k| cells[k].holds(uv[k])) {
            return Ok(Some(uv));
        }
        let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut from = [0.; 3];
        for k in 0..2 {
            let [p, du, dv] = carriers[k].jet(uv[k])?;
            from = p;
            let (a, b, c) = (dot(du, du), dot(du, dv), dot(dv, dv));
            let (r, s) = (dot(du, along), dot(dv, along));
            let det = a * c - b * b;
            if det <= 0. {
                return Ok(None);
            }
            let speed = [(r * c - s * b) / det, (s * a - r * b) / det];
            for axis in 0..2 {
                let [a, b] = cells[k].range[axis];
                let ends = [a - uv[k][axis], b - uv[k][axis]].map(|d| d / speed[axis]);
                if ends.iter().all(|x| x.is_finite()) {
                    low = low.max(ends[0].min(ends[1]));
                    high = high.min(ends[0].max(ends[1]));
                }
            }
        }
        if low >= high || !low.is_finite() || !high.is_finite() {
            return Ok(None);
        }
        (start, at) = (uv, add(from, scale(along, low.midpoint(high))));
    }
    Ok(None)
}

/// Whether a narrow strip of a surface follows a known edge from end to end. Both surfaces
/// hold the edge, so between them only the width of the strip counts, not its length.
fn beside(strip: &Patch, other: &Patch, common: &[&Curve], height: f64) -> Result<bool> {
    let [u, v] = strip.sides();
    let wide = u.min(v);
    if common.is_empty()
        || wide > 2e-3 * strip.root.min(other.root)
        || wide * (strip.spread() + other.spread()).min(1.) > height
    {
        return Ok(false);
    }
    let along = [0., 0.25, 0.5, 0.75, 1.].map(|t| if u < v { [0.5, t] } else { [t, 0.5] });
    for curve in common {
        let mut follows = true;
        for at in along {
            follows = follows && nearest(curve, strip.inner(at))?.1 <= 2. * wide;
        }
        if follows {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a small cell lies at an edge or at a point of contact that both faces know
/// already and is too flat to hide a section of its own that rises over `height`.
fn known(
    (p, q): (&Patch, &Patch),
    (common, touches): (&[&Curve], &[V3]),
    height: f64,
) -> Result<bool> {
    if beside(p, q, common, height)? || beside(q, p, common, height)? {
        return Ok(true);
    }
    let size = p.size().max(q.size());
    if (common.is_empty() && touches.is_empty())
        || size > 2e-3 * p.root.min(q.root)
        || size * (p.spread() + q.spread()).min(1.) > height
    {
        return Ok(false);
    }
    let at = common_middle(&p.hull, &q.hull);
    let reach = 2. * (p.size() + q.size());
    if touches.iter().any(|t| dist(*t, at) <= reach) {
        return Ok(true);
    }
    for curve in common {
        if nearest(curve, at)?.1 <= reach {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the middle of a tiny piece is outside of its face for certain.
fn outside(site: &Site, piece: &Patch, height: f64) -> bool {
    piece.size() <= 0.16 * height && matches!(site.holds(piece.middle()), Ok(Some(false)))
}

/// The place of a followed section next to a point, sought from places on both faces.
pub(super) type Followed<'a> = &'a dyn Fn([Uv; 2], V3) -> Result<Option<V3>>;

/// Every place where two surfaces meet, one point for each small cell. Cells may be left
/// out along the sections that are followed already.
pub(super) fn crossings(
    [first, second]: [&Site; 2],
    common: (&[&Curve], &[V3]),
    followed: Followed,
    height: f64,
    guard: &mut BudgetGuard,
) -> Result<Vec<Cell>> {
    // A line of contact that runs across the nets of both faces takes many small cells.
    let most = if common.0.is_empty() {
        CELLS
    } else {
        8 * CELLS
    };
    // Faces that bend alike are told apart by bent walls, others that touch along an
    // edge by long narrow strips: what does not get far soon is left to the strips.
    for (walled, most) in [(true, most / 8), (false, most)] {
        let how = (height, walled, most);
        if let Some(found) = searched([first, second], common, followed, how, guard)? {
            return Ok(found);
        }
    }
    Err(unsupported(TOUCHING))
}

/// The crossings, or none when there are too many cells to look at.
fn searched(
    [first, second]: [&Site; 2],
    common: (&[&Curve], &[V3]),
    followed: Followed,
    (height, walled, most): (f64, bool, usize),
    guard: &mut BudgetGuard,
) -> Result<Option<Vec<Cell>>> {
    let pairs = meeting(&first.bounds, &second.bounds, 0.)
        .ok_or_else(|| unsupported("Two faces have too many pieces next to each other"))?;
    let (mut found, mut cells) = (Vec::new(), 0usize);
    let mut open: Vec<(Patch, Patch)> = Vec::new();
    let mut pairs = pairs.into_iter().rev();
    let carriers = [&first.carrier, &second.carrier];
    while let Some((p, q)) = open.pop().or_else(|| {
        let (i, j) = pairs.next()?;
        Some((first.patches[i].clone(), second.patches[j].clone()))
    }) {
        guard.tick()?;
        if apart(&p, &q, 0.) {
            continue;
        }
        let mut bent = true;
        if let (Some(n), Some(m)) = (p.normal, q.normal) {
            let along = cross(n.axis, m.axis);
            let sine = norm(along);
            let angle = sine.atan2(dot(n.axis, m.axis).abs());
            // Where most of the angles are small, a small one counts too.
            let least = if walled && cells > EASY {
                GRAZING
            } else {
                CROSSING
            };
            if n.spread.max(m.spread) < SPREAD && angle > n.spread + m.spread + least {
                bent = false;
                let start = [p.middle(), q.middle()];
                let (at, along) = (common_middle(&p.hull, &q.hull), scale(along, 1. / sine));
                if let Some(uv) = within(carriers, [&p, &q], (start, at, along))? {
                    found.push(Cell { uv });
                    continue;
                }
            }
        }
        // Pieces that share no more than a corner stay together however small they are. A
        // section that only passes there goes on in the cells beside them.
        let corner = !bent && p.size().max(q.size()) <= 0.16 * height;
        if corner || known((&p, &q), common, height)? {
            continue;
        }
        if outside(first, &p, height) || outside(second, &q, height) {
            continue;
        }
        // Surfaces that touch go on touching beyond their faces.
        if bent && (first.lacks(p.range)? || second.lacks(q.range)?) {
            continue;
        }
        cells += 1;
        // The dearer look only where the plain one gets nowhere.
        let wall = (bent && walled && cells > EASY)
            .then(|| bent::wall(&p, &q))
            .flatten();
        let thin = wall.as_ref().is_some_and(|w| w.layer <= height);
        if wall.is_some_and(|w| w.between) {
            continue;
        }
        // A section in so thin a layer is as good as the one that passes there, which often
        // runs between two cells.
        if thin && p.size().max(q.size()) <= 2e-3 * p.root.min(q.root) {
            let at = common_middle(&p.hull, &q.hull);
            if let Some(there) = followed([p.middle(), q.middle()], at)?
                && dist(there, at) <= p.size() + q.size()
            {
                continue;
            }
        }
        if thin && let Some(skirt) = bent::skirt(&p, &q, common.0)? {
            if let Skirt::Halves(parts) = skirt {
                open.extend(parts);
            }
            continue;
        }
        if cells > most || p.depth.max(q.depth) > DEPTH {
            return Ok(None);
        }
        let larger = p.size() >= q.size();
        // Beside an edge that both know, a strip gets narrow before it gets short.
        let walls = walled && cells > EASY && p.spread().max(q.spread()) < WALLED;
        let round = |x: &Patch| {
            let [u, v] = x.sides();
            x.spread() > CROSSING || (!common.0.is_empty() && u.min(v) * x.spread() > 0.5 * height)
        };
        if bent && !walls && (round(&p) || round(&q)) {
            if p.spread() > q.spread() || (larger && p.spread() == q.spread()) {
                open.extend(p.unbend().map(|p| (p, q.clone())));
            } else {
                open.extend(q.unbend().map(|q| (p.clone(), q)));
            }
        } else if larger {
            open.extend(p.split().map(|p| (p, q.clone())));
        } else {
            open.extend(q.split().map(|q| (p.clone(), q)));
        }
    }
    Ok(Some(found))
}

/// Whether two small pieces of edges lie at one of the points where the edges are known
/// to meet, and are too flat to hide a crossing of their own that rises over `height`.
pub(super) fn meeting_there(x: &Arc, y: &Arc, ends: &[V3], height: f64) -> bool {
    let size = x.size().max(y.size());
    let bend = [x, y].map(|a| a.tangent.map_or(f64::INFINITY, |t| t.spread));
    if size * (bend[0] + bend[1]).min(1.) > height {
        return false;
    }
    let at = common_middle(&x.hull, &y.hull);
    (ends.iter()).any(|p| dist(*p, at) <= 2. * (x.size() + y.size()))
}

/// Whether a small piece of an edge lies at a point where it meets the boundary of the
/// face, and is too flat to hide a crossing that rises over `height`.
fn touching(arc: &Arc, patch: &Patch, ends: &[V3], height: f64) -> bool {
    let size = arc.size().max(patch.size());
    let bend = arc.tangent.map_or(f64::INFINITY, |t| t.spread)
        + patch.normal.map_or(f64::INFINITY, |n| n.spread);
    if size > 2e-3 * patch.root || size * bend.min(1.) > height {
        return false;
    }
    let at = common_middle(&arc.hull, &patch.hull);
    (ends.iter()).any(|p| dist(*p, at) <= 2. * (arc.size() + patch.size()))
}

/// Every point of a curve on a surface: curve and surface parameters. The curve meets
/// the boundary of the face at the points `ends`, where it may touch the surface.
pub(super) fn piercings(
    (curve, range): (&Curve, Uv),
    site: &Site,
    (ends, height): (&[V3], f64),
    guard: &mut BudgetGuard,
) -> Result<Vec<(f64, Uv)>> {
    let arcs = arcs(curve, range)?;
    let boxes: Vec<[V3; 2]> = arcs.iter().map(|a| nodes::around(&a.hull)).collect();
    let pairs = meeting(&boxes, &site.bounds, 0.)
        .ok_or_else(|| unsupported("An edge has too many pieces next to a face"))?;
    let mut open: Vec<(Arc, Patch)> = Vec::new();
    let mut pairs = pairs.into_iter().rev();
    let carrier = &site.carrier;
    let (mut found, mut cells): (Vec<(f64, Uv)>, _) = (Vec::new(), 0usize);
    let same = 1e-9 * (range[1] - range[0]);
    while let Some((arc, patch)) = open.pop().or_else(|| {
        let (i, j) = pairs.next()?;
        Some((arcs[i].clone(), site.patches[j].clone()))
    }) {
        guard.tick()?;
        let axes = [patch.normal.map(|n| n.axis), arc.tangent.map(|t| t.axis)];
        if divided(&arc.hull, &patch.hull, &axes, 0.) {
            continue;
        }
        cells += 1;
        if cells > CELLS / 8 || arc.depth.max(patch.depth) > DEPTH {
            return Err(unsupported("An edge touches a face instead of crossing it"));
        }
        if let (Some(t), Some(n)) = (arc.tangent, patch.normal) {
            let height = dot(t.axis, n.axis).abs().min(1.).asin();
            let least = if cells > EASY { GRAZING } else { CROSSING };
            if t.spread.max(n.spread) < SPREAD && height > t.spread + n.spread + least {
                let start = (arc.range[0].midpoint(arc.range[1]), patch.middle());
                if let Some((t, uv)) = carrier.pierced(curve, start)?
                    && arc.reaches(t)
                    && patch.holds(uv)
                {
                    if !found.iter().any(|(s, _)| (s - t).abs() <= same) {
                        found.push((t, uv));
                    }
                    continue;
                }
            }
        }
        if touching(&arc, &patch, ends, height) || outside(site, &patch, height) {
            continue;
        }
        if arc.size() >= patch.size() {
            open.extend(arc.split().map(|a| (a, patch.clone())));
        } else {
            open.extend(patch.split().map(|p| (arc.clone(), p)));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(found)
}
