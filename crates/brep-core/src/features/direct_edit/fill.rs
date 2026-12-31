//! Fill a hole of a shell with one face, whatever the number of its sides.
//! The face is the height of a plate over a plane, so its edges have the same
//! places in the plane as the edges of the hole and it cannot fold. Where the
//! neighbours allow it, it goes on smoothly from them.
use super::*;
use crate::boolean::trimmed_boolean::edge_finish::stands_free;
use crate::healing::edge_sew::use_table;
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use plate::{Hold, Plate};

mod outline;
mod plate;
mod refaced;

use outline::{Look, Outline, Side, inside, lies, outlines, together};
pub use refaced::reface;

type V3 = [f64; 3];
type Uv = [f64; 2];

/// Cells of the first grid along each side.
const CELLS: usize = 12;
/// Cells that show the shape between the edges.
const SHAPE: usize = 24;
/// Most cells along one side.
const MOST: usize = 90;
/// Cells after which a tolerance of `FINE` will do.
const ENOUGH: usize = 36;
const FINE: f64 = 2e-6;
/// Work to find out which way a closed shell looks.
const VOLUME_CELLS: usize = 12_000_000;
/// Conditions in one cell along an edge.
const DENSE: f64 = 5.;
/// Room around the outline, as a part of its size.
const ROOM: f64 = 0.06;
/// Part of the tolerance that the face is brought within of its edges, and the part
/// that will do where a finer grid is not worth it.
const OFF: f64 = 0.2;
const KEPT: f64 = 0.6;
/// Farthest that a face with sharp and one with smooth edges may rise over them or sink
/// under them, as a part of its size.
const SWELL: [f64; 2] = [0.25, 0.5];
/// Places along a side at which the finished face is measured.
const MEASURED: usize = 160;
/// Angle at which two neighbours at a corner of the hole still count as smooth.
const EVEN: f64 = 0.2 * std::f64::consts::PI / 180.;
/// Least share of the way of an edge that is seen in the plane, and of the
/// normals of the neighbours that look out of it.
const STEEP: f64 = 0.15;
/// Mean normal along its edge from which on a sheet counts as open to one side only.
const FLAT: f64 = 0.7;
const LOOKS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillJoin {
    /// Smooth where all neighbours allow it, with sharp edges otherwise.
    Best,
    Smooth,
    Sharp,
}

#[derive(Clone, Copy, Debug)]
pub struct FillOptions {
    pub join: FillJoin,
    /// Largest angle that may stay between a smooth face and its neighbours.
    pub max_angle_rad: f64,
    /// The tolerance of the model may grow up to this when a face cannot be
    /// brought closer to the edges.
    pub max_tolerance_mm: f64,
}

#[derive(Clone, Debug)]
pub struct FilledHole {
    pub edges: Vec<crate::TopoId>,
    pub face: crate::TopoId,
    pub smooth: bool,
    /// Largest distance from the edges, at the places that were looked at.
    pub off_mm: f64,
    /// Largest angle to a neighbour there; none with sharp edges.
    pub angle_rad: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SkippedHole {
    pub edges: Vec<crate::TopoId>,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct FillReport {
    pub model: Model,
    pub filled: Vec<FilledHole>,
    pub skipped: Vec<SkippedHole>,
    /// Tolerance of the model, larger than before when a face needed it.
    pub tolerance_mm: f64,
    /// Why a single closed shell did not become a body.
    pub not_solid: Option<String>,
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 1e-300 && n.is_finite()).then(|| mul(a, 1. / n))
}
fn angle(a: V3, b: V3) -> f64 {
    norm(cross(a, b)).atan2(dot(a, b))
}
fn at(p: &[f64]) -> V3 {
    [p[0], p[1], p[2]]
}

/// The plane of a hole: its origin, two axes in it and the way out of the shell.
struct Frame {
    origin: V3,
    axes: [V3; 3],
    size: Uv,
}

impl Frame {
    fn new(looks: &[Look], normal: V3) -> Option<Self> {
        let z = unit(normal)?;
        let far = |a: &&Look, b: &&Look| {
            let flat = |l: &Look| norm(cross(z, sub(l.point, looks[0].point)));
            flat(a).total_cmp(&flat(b))
        };
        let way = sub(looks.iter().max_by(far)?.point, looks[0].point);
        let x = unit(sub(way, mul(z, dot(way, z))))?;
        let y = cross(z, x);
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for look in looks {
            for (k, axis) in [x, y].into_iter().enumerate() {
                let s = dot(axis, look.point);
                (low[k], high[k]) = (low[k].min(s), high[k].max(s));
            }
        }
        let room = ROOM * (high[0] - low[0]).max(high[1] - low[1]);
        let size = [0, 1].map(|k| high[k] - low[k] + 2. * room);
        let level = looks.iter().map(|l| dot(z, l.point)).sum::<f64>() / looks.len() as f64;
        let origin = add(
            add(mul(x, low[0] - room), mul(y, low[1] - room)),
            mul(z, level),
        );
        (room > 0. && room.is_finite()).then_some(Self {
            origin,
            axes: [x, y, z],
            size,
        })
    }

