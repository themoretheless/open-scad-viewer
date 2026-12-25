//! Two-sided deviation of one curved face from its emitted parameter mesh.
//!
//! Let `Ω` be the chart region bounded by the pcurves and `P` the region of the
//! parameter mesh. Every parameter triangle is stored with corners `q_i` near
//! `S(p_i)`, so over it the stored triangle stays within the interpolation bound
//! plus the largest `|q_i - S(p_i)|`. What is left is the difference of the two
//! regions.
//!
//! The triangles are consistently oriented and their boundary chain is exactly
//! the sequence of chords between consecutive edge samples, so a point is
//! covered iff its winding number about those chords is not zero. Replacing one
//! chord by the piece of pcurve above it changes the winding number only
//! inside the convex hull of that piece. `Ω` and `P` thus differ only inside
//! these hulls:
//!
//! * a surface point of a hull that no triangle covers is compared with a chord
//!   point, whose stored image belongs to the mesh;
//! * a mesh point of a hull outside `Ω` is enclosed by the piece and its chord.
//!   A line through it in either axis direction meets the chord at most once,
//!   so it meets the piece on one of its sides, no farther than the hull is wide.
//!
//! Both steps are multiplied by the first derivative bound over the hull.
use super::*;
use nurbs_core::surface_chord_bound::{creased_cell_bounds, point_distance};

type Uv = [f64; 2];

pub(super) fn face_deviation(
    model: &brep_core::Model,
    face: &brep_core::Face,
    mut mesh: FaceMesh,
    boundary: &FaceBoundary,
    registry: &EdgeSamplingRegistry,
    floor: f64,
) -> Result<f64> {
    let surface = &face.surface;
    let sampler = nurbs_core::surface::SurfaceRefSampler::new(surface)?;
    let points = mesh
        .uv
        .iter()
        .zip(&mesh.shared)
        .map(|(uv, shared)| match shared {
            Some(index) => registry.mesh.point(*index),
            None => sampler.point(uv[0], uv[1]),
        })
        .collect::<Result<Vec<_>>>()?;
    let poles = pole_vertices(model, face);
    if !poles.is_empty() {
        let shared = mesh.shared.clone();
        turn_pole_chords(&mut mesh, &points, |i| shared[i].is_some_and(|p| poles.contains(&p)));
    }
    let slivers = if rectangular_trim_domain(model, face)?.is_some() {
        // The grid fills the rectangle; a triangle dropped at a pole shares its cell with a kept one.
        0.
    } else {
        sliver_deviation(model, face, &mesh, boundary, registry)?
    };
    let shift = mesh
        .uv
        .iter()
        .zip(&points)
        .map(|(&uv, &q)| point_distance(surface, uv, q))
        .collect::<Result<Vec<_>>>()?;
    // A triangle dropped at a pole leaves its corners on the pole to the kept ones.
    let at_poles = mesh.shared.iter().zip(&shift)
        .filter(|(shared, _)| shared.is_some_and(|p| poles.contains(&p)))
        .fold(0f64, |most, (_, &d)| most.max(d));
    let mut cells = Vec::<Cell>::with_capacity(mesh.triangles.len());
    for triangle in &mesh.triangles {
        let domain = bounds(surface, triangle.iter().map(|&i| mesh.uv[i]))?;
        let moved = triangle.iter().map(|&i| shift[i]).fold(at_poles, f64::max);
        match cells.last_mut() {
            // Two triangles of one grid cell.
            Some(cell) if cell.domain == domain => cell.moved = cell.moved.max(moved),
            _ => cells.push(Cell { flat: creased_cell_bounds(surface, domain, 1)?.interpolation, moved, domain, parts: 1 }),
        }
    }
    let inside = settle(surface, cells, floor - slivers)?;
    Ok((inside + slivers).next_up())
}

/// Bound over the rectangle of one or two parameter triangles.
struct Cell {
    flat: f64,
    moved: f64,
    domain: [Uv; 2],
    /// Pieces per axis behind `flat`; zero once more of them stopped helping.
    parts: usize,
}
impl Cell {
    fn total(&self) -> f64 {
        (self.flat + self.moved).next_up()
    }
}

