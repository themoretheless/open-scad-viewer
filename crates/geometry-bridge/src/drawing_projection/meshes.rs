//! Bodies seen by their triangles: the lines a drawing shows of those that have nothing else, and what triangles hide.
use super::{
    Result,
    grid::Grid,
    input, project,
    thread_marks::{Point, cross, dot, toward},
};
use mesh_section::drawing::drawn_edges;
use nurbs_core::curve::Curve;
use polygon_core::Mesh;
use std::collections::HashMap;

type Flat = [f64; 2];
/// Two triangles that meet at a larger angle, in degrees, have an edge between them; the rest is one smooth surface.
const SHARP: f64 = 30.;
/// A line is behind the edge between two triangles, too: this far beside a triangle still counts as under it.
const SEAM: f64 = 1e-7;
/// Files of meshes keep single precision.
const SINGLE: f64 = 1e-3;
/// Triangles that stand for a surface meet at smaller angles than this, in radians.
const ROUND: f64 = 0.55;

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Its open, sharp and branching edges and its outline, without those seen end-on.
pub(super) fn lines(mesh: &Mesh, view: &str) -> Result<Vec<Curve>> {
    let edges = drawn_edges(&mesh.view(), toward(view), SHARP).map_err(|e| input(e.message))?;
    let ends = edges.into_iter().map(|ends| ends.map(|p| project(&p, view)));
    ends.filter(|[a, b]| (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-6).map(|ends| Curve::from_polyline(ends.map(|p| p.to_vec()).to_vec())).collect()
}

/// A unit normal and the distance along it from the origin.
pub(super) type Plane = (Point, f64);
/// A triangle that hides what lies behind it.
pub(super) struct Facet {
    corners: [Point; 3],
    normal: Point,
    /// A line nearer to its plane than this may lie on what the triangle stands for.
    slack: f64,
}
/// Triangles of a body. Those that stand for its surfaces leave them between their vertices, by the rise of an arc
/// over its chord, as the angles between them show. `planes` are the plane faces of an exact body, which lose nothing.
pub(super) fn facets(mesh: &Mesh, view: &str, planes: Option<&[Plane]>) -> Vec<Facet> {
    let points: Vec<Point> = mesh.positions.as_chunks::<3>().0.iter().map(|p| project(p, view)).collect();
    let triangles = mesh.indices.as_chunks::<3>().0;
    let mut facets: Vec<Facet> = triangles.iter().map(|t| facet(t.map(|i| points[i]))).collect();
    let Some(planes) = planes else {
        return facets;
    };
    let flat = |f: &Facet| planes.iter().any(|(n, level)| dot(*n, f.normal).abs() > 1. - 1e-9 && f.corners.iter().all(|p| (dot(*n, *p) - level).abs() < 1e-5));
    let round: Vec<bool> = facets.iter().map(|f| !flat(f)).collect();
    let mut open: HashMap<[usize; 2], (usize, f64)> = HashMap::new();
    for (index, t) in triangles.iter().enumerate().filter(|(index, _)| round[*index]) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let along = minus(points[b], points[a]);
            let aside = cross(facets[index].normal, along);
            let height = dot(minus(points[t[(k + 2) % 3]], points[a]), aside).abs() / dot(along, along).sqrt().max(f64::MIN_POSITIVE);
            let Some((other, far)) = open.remove(&[a.min(b), a.max(b)]) else {
                open.insert([a.min(b), a.max(b)], (index, height));
                continue;
            };
            let bend = dot(facets[index].normal, facets[other].normal).clamp(-1., 1.).acos();
            if bend < ROUND && height + far > 0. {
                for (own, height, sum) in [(index, height, height + far), (other, far, height + far)] {
                    // Twice the rise: a skewed triangle meets its neighbour closer than the arc is wide.
                    facets[own].slack += bend * height * height / (2. * sum);
                }
            }
        }
    }
    facets
}
fn facet(corners: [Point; 3]) -> Facet {
    let normal = cross(minus(corners[1], corners[0]), minus(corners[2], corners[0]));
    let size = dot(normal, normal).sqrt();
    let normal = if size > 0. { normal.map(|x| x / size) } else { [0.; 3] };
    Facet { corners, normal, slack: SINGLE }
}

/// All that hides by triangles.
pub(super) struct Meshes {
    facets: Vec<Facet>,
    grid: Grid,
}
impl Meshes {
    pub(super) fn new(facets: Vec<Facet>) -> Self {
        let boxes: Vec<[Flat; 2]> = facets
            .iter()
            .map(|Facet { corners: t, .. }| {
                let side = |k: usize, pick: fn(f64, f64) -> f64| pick(pick(t[0][k], t[1][k]), t[2][k]);
                [[side(0, f64::min), side(1, f64::min)], [side(0, f64::max), side(1, f64::max)]]
            })
            .collect();
        Self { grid: Grid::new(boxes.iter()), facets }
    }
    /// The largest distance to a triangle at which a line behind it is still taken for one on it.
    pub(super) fn slack(&self) -> Option<f64> {
        self.facets.iter().map(|f| f.slack).reduce(f64::max)
    }
    pub(super) fn hide(&self, at: Point, work: &mut usize) -> bool {
        if self.facets.is_empty() {
            return false;
        }
        let place = [at[0], at[1]];
        let near = self.grid.near(&[place, place]);
        *work += near.len() / 16;
        near.iter().map(|i| &self.facets[*i]).any(|f| depth(&f.corners, place).is_some_and(|z| (z - at[2]) * f.normal[2].abs() > f.slack))
    }
}
/// How near to the viewer a triangle is over a place, if it is there and not seen edge-on.
fn depth(t: &[Point; 3], at: Flat) -> Option<f64> {
    let turn = |a: Point, b: Point, p: Flat| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let area = turn(t[0], t[1], [t[2][0], t[2][1]]);
    let mut parts = [0.; 3];
    for k in 0..3 {
        let (a, b) = (t[(k + 1) % 3], t[(k + 2) % 3]);
        let side = (b[0] - a[0]).hypot(b[1] - a[1]);
        // Narrower than the seams it hides nothing.
        if area.abs() <= 4. * SEAM * side {
            return None;
        }
        let part = turn(a, b, at) * area.signum();
        if part < -SEAM * side {
            return None;
        }
        parts[k] = part.max(0.);
    }
    let whole: f64 = parts.iter().sum();
    Some((0..3).map(|k| parts[k] * t[k][2]).sum::<f64>() / whole)
}

#[cfg(test)]
#[path = "tests/meshes.rs"]
mod tests;