    fn unit(&self) -> f64 {
        self.size[0].max(self.size[1])
    }

    /// Place in the plane and the height over it, for the longer side as one.
    fn place(&self, p: V3) -> (Uv, f64) {
        let d = mul(sub(p, self.origin), 1. / self.unit());
        let [x, y, z] = self.axes.map(|a| dot(a, d));
        ([x, y], z)
    }

    /// What the plate keeps under one place of the outline.
    fn hold(&self, look: &Look, smooth: bool) -> Option<Hold> {
        let (at, height) = self.place(look.point);
        let [x, y, z] = self.axes.map(|a| dot(a, look.along));
        let flat = x.hypot(y);
        if flat <= STEEP * flat.hypot(z) {
            return None;
        }
        let slope = if smooth {
            let [a, b, c] = self
                .axes
                .map(|axis| dot(axis, look.normal.unwrap_or([0.; 3])));
            if c < STEEP {
                return None;
            }
            // Across the outline; along it the heights say it already.
            let way = [-y / flat, x / flat];
            Some((way, -(a * way[0] + b * way[1]) / c))
        } else {
            None
        };
        Some(Hold { at, height, slope })
    }
}

/// A surface over the plane with its distance and angle from the outline.
struct Skin {
    frame: Frame,
    surface: Surface,
    off: f64,
    tolerance: f64,
    turn: Option<f64>,
}

struct Limits {
    tolerance: f64,
    loosest: f64,
    angle: f64,
    /// Whether the outer edge of a sheet may be closed as well.
    outer: bool,
}

fn skin(
    rings: &[Vec<Side<'_>>],
    smooth: bool,
    limits: &Limits,
    guard: &mut BudgetGuard,
) -> Result<Skin> {
    let mut looks = Vec::new();
    // Where one side ends and the next one starts.
    let mut corners = Vec::new();
    for ring in rings {
        for (i, side) in ring.iter().enumerate() {
            for i in 0..LOOKS {
                looks.push(side.look(i as f64 / LOOKS as f64)?);
            }
            corners.push([side.look(1.)?, ring[(i + 1) % ring.len()].look(0.)?]);
        }
    }
    let first = LOOKS * rings[0].len();
    let sum = |f: &dyn Fn(usize) -> V3| (0..looks.len()).fold([0.; 3], |m, i| add(m, f(i)));
    // Twice the area of the outline, seen from the way it runs round.
    let round = sum(&|i| {
        if i >= first {
            return [0.; 3];
        }
        let next = looks[(i + 1) % first].point;
        cross(
            sub(looks[i].point, looks[0].point),
            sub(next, looks[0].point),
        )
    });
    let normals = sum(&|i| looks[i].normal.unwrap_or([0.; 3]));
    let even = mul(normals, 1. / looks.len() as f64);
    if smooth {
        if looks.iter().any(|l| l.normal.is_none()) {
            return Err(unsupported("A neighbour of the hole has no tangent plane"));
        }
        for corner in &corners {
            let [Some(a), Some(b)] = corner.each_ref().map(|l| l.normal) else {
                return Err(unsupported("A neighbour of the hole has no tangent plane"));
            };
            if angle(a, b) > EVEN {
                return Err(unsupported(
                    "The neighbours meet at an angle in a corner of the hole, so no face can go on smoothly from both",
                ));
            }
        }
    }
    // The outer edge of a sheet runs the other way round than a hole in it.
    if (smooth || !limits.outer) && norm(even) > FLAT && dot(round, even) < 0. {
        return Err(unsupported(
            "This is the outer edge of the surface, not a hole in it",
        ));
    }
    let steep = || {
        unsupported(
            "The hole bends too much for one face: an edge or a neighbour stands nearly upright to its plane",
        )
    };
    if smooth && norm(even) < STEEP {
        return Err(steep());
    }
    let frame = Frame::new(&looks, if smooth { normals } else { round })
        .ok_or_else(|| unsupported("The edges of the hole enclose no area"))?;
    let mut rest = looks.iter().map(|l| frame.place(l.point));
    let mut span = [f64::INFINITY, f64::NEG_INFINITY];
    let places: Vec<Vec<Uv>> = (rings.iter())
        .map(|ring| {
            (rest.by_ref().take(LOOKS * ring.len()))
                .map(|(uv, height)| {
                    span = [span[0].min(height), span[1].max(height)];
                    uv
                })
                .collect()
        })
        .collect();
    if !lies(&places) {
        return Err(unsupported(
            "The edges of the hole overlap when looked at squarely, so one face cannot cover them",
        ));
    }
    for corner in &corners {
        // Both edges of a corner lie in the tangent plane there.
        let [a, b] = corner.each_ref().map(|l| unit(l.along));
        let across = a.zip(b).map_or([0.; 3], |(a, b)| cross(a, b));
        if dot(across, frame.axes[2]).abs() < STEEP * norm(across) && norm(across) > EVEN {
            return Err(steep());
        }
    }
    let unit = frame.unit();
    let flat = looks.iter().all(|l| {
        let level = |n: V3| norm(cross(n, frame.axes[2])) <= 1e-9;
        (frame.place(l.point).1 * unit).abs() <= 1e-3 * limits.tolerance
            && (!smooth || l.normal.is_some_and(level))
    });
    let extent = frame.size.map(|s| s / unit);
    let mut knots = extent.map(|b| {
        let cells = ((CELLS as f64 * b).ceil() as usize).max(3);
        let inner = (0..=cells).map(|i| {
            if i == cells {
                b
            } else {
                b * i as f64 / cells as f64
            }
        });
        [vec![0.; 3], inner.collect(), vec![b; 3]].concat()
    });
    let above = |x: f64| if smooth { x } else { f64::INFINITY };
    // Smooth faces are asked for more than they may keep in the end.
    let goal = [OFF * limits.tolerance / unit, above(0.02 * limits.angle)];
    let smooth_left = |turn: f64| smooth && turn > 0.1 * limits.angle;
    let mut best: Option<([f64; 2], Plate)> = None;
    loop {
        guard.tick()?;
        let cell = |uv: Uv| -> Uv {
            [0, 1].map(|k| {
                let i = knots[k]
                    .partition_point(|x| *x <= uv[k])
                    .clamp(4, knots[k].len() - 4);
                knots[k][i] - knots[k][i - 1]
            })
        };
        // Places close enough for the cells that they lie in, and others between them.
        let (mut holds, mut tests) = (Vec::new(), Vec::new());
        for side in rings.iter().flatten() {
            let hold =
                |s: f64| -> Result<Hold> { frame.hold(&side.look(s)?, smooth).ok_or_else(steep) };
            let mut open: Vec<[f64; 2]> = (0..8)
                .rev()
                .map(|i| [i as f64 / 8., (i + 1) as f64 / 8.])
                .collect();
            while let Some([a, b]) = open.pop() {
                guard.tick()?;
                let middle = a.midpoint(b);
                let (from, to) = (hold(a)?, hold(b)?);
                let cell = cell(from.at);
                let wide = (0..2).any(|k| (to.at[k] - from.at[k]).abs() * DENSE > cell[k]);
                if wide && b - a > 1e-6 {
                    open.extend([[middle, b], [a, middle]]);
                    continue;
                }
                for s in [0.31, 0.69] {
                    tests.push(hold(a + s * (b - a))?);
                }
                holds.push(from);
                if b == 1. {
                    holds.push(to);
                }
            }
        }
        let plate = Plate::solve(knots.clone(), &holds, guard)?;
        let misses: Vec<(Uv, [f64; 2])> = (holds.iter().chain(&tests))
            .map(|h| (h.at, miss(&plate, h)))
            .collect();
        let most = misses
            .iter()
            .fold([0f64; 2], |m, x| [m[0].max(x.1[0]), m[1].max(x.1[1])]);
        let rank = |m: [f64; 2]| (m[0] / goal[0]).max(m[1] / goal[1]);
        let better = best.as_ref().is_none_or(|b| rank(most) < rank(b.0));
        // The worst cells are halved first.
        let mut marks = [BTreeSet::new(), BTreeSet::new()];
        for (uv, m) in &misses {
            if rank(*m) > 1f64.max(0.1 * rank(most)) {
                for k in 0..2 {
                    marks[k].insert(
                        knots[k]
                            .partition_point(|x| *x <= uv[k])
                            .clamp(4, knots[k].len() - 4),
                    );
                }
            }
        }
        if better {
            best = Some((most, plate));
        }
        let coarse = |k: &Vec<f64>| k.len() < SHAPE + 7;
        if marks.iter().all(BTreeSet::is_empty) && !flat && knots.iter().all(coarse) {
            // The edges are met, but the shape between them has not settled.
            for k in 0..2 {
                marks[k].extend(4..=knots[k].len() - 4);
            }
        }
        let mut full = marks.iter().all(BTreeSet::is_empty) || flat;
        // A finer grid makes every later operation on the face slower.
        full |= !smooth_left(most[1])
            && most[0] * unit <= KEPT * limits.loosest.min(FINE)
            && knots.iter().any(|k| k.len() > ENOUGH + 7);
        for k in 0..2 {
            full |= knots[k].len() + marks[k].len() > MOST + 7;
        }
        if full {
            break;
        }
        for (knots, marks) in knots.iter_mut().zip(marks) {
            let new: Vec<f64> = marks
                .into_iter()
                .map(|i| knots[i - 1].midpoint(knots[i]))
                .collect();
            knots.extend(new);
            knots.sort_by(f64::total_cmp);
        }
    }
    let (_, plate) = best.ok_or_else(|| unsupported("The hole has no outline"))?;
    let [mut off, mut turn] = [0f64; 2];
    for side in rings.iter().flatten() {
        // Closer to each other at the corners, where the last bends are left.
        let even = (0..=MEASURED).map(|i| i as f64 / MEASURED as f64);
        let even = even.map(|x| 0.5 - 0.5 * (std::f64::consts::PI * x).cos());
        let near = (28..80).map(|i| (-0.25 * i as f64).exp2());
        for s in even.chain(near.flat_map(|s| [s, 1. - s])) {
            guard.tick()?;
            let [o, t] = miss(
                &plate,
                &frame.hold(&side.look(s)?, smooth).ok_or_else(steep)?,
            );
            (off, turn) = (off.max(o), turn.max(t));
        }
    }
    let off = off * unit;
    let tolerance = limits.tolerance.max(off / KEPT);
    if tolerance > limits.loosest {
        return Err(unsupported(format!(
            "The new face stays {off:.1e} mm off an edge of the hole; with a tolerance of {:.1e} mm it may be {:.1e} mm off",
            limits.loosest,
            KEPT * limits.loosest
        )));
    }
    if !flat && swell(&plate, &places, span) > SWELL[usize::from(smooth)] {
        return Err(unsupported(
            "The new face would swell far beyond the edges that hold it",
        ));
    }
    if smooth && turn > limits.angle {
        return Err(unsupported(format!(
            "The new face keeps an angle of {:.3} degrees to a neighbour",
            turn.to_degrees()
        )));
    }
    Ok(Skin {
        surface: surface(&frame, &plate, flat)?,
        frame,
        off,
        tolerance,
        turn: smooth.then_some(turn),
    })
}

/// How far the plate is from a condition, and the angle to it.
fn miss(plate: &Plate, hold: &Hold) -> [f64; 2] {
    let [height, u, v] = plate.at(hold.at);
    let turn = hold.slope.map_or(0., |(way, slope)| {
        (u * way[0] + v * way[1]).atan() - slope.atan()
    });
    [(height - hold.height).abs(), turn.abs()]
}

/// How far the plate rises over the heights of its edges or sinks under them.
fn swell(plate: &Plate, rings: &[Vec<Uv>], [low, high]: Uv) -> f64 {
    const STEPS: usize = 40;
    let ends = plate.knots.each_ref().map(|k| k[k.len() - 1]);
    let mut most = 0f64;
    for i in 1..STEPS * STEPS {
        let share = [i / STEPS, i % STEPS].map(|n| n as f64 / STEPS as f64);
        let uv = [ends[0] * share[0], ends[1] * share[1]];
        if (rings.iter().enumerate()).all(|(r, ring)| inside(ring, uv) == (r == 0)) {
            let height = plate.at(uv)[0];
            most = most.max(height - high).max(low - height);
        }
    }
    most
}

/// The plate as a surface over [0, 1] in both directions.
fn surface(frame: &Frame, plate: &Plate, flat: bool) -> Result<Surface> {
    let unit = frame.unit();
    let point = |x: f64, y: f64, z: f64| {
        let [a, b, c] = frame.axes;
        add(
            frame.origin,
            mul(add(add(mul(a, x), mul(b, y)), mul(c, z)), unit),
        )
        .to_vec()
    };
    let ends = plate.knots.each_ref().map(|k| k[k.len() - 1]);
    let (degree, knots, control_points) = if flat {
        let line = vec![0., 0., 1., 1.];
        let rows = [0., ends[0]].map(|x| vec![point(x, 0., 0.), point(x, ends[1], 0.)]);
        (1, [line.clone(), line], rows.to_vec())
    } else {
        let knots = [0, 1].map(|k| {
            plate.knots[k]
                .iter()
                .map(|x| x / ends[k])
                .collect::<Vec<_>>()
        });
        let middle = |k: usize, i: usize| plate.knots[k][i + 1..i + 4].iter().sum::<f64>() / 3.;
        let across = plate.knots[1].len() - 4;
        let rows = (plate.heights.chunks(across).enumerate())
            .map(|(i, row)| {
                let line = row.iter().enumerate();
                line.map(|(j, h)| point(middle(0, i), middle(1, j), *h))
                    .collect()
            })
            .collect();
        (3, knots, rows)
    };
    let weights = control_points
        .iter()
        .map(|r: &Vec<Vec<f64>>| vec![1.; r.len()])
        .collect();
    let [knots_u, knots_v] = knots;
    let surface = Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u,
        knots_v,
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

/// The model with one more face in the hole, which joins the shells of its edges to the
/// first of them.
fn with_face(
    source: &Model,
    shells: &BTreeSet<usize>,
    rings: &[Vec<Side<'_>>],
    skin: &Skin,
) -> Result<Model> {
    let [x, y, _] = skin.frame.axes;
    let [a, b] = skin.frame.size;
    let mut model = source.clone();
    for ring in rings {
        let mut coedges = Vec::new();
        for side in ring {
            let mut line = curve_to_uv(side.curve, skin.frame.origin, x, y, a, b)?;
            if side.against {
                line = line.reverse()?;
            }
            coedges.push(brep_topology::Coedge::new(side.edge, side.against, line));
        }
        model.loops.push(brep_topology::Loop { coedges });
    }
    model.tolerance_mm = model.tolerance_mm.max(skin.tolerance);
    let first = source.loops.len();
    let holes = (first + 1..model.loops.len()).collect();
    model.faces.push(brep_topology::Face {
        surface: skin.surface.clone(),
        outer: first,
        holes,
    });
    let mut own = shells.iter().copied();
    let shell = own.next().unwrap_or(0);
    for other in own.rev() {
        let faces = model.shells.remove(other).faces;
        model.1.shells.remove(other);
        model.shells[shell].faces.extend(faces);
        for body in &mut model.bodies {
            for s in std::iter::once(&mut body.outer_shell).chain(&mut body.inner_shells) {
                *s -= usize::from(*s > other);
            }
        }
    }
    model.shells[shell].faces.push(brep_topology::FaceUse {
        face: source.faces.len(),
        reversed: false,
    });
    let open = (use_table(&model)?.iter().zip(&model.edges))
        .any(|(uses, edge)| !edge.degenerate && uses.len() == 1 && uses[0].shell == shell);
    model.shells[shell].closed = !open;
    model.inherit_topology_ids(&[source]);
    Ok(model)
}

/// Which holes to fill, and how to treat them.
#[derive(Default)]
struct Wanted<'a> {
    edges: Option<&'a [usize]>,
    /// Whether the outer edge of a sheet may be closed as well.
    outer: bool,
    /// Whether pieces of the shell may hang together in a corner only, or not at all,
    /// until all holes are filled.
    loose: bool,
    /// Regions of faces that were around these edges.
    regions: Option<&'a BTreeMap<usize, usize>>,
    /// Whether one face covers all outlines of a region.
    round: bool,
}

/// Fill the holes of all shells, or only those whose edges are picked.
pub fn fill_holes(
    source: &Model,
    picked: Option<&[usize]>,
    options: FillOptions,
    budget: &Budget,
) -> Result<FillReport> {
    if let Some(picked) = picked {
        let table = use_table(source)?;
        let open = |e: &usize| table[*e].len() == 1 && !source.edges[*e].degenerate;
        if picked.iter().any(|e| *e >= table.len()) || !picked.iter().any(open) {
            return Err(error(
                SUPPRESS_INVALID,
                "Choose open edges of a surface; the others already have a face on both sides",
            ));
        }
    }
    let wanted = Wanted {
        edges: picked,
        outer: picked.is_some(),
        ..Wanted::default()
    };
    let mut report = fill_open(source, &wanted, options, budget)?;
    (report.model, report.not_solid) = gaps::solidify(report.model, VOLUME_CELLS)?;
    Ok(report)
}

fn fill_open(
    source: &Model,
    wanted: &Wanted<'_>,
    options: FillOptions,
    budget: &Budget,
) -> Result<FillReport> {
    if !(options.max_angle_rad > 0. && options.max_angle_rad <= 0.2) {
        return Err(error(
            SUPPRESS_INVALID,
            "The largest angle must be above 0 and at most 0.2 radians",
        ));
    }
    if !(options.max_tolerance_mm > 0. && options.max_tolerance_mm <= 1e-2) {
        return Err(error(
            SUPPRESS_INVALID,
            "The tolerance must be above 0 and at most 0.01 mm",
        ));
    }
    if !wanted.loose {
        source.validate()?;
    }
    let mut guard = budget.guard("fill-holes");
    let mut model = source.clone();
    let (mut filled, mut skipped) = (Vec::new(), Vec::new());
    let table = use_table(source)?;
    let found = together(source, outlines(source, wanted)?, wanted)?;
    // Where the shells of the source are now.
    let mut now: Vec<usize> = (0..source.shells.len()).collect();
    for Outline {
        shell: _,
        others,
        rings,
        whole,
    } in found
    {
        let edges: Vec<crate::TopoId> = (rings.iter().flatten())
            .map(|e| source.1.edges[*e])
            .collect();
        if !whole {
            let reason =
                "These edges do not make one closed outline, or two holes meet in a corner";
            skipped.push(SkippedHole {
                edges,
                reason: reason.into(),
            });
            continue;
        }
        let rings: Vec<Vec<Side<'_>>> = (rings.iter())
            .map(|ring| ring.iter().map(|e| Side::of(source, &table, *e)).collect())
            .collect();
        let limits = Limits {
            tolerance: source.tolerance_mm,
            loosest: options.max_tolerance_mm.max(source.tolerance_mm),
            angle: options.max_angle_rad,
            outer: wanted.outer,
        };
        let shells: BTreeSet<usize> = others.iter().map(|s| now[*s]).collect();
        let mut done = None;
        for smooth in [true, false] {
            let asked = match options.join {
                FillJoin::Best => true,
                FillJoin::Smooth => smooth,
                FillJoin::Sharp => !smooth,
            };
            if !asked || matches!(done, Some(Ok(_))) {
                continue;
            }
            let made = skin(&rings, smooth, &limits, &mut guard).and_then(|skin| {
                let next = with_face(&model, &shells, &rings, &skin)?;
                if !wanted.loose {
                    next.validate()?;
                }
                if stands_free(&next, model.faces.len(), &mut guard)? {
                    return Ok((next, skin));
                }
                Err(unsupported(
                    "The new face would run through another part of the model",
                ))
            });
            match made {
                Err(e) if e.code == "BREP_RESOURCE_LIMIT" => return Err(e),
                made => done = Some(made),
            }
        }
        match done {
            Some(Ok((next, skin))) => {
                model = next;
                let first = shells.first().copied().unwrap_or(0);
                for s in &mut now {
                    let own = if shells.contains(s) { first } else { *s };
                    *s = own - shells.range(..own).filter(|o| **o != first).count();
                }
                filled.push(FilledHole {
                    edges,
                    face: model.1.faces[model.faces.len() - 1],
                    smooth: skin.turn.is_some(),
                    off_mm: skin.off,
                    angle_rad: skin.turn,
                });
            }
            Some(Err(e)) => skipped.push(SkippedHole {
                edges,
                reason: e.message,
            }),
            None => {}
        }
    }
    Ok(FillReport {
        tolerance_mm: model.tolerance_mm,
        model,
        filled,
        skipped,
        not_solid: None,
    })
}
