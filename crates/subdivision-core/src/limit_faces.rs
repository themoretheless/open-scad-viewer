//! The smooth limit of a control cage as spline faces, one per quad of the cage.
//!
//! Away from the corners where a number of faces other than four meets, a Catmull–Clark
//! limit surface *is* a uniform bicubic spline, also along sharp edges and at the rim. Those
//! parts are taken over exactly. Around the other corners the surface is an endless row of
//! ever smaller patches; the last of them is replaced by one bicubic patch that joins the
//! exact part with a common tangent, and its distance to the limit surface is measured.
use crate::{Cage, Point, Result, avg, edge, error};
use rustc_hash::{FxHashMap, FxHashSet};

mod blossom;
mod corner;
mod crossing;
mod flat;
mod net;
pub use flat::{Flat, along};
use net::{Mesh, Net};

pub(crate) type Bezier = [[Point; 4]; 4];

/// Edges and vertices of the cage that stay sharp. The rim of an open cage always does, and
/// so does a vertex with a single face or with three or more sharp edges. Where the sharp
/// edges of such a vertex turn inwards, the edges between them stay sharp too.
#[derive(Clone, Debug, Default)]
pub struct Sharp {
    pub edges: Vec<[usize; 2]>,
    pub corners: Vec<usize>,
}

/// One bicubic face, `controls[i][j]` with `i` along u. Its corners run
/// (0,0), (1,0), (1,1), (0,1) and are counter-clockwise like the face of the cage.
#[derive(Clone, Debug)]
pub struct LimitFace {
    /// The face of the cage this one belongs to.
    pub source: usize,
    pub vertices: [usize; 4],
    pub knots: [Vec<f64>; 2],
    pub controls: Vec<Vec<Point>>,
}

/// How far the faces are from the limit surface, measured beside the irregular corners.
#[derive(Clone, Copy, Debug, Default)]
pub struct LimitAccuracy {
    /// Halvings of a cage face before its corners are replaced.
    pub levels: usize,
    /// Corners of faces that are replaced; all the rest is exact.
    pub replaced: usize,
    pub samples: usize,
    /// Largest distance from a point of the limit surface to the faces, with a margin for the
    /// places between the samples.
    pub distance: f64,
    /// Largest angle between the normals there, in degrees.
    pub normal_degrees: f64,
    /// Largest angle between two faces along a smooth edge, in degrees.
    pub seam_degrees: f64,
    /// Curved faces that turn over themselves, as where one face fills an inward corner between
    /// sharp edges.
    pub folded: usize,
    /// Flat faces whose outlines run across each other, as a hole beside a rounded corner.
    pub crossed: usize,
}

#[derive(Clone, Debug)]
pub struct LimitFaces {
    pub vertices: Vec<Point>,
    pub faces: Vec<LimitFace>,
    /// Neighbours in one plane, which make one flat face with holes.
    pub flats: Vec<Flat>,
    /// Pairs of `vertices` whose edge was kept sharp.
    pub sharp: Vec<[usize; 2]>,
    pub accuracy: LimitAccuracy,
}

/// A smooth face at a thin rim turns by a right angle and a little more; 120 degrees are a fold.
const BACK: f64 = 0.5;
/// Between the samples the distance was found up to 3 percent larger.
const BETWEEN: f64 = 1.05;
const LEVELS: std::ops::RangeInclusive<usize> = 2..=5;
const MAX_CELLS: usize = 200_000;

impl Cage {
    /// The limit surface as spline faces, refined until the measured distance is at most
    /// `tolerance` or the limit of five halvings is reached; the report says which.
    pub fn limit_faces(&self, sharp: &Sharp, tolerance: f64) -> Result<LimitFaces> {
        if !(tolerance.is_finite() && tolerance > 0.) {
            return Err(error("The largest deviation must be positive"));
        }
        let (mut net, sources) = Net::from_cage(self, sharp)?;
        let fronts: Vec<Point> = sources
            .iter()
            .map(|&f| crate::from_mesh::facing(&self.vertices, &self.faces[f]))
            .collect();
        let vertices = net.points.len();
        while net.n < 1 << LEVELS.start() {
            net = net.refine();
        }
        loop {
            let levels = net.n.trailing_zeros() as usize;
            let found = faces_of(&net, &sources, &fronts, vertices, levels)?;
            let done = found.accuracy.distance <= tolerance
                || levels == *LEVELS.end()
                || 4 * net.grids.len() * net.n * net.n > MAX_CELLS;
            if done {
                return Ok(found);
            }
            net = net.refine();
        }
    }
}

