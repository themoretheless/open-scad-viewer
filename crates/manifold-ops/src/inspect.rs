//! Shape inspection of indexed triangle meshes: triangle quality, sharp edges, flat regions, an
//! oriented bounding box and a comparison of two meshes.
//!
//! Every function reads a mesh and reports numbers; none of them edits it. Distances between
//! meshes are sampled, so [`MeshComparison`] is a measurement and not a proven bound.

use std::collections::BTreeMap;

use mesh_query::proximity::{HausdorffReport, hausdorff_distance_approx};
use mesh_topology::MeshView;

use crate::geom::{P, PlaneFrame, add, cross, dot, norm, point, scale, sub, tri_normal};
use crate::hull::{HullError, HullOptions, hull_points};

/// Number of equal quality bands in [`TriangleQuality::histogram`].
pub const QUALITY_BANDS: usize = 10;
/// Hull directions tried by [`oriented_bounds`], largest hull faces first.
pub const MAX_BOX_DIRECTIONS: usize = 512;

#[derive(Debug, Clone, PartialEq)]
pub enum InspectError {
    /// Buffers of a wrong length, an index out of range or a coordinate that is not finite.
    InvalidMesh(String),
    /// A tolerance that is negative, not finite or out of its range.
    InvalidTolerance(&'static str),
    /// The mesh has no triangle with an area, so the question has no answer.
    NoArea,
    /// The convex hull behind the bounding box could not be built (for example of a flat mesh).
    Hull(HullError),
}

impl std::fmt::Display for InspectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMesh(message) => f.write_str(message),
            Self::InvalidTolerance(message) => f.write_str(message),
            Self::NoArea => f.write_str("The mesh has no triangle with an area"),
            Self::Hull(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for InspectError {}

fn triangles(positions: &[f64], indices: &[usize]) -> Result<Vec<[usize; 3]>, InspectError> {
    if !positions.len().is_multiple_of(3) || !indices.len().is_multiple_of(3) {
        return Err(InspectError::InvalidMesh("buffer lengths are not multiples of 3".into()));
    }
    if positions.iter().any(|v| !v.is_finite()) {
        return Err(InspectError::InvalidMesh("non-finite coordinate".into()));
    }
    if indices.iter().any(|&i| i >= positions.len() / 3) {
        return Err(InspectError::InvalidMesh("index out of range".into()));
    }
    Ok(indices.as_chunks::<3>().0.to_vec())
}

/// Shape statistics of the triangles of a mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleQuality {
    pub triangle_count: usize,
    /// Triangles without an area; they are left out of every other number here.
    pub degenerate_count: usize,
    /// Quality is `4 * sqrt(3) * area / (a^2 + b^2 + c^2)`: 1 for an equilateral triangle, 0 for a needle.
    pub min_quality: f64,
    pub mean_quality: f64,
    /// Triangle with the lowest quality.
    pub worst_triangle: usize,
    /// Triangles per quality band `[k/10, (k+1)/10)`; the last band includes 1.
    pub histogram: [usize; QUALITY_BANDS],
    pub min_angle_radians: f64,
    pub max_angle_radians: f64,
    pub min_edge: f64,
    pub max_edge: f64,
}

/// Measure the triangles of a mesh. A mesh without any area is refused.
pub fn triangle_quality(positions: &[f64], indices: &[usize]) -> Result<TriangleQuality, InspectError> {
    let tris = triangles(positions, indices)?;
    let mut out = TriangleQuality {
        triangle_count: tris.len(),
        degenerate_count: 0,
        min_quality: f64::INFINITY,
        mean_quality: 0.0,
        worst_triangle: 0,
        histogram: [0; QUALITY_BANDS],
        min_angle_radians: f64::INFINITY,
        max_angle_radians: 0.0,
        min_edge: f64::INFINITY,
        max_edge: 0.0,
    };
    let mut total = 0.0;
    for (id, t) in tris.iter().enumerate() {
        let p = t.map(|v| point(positions, v));
        let double_area = norm(tri_normal(p[0], p[1], p[2]));
        // Not `<= 0`: an overflow to NaN must not count as a measured triangle either.
        if !(double_area > 0.0 && double_area.is_finite()) {
            out.degenerate_count += 1;
            continue;
        }
        let mut squares = 0.0;
        for k in 0..3 {
            let (next, prev) = (sub(p[(k + 1) % 3], p[k]), sub(p[(k + 2) % 3], p[k]));
            let length = norm(next);
            squares += length * length;
            out.min_edge = out.min_edge.min(length);
            out.max_edge = out.max_edge.max(length);
            // atan2 keeps its accuracy near 0 and 180 degrees, where acos loses it.
            let angle = double_area.atan2(dot(next, prev));
            out.min_angle_radians = out.min_angle_radians.min(angle);
            out.max_angle_radians = out.max_angle_radians.max(angle);
        }
        let quality = (2.0 * 3f64.sqrt() * double_area / squares).min(1.0);
        total += quality;
        out.histogram[((quality * QUALITY_BANDS as f64) as usize).min(QUALITY_BANDS - 1)] += 1;
        if quality < out.min_quality {
            out.min_quality = quality;
            out.worst_triangle = id;
        }
    }
    let measured = out.triangle_count - out.degenerate_count;
    if measured == 0 {
        return Err(InspectError::NoArea);
    }
    out.mean_quality = total / measured as f64;
    Ok(out)
}

/// An edge between two triangles that turns by at least the asked angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharpEdge {
    pub vertices: [usize; 2],
    pub triangles: [usize; 2],
    /// Angle between the outward normals: 0 on a flat surface, pi/2 on an edge of a box.
    pub angle_radians: f64,
    /// True on an outer corner, false in an inner one (of an outward-oriented mesh).
    pub convex: bool,
}

