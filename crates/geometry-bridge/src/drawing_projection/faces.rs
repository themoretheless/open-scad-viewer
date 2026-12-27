//! What stands before a place of the sheet: the faces of exact bodies with their trims, and the meshes of others.
use super::{
    Result,
    meshes::{Meshes, Plane},
    project, resource,
    thread_marks::{cross, dot},
};
use brep_core::{Face, Model, face_domain::FaceDomain};
use nurbs_core::{surface::Surface, surface_occlusion::Occluder, trim_domain::Location};

type Flat = [f64; 2];
/// Steps one drawing may spend on asking the faces what they hide: something like a minute.
const MAX_WORK: usize = 40_000_000;
/// Steps of one question to one face.
const MAX_CELLS: usize = 4096;
/// The band around the trims, in the parameters of a face.
const TRIM: f64 = 1e-9;

/// A face with the box of its hull: most of them are far from a place or behind it.
pub(super) struct Shade {
    bounds: [Flat; 3],
    shape: Shape,
}
enum Shape {
    /// An edge along an axis of the sheet, which is all of its box.
    Edge,
    Planar(Chart),
    Curved { occluder: Occluder, domain: FaceDomain, range: [Flat; 2] },
}
/// An affine chart: its corner, both sides and the parameters there.
struct Chart {
    origin: [f64; 3],
    sides: [[f64; 3]; 2],
    range: [Flat; 2],
    domain: FaceDomain,
}

fn bounds(points: impl Iterator<Item = [f64; 3]>) -> [Flat; 3] {
    points.fold([[f64::INFINITY, f64::NEG_INFINITY]; 3], |b, p| std::array::from_fn(|k| [b[k][0].min(p[k]), b[k][1].max(p[k])]))
}

/// Adds everything of a body that may hide something.
pub(super) fn add(model: &Model, view: &str, shades: &mut Vec<Shade>) -> Result<()> {
    edges(model, view, shades)?;
    for (index, face) in model.faces.iter().enumerate() {
        shades.extend(shade(model, index, face, view)?);
    }
    if shades.len() > 160_000 {
        return Err(resource("Drawing exceeds 160000 faces and edges that may hide something"));
    }
    Ok(())
}
/// The nearest to the viewer first, as `covered` expects them.
pub(super) fn sort(shades: &mut [Shade]) {
    shades.sort_by(|a, b| b.bounds[2][1].total_cmp(&a.bounds[2][1]));
}
/// Parts of the edges that lie along an axis of the sheet, with little depth each.
fn edges(model: &Model, view: &str, shades: &mut Vec<Shade>) -> Result<()> {
    for edge in &model.edges {
        for segment in edge.curve.decompose()? {
            let mut curve = segment.definition().clone();
            for p in &mut curve.control_points {
                *p = project(p, view).to_vec();
            }
            let level = |k: usize| curve.control_points.iter().all(|p| p[k] == curve.control_points[0][k]);
            if !level(0) && !level(1) {
                continue;
            }
            let mut parts = vec![curve];
            for _ in 0..if parts[0].degree == 1 { 0 } else { 3 } {
                let halves = parts.iter().map(|c| c.split((c.domain()[0] + c.domain()[1]) * 0.5)).collect::<Result<Vec<_>>>()?;
                parts = halves.into_iter().flatten().collect();
            }
            shades.extend(parts.iter().map(|part| {
                let points = &part.control_points;
                // It is continuous, so it takes every place between its ends. All of its depths lie in the hull.
                let mut bounds = bounds([&points[0], &points[points.len() - 1]].into_iter().map(|p| [p[0], p[1], p[2]]));
                for p in points {
                    bounds[2] = [bounds[2][0].min(p[2]), bounds[2][1].max(p[2])];
                }
                Shade { bounds, shape: Shape::Edge }
            }));
        }
    }
    Ok(())
}
/// The planes of its plane faces, each once.
pub(super) fn planes(model: &Model, view: &str) -> Vec<Plane> {
    let mut found: Vec<Plane> = vec![];
    for face in &model.faces {
        let mut surface = face.surface.clone();
        for p in surface.control_points.iter_mut().flatten() {
            *p = project(p, view).to_vec();
        }
        let Some((origin, [a, b], _)) = chart(&surface) else {
            continue;
        };
        let normal = cross(a, b);
        let size = dot(normal, normal).sqrt();
        if size > 0. {
            let normal = normal.map(|x| x / size);
            let level = dot(normal, origin);
            let same = |(n, at): &Plane| (dot(*n, normal).abs() - 1.).abs() < 1e-12 && (at - level * dot(*n, normal).signum()).abs() < 1e-9;
            if !found.iter().any(same) {
                found.push((normal, level));
            }
        }
    }
    found
}
/// None for a face seen edge-on.
fn shade(model: &Model, index: usize, face: &Face, view: &str) -> Result<Option<Shade>> {
    let mut surface = face.surface.clone();
    for p in surface.control_points.iter_mut().flatten() {
        *p = project(p, view).to_vec();
    }
    let s = &surface;
    let (rows, columns) = (s.control_points.len(), s.control_points[0].len());
    // Exact homogeneous independence proves an edge-on surface image even for curved extrusion walls.
    let even = |from: &dyn Fn(usize, usize) -> [usize; 2]| {
        (0..rows).all(|i| {
            (0..columns).all(|j| {
                let [a, b] = from(i, j);
                s.control_points[i][j][..2] == s.control_points[a][b][..2] && s.weights[i][j] == s.weights[a][b]
            })
        })
    };
    if even(&|i, _| [i, 0]) || even(&|_, j| [0, j]) {
        return Ok(None);
    }
    let domain = FaceDomain::new(model, index, TRIM)?;
    Ok(Some(match chart(s) {
        Some((origin, sides, range)) => {
            let corners = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]].map(|[a, b]| std::array::from_fn(|k| origin[k] + a * sides[0][k] + b * sides[1][k]));
            Shade { bounds: bounds(corners.into_iter()), shape: Shape::Planar(Chart { origin, sides, range, domain }) }
        }
        None => curved(s, domain)?,
    }))
}
/// The parallelogram that a surface is, if it is one.
fn chart(s: &Surface) -> Option<([f64; 3], [[f64; 3]; 2], [Flat; 2])> {
    let flat = s.degree_u == 1 && s.degree_v == 1 && s.control_points.len() == 2 && s.control_points[0].len() == 2;
    if !flat || s.weights.iter().flatten().any(|w| *w != s.weights[0][0]) {
        return None;
    }
    let corner = |i: usize, j: usize| [0, 1, 2].map(|k| s.control_points[i][j][k]);
    let [a, b, c, d] = [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)];
    let skew = |k: usize| (d[k] - (b[k] + c[k] - a[k])).abs() > 256. * f64::EPSILON * (a[k].abs() + b[k].abs() + c[k].abs() + d[k].abs()).max(1.);
    if (0..3).any(skew) {
        return None;
    }
    let sides = [b, c].map(|p| [0, 1, 2].map(|k| p[k] - a[k]));
    Some((a, sides, [[s.knots_u[1], s.knots_u[2]], [s.knots_v[1], s.knots_v[2]]]))
}
fn curved(s: &Surface, domain: FaceDomain) -> Result<Shade> {
    let occluder = Occluder::new(s)?;
    let range = [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ];
    Ok(Shade { bounds: occluder.bounds(), shape: Shape::Curved { occluder, domain, range } })
}