/// The largest cell bound. Only the cells that set it are worth finer
/// enclosures, and none is once the maximum is below `floor`, which another
/// face has already reached.
fn settle(surface: &Surface, cells: Vec<Cell>, floor: f64) -> Result<f64> {
    const MOST: usize = 16;
    let mut cells = cells;
    let mut order = cells.iter().enumerate().map(|(i, c)| (Rank(c.total()), i)).collect::<std::collections::BinaryHeap<_>>();
    while let Some((Rank(total), i)) = order.pop() {
        let cell = &mut cells[i];
        if total <= floor || cell.parts == 0 {
            return Ok(total);
        }
        let parts = 2 * cell.parts;
        let flat = creased_cell_bounds(surface, cell.domain, parts)?.interpolation.min(cell.flat);
        cell.parts = if parts >= MOST || flat > 0.95 * cell.flat { 0 } else { parts };
        cell.flat = flat;
        order.push((Rank(cell.total()), i));
    }
    Ok(0.)
}

#[derive(PartialEq)]
struct Rank(f64);
impl Eq for Rank {}
impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Rank {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Bounding rectangle inside the chart, widened to a positive size.
fn bounds(surface: &Surface, points: impl Iterator<Item = Uv>) -> Result<[Uv; 2]> {
    let mut out = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for point in points {
        for axis in 0..2 {
            out[axis] = [out[axis][0].min(point[axis]), out[axis][1].max(point[axis])];
        }
    }
    let chart = [
        [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]],
        [surface.knots_v[surface.degree_v], surface.knots_v[surface.control_points[0].len()]],
    ];
    for (range, chart) in out.iter_mut().zip(chart) {
        let least = (chart[1] - chart[0]) * 1e-9;
        if range[1] - range[0] < least {
            *range = [range[0] - least, range[1] + least];
        }
        *range = [range[0].max(chart[0]), range[1].min(chart[1])];
        if range[0] >= range[1] {
            return Err(input("The face leaves the chart of its surface"));
        }
    }
    Ok(out)
}

/// Bound for the region between the curved trims and the chords of the mesh.
fn sliver_deviation(
    model: &brep_core::Model,
    face: &brep_core::Face,
    mesh: &FaceMesh,
    boundary: &FaceBoundary,
    registry: &EdgeSamplingRegistry,
) -> Result<f64> {
    let mut chords = Chords::of(mesh)?;
    let mut worst = 0f64;
    for (&wire, samples) in std::iter::once(&face.outer).chain(&face.holes).zip(&boundary.wires) {
        let mut at = 0;
        for coedge in &model.loops[wire].coedges {
            let divisions = registry.divisions(coedge);
            for i in 0..divisions {
                let (here, next) = (&samples[at + i], &samples[(at + i + 1) % samples.len()]);
                let chord = chords.take(here, next)?;
                let arc = model.coedge_uv_arc(coedge, i as f64 / divisions as f64, (i + 1) as f64 / divisions as f64)?;
                let mut hull = arc.control_points.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>();
                // The chord can miss the piece by rounding, and a corner may be open.
                hull.extend([here.uv, next.uv]);
                worst = worst.max(sliver(&face.surface, chord, &hull)?);
            }
            at += divisions;
        }
    }
    if chords.left > 0 {
        return Err(input("The parameter mesh has a boundary that is not an edge of the face"));
    }
    Ok(worst)
}

/// Boundary edges of the parameter mesh, by the shared positions of their ends.
struct Chords {
    of: BTreeMap<[usize; 2], Vec<[Uv; 2]>>,
    left: usize,
    /// Whether the triangles run against the loops of the face; the same for every edge.
    opposite: Option<bool>,
}
impl Chords {
    fn of(mesh: &FaceMesh) -> Result<Self> {
        let mut sign = 0f64;
        let mut open = BTreeMap::<[usize; 2], [usize; 2]>::new();
        for &t in &mesh.triangles {
            let turn = orientation(t.map(|i| mesh.uv[i]));
            // A triangle without area adds no region: it lies on the edge of its neighbour.
            if turn != 0. && sign != 0. && turn != sign {
                return Err(input("The parameter mesh of the face is folded"));
            }
            sign = if turn == 0. { sign } else { turn };
            for i in 0..3 {
                let edge = [t[i], t[(i + 1) % 3]];
                let key = [edge[0].min(edge[1]), edge[0].max(edge[1])];
                match open.remove(&key) {
                    None => { open.insert(key, edge); }
                    Some(other) if other != edge => {}
                    Some(_) => return Err(input("Parameter triangles of the face disagree in direction")),
                }
            }
        }
        let left = open.len();
        let mut of = BTreeMap::<_, Vec<_>>::new();
        for [a, b] in open.into_values() {
            let (Some(p), Some(q)) = (mesh.shared[a], mesh.shared[b]) else {
                return Err(input("The parameter mesh is open away from the edges of the face"));
            };
            of.entry([p, q]).or_default().push([mesh.uv[a], mesh.uv[b]]);
        }
        Ok(Self { of, left, opposite: None })
    }