/// Edges of two triangles by vertex pair. Boundary and non-manifold edges are left out.
fn shared_edges(tris: &[[usize; 3]]) -> impl Iterator<Item = ([usize; 2], [usize; 2])> {
    let mut edges: BTreeMap<[usize; 2], Vec<usize>> = BTreeMap::new();
    for (id, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry([a.min(b), a.max(b)]).or_default().push(id);
        }
    }
    edges.into_iter().filter_map(|(edge, ids)| match ids[..] {
        [a, b] if a != b => Some((edge, [a, b])),
        _ => None,
    })
}

/// Edges whose two triangles turn by at least `min_angle_radians` (0 to pi), in vertex order.
/// Triangles without an area have no normal, so their edges are left out.
pub fn sharp_edges(
    positions: &[f64],
    indices: &[usize],
    min_angle_radians: f64,
) -> Result<Vec<SharpEdge>, InspectError> {
    if !(0.0..=std::f64::consts::PI).contains(&min_angle_radians) {
        return Err(InspectError::InvalidTolerance("the edge angle must be from 0 to pi"));
    }
    let tris = triangles(positions, indices)?;
    let normal = |t: [usize; 3]| tri_normal(point(positions, t[0]), point(positions, t[1]), point(positions, t[2]));
    let mut out = Vec::new();
    for (vertices, pair) in shared_edges(&tris) {
        let [a, b] = pair.map(|t| normal(tris[t]));
        if !(norm(a) > 0.0 && norm(b) > 0.0) {
            continue;
        }
        let angle_radians = norm(cross(a, b)).atan2(dot(a, b));
        if angle_radians < min_angle_radians {
            continue;
        }
        let across = tris[pair[1]].into_iter().find(|v| !vertices.contains(v));
        let convex = across.is_some_and(|v| dot(a, sub(point(positions, v), point(positions, vertices[0]))) < 0.0);
        out.push(SharpEdge { vertices, triangles: pair, angle_radians, convex });
    }
    Ok(out)
}

/// How far a triangle may leave the plane of its flat region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatTolerance {
    pub angle_radians: f64,
    pub distance: f64,
}

/// Connected triangles in one plane.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatRegion {
    /// Ascending triangle ids.
    pub triangles: Vec<usize>,
    pub area: f64,
    pub origin: P,
    pub normal: P,
}