impl Chart {
    /// Whether the face is before all of the square around a place, by more than the tolerance.
    fn hides(&self, at: [f64; 3], tolerance: f64, work: &mut usize) -> Result<bool> {
        let [u, v] = self.sides;
        let turn = u[0] * v[1] - u[1] * v[0];
        if turn.abs() <= 256. * f64::EPSILON * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
            return Ok(false);
        }
        let from = [at[0] - self.origin[0], at[1] - self.origin[1]];
        let inverse = [[v[1] / turn, -v[0] / turn], [-u[1] / turn, u[0] / turn]];
        let place = inverse.map(|row| row[0] * from[0] + row[1] * from[1]);
        let depth = self.origin[2] + place[0] * u[2] + place[1] * v[2] - at[2];
        let slope = |k: usize| (inverse[0][k] * u[2] + inverse[1][k] * v[2]).abs();
        if depth - tolerance * (slope(0) + slope(1)) <= tolerance {
            return Ok(false);
        }
        let uv: [Flat; 2] = std::array::from_fn(|k| {
            let [low, high] = self.range[k];
            let reach = tolerance * (inverse[k][0].abs() + inverse[k][1].abs());
            [low + (place[k] - reach) * (high - low), low + (place[k] + reach) * (high - low)]
        });
        if (0..2).any(|k| uv[k][0] < self.range[k][0] || uv[k][1] > self.range[k][1]) {
            return Ok(false);
        }
        let found = self.domain.classify(uv, MAX_CELLS)?;
        *work += found.cells;
        Ok(found.location == Location::Inside)
    }
}
impl Shade {
    fn hides(&self, at: [f64; 3], along: Flat, tolerance: f64, work: &mut usize) -> Result<bool> {
        match &self.shape {
            // A line right below an edge is hidden by it, where neither of the faces around is sure.
            Shape::Edge => Ok(self.bounds[2][0] - at[2] > tolerance
                && (0..2).any(|k| self.bounds[k] == [at[k]; 2] && along[k].abs() < 1e-9)
                && (0..2).all(|k| self.bounds[k][0] <= at[k] && at[k] <= self.bounds[k][1])),
            Shape::Planar(chart) => chart.hides(at, tolerance, work),
            Shape::Curved { occluder, domain, range } => {
                let mut cells = 0;
                let answer = occluder.hides(at, tolerance, MAX_CELLS, |mut uv| {
                    if domain.contains_closed_rectangle(uv) {
                        return Ok(true);
                    }
                    // A closed surface meets itself at an edge that bounds the parameters and not the face.
                    for k in 0..2 {
                        uv[k] = uv[k].map(|t| t.max(range[k][0] + 4. * TRIM).min(range[k][1] - 4. * TRIM));
                    }
                    let found = domain.classify(uv, MAX_CELLS)?;
                    cells += found.cells;
                    Ok(found.location == Location::Inside)
                })?;
                *work += answer.cells + cells;
                Ok(answer.hides)
            }
        }
    }
}

/// Whether something stands before a place of a line that runs `along`.
pub(super) fn covered(at: [f64; 3], along: Flat, meshes: &Meshes, shades: &[Shade], tolerance: f64, work: &mut usize) -> Result<bool> {
    if meshes.hide(at, work) {
        return Ok(true);
    }
    *work += shades.len() / 64;
    let near = |shade: &&Shade| (0..2).all(|k| shade.bounds[k][0] <= at[k] && at[k] <= shade.bounds[k][1]);
    for shade in shades.iter().take_while(|shade| shade.bounds[2][1] > at[2] + tolerance).filter(near) {
        if shade.hides(at, along, tolerance, work)? {
            return Ok(true);
        }
        if *work > MAX_WORK {
            return Err(resource(format!("This drawing takes more than {MAX_WORK} steps to find what its faces hide")));
        }
    }
    Ok(false)
}

#[cfg(test)]
#[path = "tests/faces.rs"]
mod tests;