fn faces_of(
    net: &Net,
    sources: &[usize],
    fronts: &[Point],
    count: usize,
    levels: usize,
) -> Result<LimitFaces> {
    let mesh = Mesh::new(net);
    let mut accuracy = LimitAccuracy {
        levels,
        ..Default::default()
    };
    let n = net.n;
    let mut faces = Vec::with_capacity(net.grids.len());
    let mut cache = corner::Cache::default();
    let mut folded = Vec::with_capacity(net.grids.len());
    for (g, &source) in sources.iter().enumerate() {
        let mut cells: Vec<Option<Bezier>> =
            (0..n * n).map(|c| mesh.regular(g, c % n, c / n)).collect();
        let mut joins = [[false; 2]; 2];
        for at in 0..4 {
            let (i, j) = ([0, n - 1, n - 1, 0][at], [0, 0, n - 1, n - 1][at]);
            if cells[i + j * n].is_some() {
                continue;
            }
            let patch = corner::replace(&mesh, g, at, &mut accuracy, &mut cache)?;
            cells[i + j * n] = Some(patch);
            joins[0][usize::from(i > 0)] = true;
            joins[1][usize::from(j > 0)] = true;
        }
        let cells: Vec<Bezier> = cells
            .into_iter()
            .collect::<Option<_>>()
            .ok_or_else(|| error("A corner of the cage could not be resolved"))?;
        folded.push(is_folded(&cells, n, fronts[g]));
        // Large pieces first; cells that do not join, as beside a replaced corner, stay cells.
        let (axes, controls) = [true, false]
            .into_iter()
            .find_map(|graded| {
                let axes = joins.map(|ends| blossom::Axis::new(n, ends, graded));
                let controls = blossom::controls(&cells, n, &axes)?;
                Some((axes, controls))
            })
            .ok_or_else(|| error("A face of the cage could not be joined"))?;
        faces.push(LimitFace {
            source,
            vertices: [(0, 0), (n, 0), (n, n), (0, n)].map(|(i, j)| net.at(g, i, j)),
            controls,
            knots: axes.map(|a| a.knots),
        });
    }
    // Inside a flat face the pieces do not matter.
    let (flats, crossed) = flat::groups(&faces, fronts);
    accuracy.crossed = crossed;
    accuracy.distance *= BETWEEN;
    flats
        .iter()
        .flat_map(|g| &g.faces)
        .for_each(|&f| folded[f] = false);
    accuracy.folded = folded.iter().filter(|&&f| f).count();
    let mut vertices = vec![[0.; 3]; count];
    for face in &faces {
        let (u, v) = (face.controls.len() - 1, face.controls[0].len() - 1);
        for (at, &(i, j)) in [(0, 0), (u, 0), (u, v), (0, v)].iter().enumerate() {
            vertices[face.vertices[at]] = face.controls[i][j];
        }
    }
    Ok(LimitFaces {
        vertices,
        sharp: mesh.sharp_sides(),
        faces,
        flats,
        accuracy,
    })
}

/// Whether a place looks to the back of its cage face, or the normal jumps to the other side. A thin rim turns quickly too, so a
/// large turn between two places is followed through the places between them.
fn is_folded(cells: &[Bezier], n: usize, front: Point) -> bool {
    let m = 2 * n;
    let normal = |x: f64, y: f64| {
        let (i, j) = ((x as usize).min(n - 1), (y as usize).min(n - 1));
        corner::facing(&cells[i + j * n], x - i as f64, y - j as f64)
    };
    let away = |a: Option<Point>, b: Option<Point>| matches!((a, b), (Some(a), Some(b)) if math_core::dot(a, b) < 0.);
    let at = |c: usize| [c % m, c / m].map(|i| 0.25 + 0.5 * i as f64);
    let normals: Vec<Option<Point>> = (0..m * m).map(|c| normal(at(c)[0], at(c)[1])).collect();
    let turned = |a: usize, b: usize| {
        if !away(normals[a], normals[b]) {
            return false;
        }
        let (p, q) = (at(a), at(b));
        let mut last = normals[a];
        (1..=64).any(|k| {
            let t = k as f64 / 64.;
            let next = normal(p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1]));
            let jumps = away(last, next);
            last = next.or(last);
            jumps
        })
    };
    let back = -BACK * math_core::norm(front);
    if normals
        .iter()
        .flatten()
        .any(|&n| math_core::dot(n, front) < back)
    {
        return true;
    }
    (0..m * m).any(|c| c % m > 0 && turned(c, c - 1) || c >= m && turned(c, c - m))
}