    /// The chord between two consecutive samples. A seam and a pole repeat
    /// positions, so the nearest one in the chart is taken.
    fn take(&mut self, here: &BoundarySample, next: &BoundarySample) -> Result<[Uv; 2]> {
        let miss = |[a, b]: [Uv; 2]| {
            (a[0] - here.uv[0]).abs() + (a[1] - here.uv[1]).abs() + (b[0] - next.uv[0]).abs() + (b[1] - next.uv[1]).abs()
        };
        let mut best: Option<(f64, bool, usize)> = None;
        for opposite in [false, true] {
            if self.opposite.is_some_and(|known| known != opposite) {
                continue;
            }
            let key = if opposite { [next.position, here.position] } else { [here.position, next.position] };
            for (i, &[a, b]) in self.of.get(&key).into_iter().flatten().enumerate() {
                let d = miss(if opposite { [b, a] } else { [a, b] });
                if best.is_none_or(|(least, ..)| d < least) {
                    best = Some((d, opposite, i));
                }
            }
        }
        let (_, opposite, index) = best.ok_or_else(|| input("An edge sample of the face is missing from its mesh"))?;
        let key = if opposite { [next.position, here.position] } else { [here.position, next.position] };
        self.opposite = Some(opposite);
        self.left -= 1;
        Ok(self.of.get_mut(&key).map(|list| list.swap_remove(index)).unwrap_or([here.uv, next.uv]))
    }
}

/// Sign of the area of a parameter triangle, exact where rounding could decide it.
fn orientation([a, b, c]: [Uv; 3]) -> f64 {
    f64::from(planar_geometry::triangulation::orientation(a, b, c))
}

/// Deviation caused by the hull of one piece of pcurve against its chord.
fn sliver(surface: &Surface, [a, b]: [Uv; 2], hull: &[Uv]) -> Result<f64> {
    let along = [b[0] - a[0], b[1] - a[1]];
    let size = hull.iter().flatten().fold(0f64, |m, x| m.max(x.abs()));
    // The subdivision that made the hull points is accurate to a few units in the last place.
    let slack = size * 1e-14;
    let off = |p: &Uv, axis: usize| {
        // Signed distance to the line of the chord, measured along one axis.
        let other = 1 - axis;
        p[axis] - (a[axis] + (p[other] - a[other]) / along[other] * along[axis])
    };
    let reach = [0, 1].map(|axis| {
        if along[1 - axis] == 0. { return f64::INFINITY; }
        let (low, high) = hull.iter().map(|p| off(p, axis)).fold((0f64, 0f64), |(l, h), d| (l.min(d), h.max(d)));
        high - low + 4. * slack * (1. + (along[axis] / along[1 - axis]).abs())
    });
    let straight = reach.iter().any(|&r| r <= 8. * slack)
        && hull.iter().all(|p| (0..2).all(|k| p[k] >= a[k].min(b[k]) - slack && p[k] <= a[k].max(b[k]) + slack));
    let speed = creased_cell_bounds(surface, bounds(surface, hull.iter().copied().chain([a, b]))?, 1)?.derivative;
    if straight {
        return Ok((8. * slack * (speed[0] + speed[1])).next_up());
    }
    // Every hull point is a mean of these points; the same mean of their chord points stays on the chord.
    let to_chord = hull.iter().map(|p| {
        [0., 1., (p[0] - a[0]) / along[0], (p[1] - a[1]) / along[1]]
            .into_iter()
            .filter(|t| t.is_finite())
            .map(|t| t.clamp(0., 1.))
            .map(|t| (0..2).map(|k| speed[k] * ((p[k] - a[k] - t * along[k]).abs() + 4. * slack)).sum::<f64>())
            .fold(f64::INFINITY, f64::min)
    }).fold(0f64, f64::max);
    let to_piece = (0..2).map(|k| speed[k] * reach[k]).filter(|d| !d.is_nan()).fold(f64::INFINITY, f64::min);
    Ok((to_chord.max(to_piece) * (1. + 1e-12)).next_up())
}