/// Split a mesh into connected flat regions, largest area first.
///
/// Every region is measured from the plane of its largest triangle, not from triangle to triangle,
/// so a finely meshed cylinder does not creep into one region. Triangles without an area belong to none.
pub fn flat_regions(
    positions: &[f64],
    indices: &[usize],
    tolerance: FlatTolerance,
) -> Result<Vec<FlatRegion>, InspectError> {
    let FlatTolerance { angle_radians, distance } = tolerance;
    if !(0.0..std::f64::consts::FRAC_PI_2).contains(&angle_radians) || !(distance >= 0.0 && distance.is_finite()) {
        return Err(InspectError::InvalidTolerance("use an angle below pi/2 and a distance of 0 or more"));
    }
    let tris = triangles(positions, indices)?;
    let normals: Vec<P> =
        tris.iter().map(|t| tri_normal(point(positions, t[0]), point(positions, t[1]), point(positions, t[2]))).collect();
    let mut neighbours = vec![Vec::new(); tris.len()];
    for (_, [a, b]) in shared_edges(&tris) {
        neighbours[a].push(b);
        neighbours[b].push(a);
    }
    let mut seeds: Vec<usize> = (0..tris.len()).filter(|&t| norm(normals[t]) > 0.0).collect();
    seeds.sort_by(|&a, &b| norm(normals[b]).total_cmp(&norm(normals[a])).then(a.cmp(&b)));
    let mut taken = vec![false; tris.len()];
    let mut out = Vec::new();
    for seed in seeds {
        if taken[seed] {
            continue;
        }
        let normal = scale(normals[seed], 1.0 / norm(normals[seed]));
        let origin = point(positions, tris[seed][0]);
        let fits = |t: usize| {
            let n = normals[t];
            norm(n) > 0.0
                && norm(cross(normal, n)).atan2(dot(normal, n)) <= angle_radians
                && tris[t].iter().all(|&v| dot(normal, sub(point(positions, v), origin)).abs() <= distance)
        };
        taken[seed] = true;
        let mut members = vec![seed];
        let mut next = 0;
        while next < members.len() {
            for &t in &neighbours[members[next]] {
                if !taken[t] && fits(t) {
                    taken[t] = true;
                    members.push(t);
                }
            }
            next += 1;
        }
        members.sort_unstable();
        let area = members.iter().map(|&t| 0.5 * norm(normals[t])).sum();
        out.push(FlatRegion { triangles: members, area, origin, normal });
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.triangles[0].cmp(&b.triangles[0])));
    Ok(out)
}

/// A box with free orientation around a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrientedBox {
    pub center: P,
    /// Right-handed orthonormal axes.
    pub axes: [P; 3],
    /// Full size along each axis.
    pub size: P,
    pub volume: f64,
}

/// Corners of the convex hull of planar points, counter-clockwise (monotone chain).
fn planar_hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let half = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut chain: Vec<[f64; 2]> = Vec::new();
        for p in points {
            while chain.len() > 1 && turn(chain[chain.len() - 2], chain[chain.len() - 1], p) <= 0.0 {
                chain.pop();
            }
            chain.push(p);
        }
        chain.pop();
        chain
    };
    let mut hull = half(&mut points.iter().copied());
    hull.extend(half(&mut points.iter().rev().copied()));
    hull
}

fn box_around(points: &[P], axes: [P; 3]) -> OrientedBox {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &p in points {
        for k in 0..3 {
            let d = dot(p, axes[k]);
            low[k] = low[k].min(d);
            high[k] = high[k].max(d);
        }
    }
    let size: P = std::array::from_fn(|k| high[k] - low[k]);
    let center = (0..3).fold([0.0; 3], |sum, k| add(sum, scale(axes[k], 0.5 * (low[k] + high[k]))));
    OrientedBox { center, axes, size, volume: size[0] * size[1] * size[2] }
}

/// A small box around the mesh: the best of the axis-aligned box and of every box that lies flat on
/// a hull face with one side along a hull edge seen from that face.
///
/// It is never larger than the axis-aligned box. It is not always the smallest box possible: the
/// smallest one may touch the hull with edges only, and hulls with more than
/// [`MAX_BOX_DIRECTIONS`] face directions are searched from their largest faces.
pub fn oriented_bounds(positions: &[f64], indices: &[usize]) -> Result<OrientedBox, InspectError> {
    let tris = triangles(positions, indices)?;
    let used: Vec<f64> = tris.iter().flatten().flat_map(|&v| point(positions, v)).collect();
    let hull = hull_points(&used, HullOptions::default()).map_err(InspectError::Hull)?;
    let points: Vec<P> = hull.positions.as_chunks::<3>().0.to_vec();
    let mut normals: Vec<P> = hull
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| tri_normal(points[t[0]], points[t[1]], points[t[2]]))
        .filter(|n| norm(*n) > 0.0)
        .collect();
    normals.sort_by(|a, b| norm(*b).total_cmp(&norm(*a)));
    let mut directions: Vec<P> = Vec::new();
    for n in normals {
        if directions.len() == MAX_BOX_DIRECTIONS {
            break;
        }
        let unit = scale(n, 1.0 / norm(n));
        // Opposite faces give the same box.
        if directions.iter().all(|&d| norm(cross(d, unit)) > 1e-9) {
            directions.push(unit);
        }
    }
    let mut best = box_around(&points, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    for direction in directions {
        let Some(frame) = PlaneFrame::new([0.0; 3], direction) else {
            continue;
        };
        let outline = planar_hull(points.iter().map(|&p| [dot(p, frame.u), dot(p, frame.v)]).collect());
        for k in 0..outline.len() {
            let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
            let along = [b[0] - a[0], b[1] - a[1]];
            let length = along[0].hypot(along[1]);
            if length <= 0.0 {
                continue;
            }
            let u = add(scale(frame.u, along[0] / length), scale(frame.v, along[1] / length));
            let candidate = box_around(&points, [u, cross(frame.normal, u), frame.normal]);
            if candidate.volume < best.volume {
                best = candidate;
            }
        }
    }
    Ok(best)
}

/// Differences between two meshes; the deltas are `b - a`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshComparison {
    /// Distances both ways, sampled at vertices, edge middles and triangle centres.
    pub distance: HausdorffReport,
    pub area_delta: f64,
    /// `None` when either mesh is open, because an open mesh has no volume.
    pub volume_delta: Option<f64>,
}

/// Compare two meshes in the same coordinates.
pub fn compare(a: (&[f64], &[usize]), b: (&[f64], &[usize])) -> Result<MeshComparison, InspectError> {
    triangles(a.0, a.1)?;
    triangles(b.0, b.1)?;
    let distance = hausdorff_distance_approx(&MeshView::new(a.0, a.1), &MeshView::new(b.0, b.1))
        .map_err(|e| InspectError::InvalidMesh(e.to_string()))?;
    let (ma, mb) = (manifold_core::metrics(a.0, a.1), manifold_core::metrics(b.0, b.1));
    Ok(MeshComparison {
        distance,
        area_delta: mb.surface_area - ma.surface_area,
        volume_delta: (ma.watertight && mb.watertight).then_some(mb.signed_volume - ma.signed_volume),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::fixtures::{cuboid, sphere};
    use std::f64::consts::{FRAC_PI_2, PI};

    const FLAT: FlatTolerance = FlatTolerance { angle_radians: 1e-9, distance: 1e-9 };

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9 * (1.0 + b.abs()), "{a} is not {b}");
    }
    /// Turn about a skew axis, so no face stays level.
    fn turned(positions: &[f64]) -> Vec<f64> {
        let frame = PlaneFrame::new([3.0, -2.0, 5.0], [1.0, 2.0, 3.0]).unwrap();
        positions.as_chunks::<3>().0.iter().flat_map(|&p| frame.to_world(p)).collect()
    }

    #[test]
    fn quality_of_known_triangles() {
        let h = 3f64.sqrt() / 2.0;
        let equilateral = triangle_quality(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, h, 0.0], &[0, 1, 2]).unwrap();
        close(equilateral.min_quality, 1.0);
        close(equilateral.min_angle_radians, PI / 3.0);
        assert_eq!(equilateral.histogram[QUALITY_BANDS - 1], 1);

        let (p, t) = cuboid([0.0; 3], [1.0; 3]);
        let cube = triangle_quality(&p, &t).unwrap();
        close(cube.mean_quality, h);
        close(cube.min_angle_radians, PI / 4.0);
        close(cube.max_angle_radians, FRAC_PI_2);
        close(cube.max_edge, 2f64.sqrt());
        assert_eq!(cube.histogram.iter().sum::<usize>(), 12);
    }

    #[test]
    fn quality_names_the_worst_triangle_and_skips_collapsed_ones() {
        let p = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, -1e-6, 0.0];
        let q = triangle_quality(&p, &[0, 1, 2, 0, 0, 1, 0, 3, 1]).unwrap();
        assert_eq!((q.degenerate_count, q.worst_triangle), (1, 2));
        assert!(q.min_quality < 1e-5 && q.max_angle_radians > PI - 1e-3);
        assert_eq!(triangle_quality(&p, &[0, 0, 1]), Err(InspectError::NoArea));
        assert!(matches!(triangle_quality(&p, &[0, 1, 9]), Err(InspectError::InvalidMesh(_))));
    }

    #[test]
    fn a_box_has_twelve_outer_edges_and_an_inside_out_box_inner_ones() {
        let (p, mut t) = cuboid([0.0; 3], [2.0, 3.0, 4.0]);
        let edges = sharp_edges(&p, &t, 0.5).unwrap();
        assert_eq!(edges.len(), 12);
        for e in &edges {
            close(e.angle_radians, FRAC_PI_2);
            assert!(e.convex);
        }
        // With no limit the six face diagonals appear as well.
        assert_eq!(sharp_edges(&p, &t, 0.0).unwrap().len(), 18);
        t.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(0, 1));
        assert!(sharp_edges(&p, &t, 0.5).unwrap().iter().all(|e| !e.convex));
        assert!(sharp_edges(&p, &t, f64::NAN).is_err());
    }

    #[test]
    fn a_box_has_six_flat_regions_in_any_position() {
        let (p, t) = cuboid([0.0; 3], [2.0, 3.0, 4.0]);
        for p in [p.clone(), turned(&p)] {
            let regions = flat_regions(&p, &t, FLAT).unwrap();
            let areas: Vec<f64> = regions.iter().map(|r| r.area).collect();
            for (area, expected) in areas.iter().zip([12.0, 12.0, 8.0, 8.0, 6.0, 6.0]) {
                close(*area, expected);
            }
            assert!(regions.iter().all(|r| r.triangles.len() == 2));
        }
    }

    #[test]
    fn a_curved_mesh_does_not_creep_into_one_region() {
        let (p, t) = sphere(10.0, 32, 64);
        let tolerance = FlatTolerance { angle_radians: 0.15, distance: 0.1 };
        let regions = flat_regions(&p, &t, tolerance).unwrap();
        assert_eq!(regions.iter().map(|r| r.triangles.len()).sum::<usize>(), t.len() / 3);
        for r in &regions {
            for &v in r.triangles.iter().flat_map(|&id| &t[3 * id..3 * id + 3]) {
                assert!(dot(r.normal, sub(point(&p, v), r.origin)).abs() <= 0.1);
            }
        }
        assert!(flat_regions(&p, &t, FlatTolerance { angle_radians: 2.0, distance: 0.1 }).is_err());
    }

    #[test]
    fn the_box_of_a_turned_box_is_that_box() {
        let (p, t) = cuboid([0.0; 3], [2.0, 3.0, 4.0]);
        let p = turned(&p);
        let found = oriented_bounds(&p, &t).unwrap();
        let mut size = found.size;
        size.sort_by(f64::total_cmp);
        for (a, b) in size.into_iter().zip([2.0, 3.0, 4.0]) {
            close(a, b);
        }
        close(dot(cross(found.axes[0], found.axes[1]), found.axes[2]), 1.0);
        for &q in p.as_chunks::<3>().0 {
            for k in 0..3 {
                assert!(dot(sub(q, found.center), found.axes[k]).abs() <= found.size[k] / 2.0 + 1e-9);
            }
        }
    }

    #[test]
    fn the_box_ignores_loose_vertices_and_refuses_a_flat_mesh() {
        let (mut p, t) = cuboid([0.0; 3], [1.0; 3]);
        p.extend([100.0, 100.0, 100.0]);
        close(oriented_bounds(&p, &t).unwrap().volume, 1.0);
        let flat = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        assert!(matches!(oriented_bounds(&flat, &[0, 1, 2]), Err(InspectError::Hull(_))));
        let (p, t) = sphere(5.0, 24, 48);
        assert!(oriented_bounds(&p, &t).unwrap().volume <= 1000.0 + 1e-9);
    }

    #[test]
    fn comparison_measures_growth_and_drops_the_volume_of_an_open_mesh() {
        let (p, t) = cuboid([0.0; 3], [2.0; 3]);
        let (q, u) = cuboid([-0.5; 3], [2.5; 3]);
        let same = compare((&p, &t), (&p, &t)).unwrap();
        close(same.distance.max_mm, 0.0);
        assert_eq!(same.volume_delta, Some(0.0));
        let grown = compare((&p, &t), (&q, &u)).unwrap();
        close(grown.distance.max_mm, 0.75f64.sqrt());
        close(grown.distance.min_mm, 0.5);
        close(grown.area_delta, 30.0);
        close(grown.volume_delta.unwrap(), 19.0);
        assert_eq!(compare((&p, &t), (&q, &u[3..])).unwrap().volume_delta, None);
    }
}
