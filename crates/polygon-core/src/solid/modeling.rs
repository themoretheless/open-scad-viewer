//! Native polygon construction. No spline or external CAD backend is used.
#[cfg(feature = "codec")]
#[path = "modeling/serialization.rs"]
mod serialization;
use crate::pause::{complete, pause};
use crate::solid::tessellation::{self, Options, ParametricSurface, Trim};
use crate::{BuiltMesh, Mesh, Result, check, cross, dot, norm, sub};
use planar_geometry::rings::{Region, Rings, area, regions};
pub type Point = math_core::V3;
fn unit(a: Point) -> Result<Point> {
    let l = norm(a);
    check(l > 1e-12, "Direction is zero or numerically singular")?;
    Ok(a.map(|v| v / l))
}
#[derive(Clone, Debug)]
pub struct Profile {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

impl From<Region<'_>> for Profile {
    fn from(region: Region<'_>) -> Self {
        Self {
            outer: region.outer.clone(),
            holes: region.holes.into_iter().cloned().collect(),
        }
    }
}

struct Plane {
    min: [f64; 2],
    max: [f64; 2],
}
impl ParametricSurface for Plane {
    fn domain(&self) -> [f64; 4] {
        [self.min[0], self.max[0], self.min[1], self.max[1]]
    }
    fn point(&self, u: f64, v: f64) -> Result<Point> {
        Ok([u, v, 0.])
    }
}
pub fn profile_mesh(profile: &Profile) -> Result<Mesh> {
    check(
        profile.outer.len() >= 3
            && profile.outer.len() + profile.holes.iter().map(Vec::len).sum::<usize>() <= 512,
        "Profile requires 3..512 points",
    )?;
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in profile.outer.iter().chain(profile.holes.iter().flatten()) {
        for k in 0..2 {
            check(
                p[k].is_finite() && p[k].abs() <= 1e6,
                "Invalid profile coordinates",
            )?;
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    Ok(tessellation::tessellate(
        &Plane { min, max },
        &Options {
            segments_u: 1,
            segments_v: 1,
            trim: Some(Trim {
                outer: profile.outer.clone(),
                holes: profile.holes.clone(),
            }),
            max_triangles: Some(20_000),
        },
    )?
    .mesh)
}
pub fn extrude(profile: &Profile, vector: Point) -> Result<BuiltMesh> {
    profile_mesh(profile)?.thicken(vector)
}
fn orient2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
/// Ear clipping of a simple planar ring; source vertices are preserved exactly.
fn cap(ring: &[Point]) -> Result<Vec<usize>> {
    check(
        (3..=128).contains(&ring.len()),
        "Section requires 3..128 vertices",
    )?;
    check(
        ring.iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= 1e6),
        "Invalid section coordinates",
    )?;
    let a = ring[0];
    let mut normal = [0.; 3];
    for i in 1..ring.len() - 1 {
        let n = cross(sub(ring[i], a), sub(ring[i + 1], a));
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let normal = unit(normal)?;
    let u = unit(sub(ring[1], a))?;
    let v = cross(normal, u);
    let size = ring.iter().map(|&p| norm(sub(p, a))).fold(0., f64::max);
    check(
        ring.iter()
            .all(|&p| dot(sub(p, a), normal).abs() <= size * 1e-9),
        "Loft caps require planar sections",
    )?;
    let mut points = Vec::with_capacity(ring.len());
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for &p in ring {
        let d = sub(p, a);
        let pt = [dot(d, u) / size, dot(d, v) / size];
        min[0] = min[0].min(pt[0]);
        min[1] = min[1].min(pt[1]);
        max[0] = max[0].max(pt[0]);
        max[1] = max[1].max(pt[1]);
        points.push(pt);
    }
    let normalized = points
        .iter()
        .map(|p| {
            [
                (p[0] - min[0]) / (max[0] - min[0]),
                (p[1] - min[1]) / (max[1] - min[1]),
            ]
        })
        .collect();
    tessellation::validate_loops(&[normalized])?;
    let mut remaining: Vec<_> = (0..ring.len()).collect();
    let mut triangles = Vec::with_capacity((ring.len() - 2) * 3);
    while remaining.len() > 3 {
        let mut found = false;
        for i in 0..remaining.len() {
            let a = remaining[(i + remaining.len() - 1) % remaining.len()];
            let b = remaining[i];
            let c = remaining[(i + 1) % remaining.len()];
            if orient2(points[a], points[b], points[c]) <= 1e-12 {
                continue;
            }
            if remaining.iter().any(|&j| {
                j != a
                    && j != b
                    && j != c
                    && orient2(points[a], points[b], points[j]) >= -1e-12
                    && orient2(points[b], points[c], points[j]) >= -1e-12
                    && orient2(points[c], points[a], points[j]) >= -1e-12
            }) {
                continue;
            }
            triangles.extend([a, b, c]);
            remaining.remove(i);
            found = true;
            break;
        }
        check(
            found,
            "Cannot triangulate section; remove collinear or degenerate vertices",
        )?;
    }
    triangles.extend(remaining);
    Ok(triangles)
}
fn finish(mesh: Mesh, closed: bool) -> Result<BuiltMesh> {
    let mut mesh = mesh;
    let mut report = mesh.inspect()?;
    check(
        report.degenerate_triangles == 0
            && report.non_manifold_edges == 0
            && report.orientation_conflicts == 0
            && (!closed || report.closed),
        "Construction produced invalid mesh topology",
    )?;
    if closed && report.signed_volume_mm3 < 0. {
        mesh.reverse_winding();
        report = mesh.inspect()?;
    }
    if closed {
        check(
            report.signed_volume_mm3 > 0.,
            "Construction has no positive volume",
        )?;
    }
    Ok(BuiltMesh { mesh, report })
}
pub fn loft(sections: &[Vec<Point>], caps: bool) -> Result<BuiltMesh> {
    check(
        (2..=64).contains(&sections.len()),
        "Loft requires 2..64 sections",
    )?;
    let n = sections[0].len();
    check(
        (3..=128).contains(&n) && sections.iter().all(|s| s.len() == n),
        "Loft sections require identical vertex counts, 3..128",
    )?;
    let triangles = (sections.len() - 1) * n * 2 + if caps { (n - 2) * 2 } else { 0 };
    check(triangles <= 20_000, "Loft triangle budget exceeded")?;
    for ring in sections {
        cap(ring)?;
    }
    let positions = sections.iter().flatten().flatten().copied().collect();
    let mut indices = Vec::new();
    for k in 0..sections.len() - 1 {
        for i in 0..n {
            let a = k * n + i;
            let b = k * n + (i + 1) % n;
            let c = b + n;
            let d = a + n;
            indices.extend([a, b, c, a, c, d]);
        }
    }
    if caps {
        for t in cap(&sections[0])?.as_chunks::<3>().0 {
            indices.extend([t[0], t[2], t[1]]);
        }
        let base = (sections.len() - 1) * n;
        indices.extend(cap(sections.last().unwrap())?.iter().map(|i| base + i));
    }
    finish(
        Mesh {
            positions,
            indices,
            uv: None,
        },
        caps,
    )
}
/// Rotation-minimizing frames on a polyline; 180-degree reversals are rejected.
pub fn sweep_sections(profile: &[[f64; 2]], path: &[Point], up: Point) -> Result<Vec<Vec<Point>>> {
    geometry_ops::sweep_sections(profile, path, up)
}
pub fn sweep(profile: &[[f64; 2]], path: &[Point], up: Point, caps: bool) -> Result<BuiltMesh> {
    loft(&sweep_sections(profile, path, up)?, caps)
}
/// Longest outline whose caps are cut by ear clipping. It keeps the triangles
/// that short outlines always had; its cost grows with the square of the length.
const EAR_CLIPPED: usize = 128;

/// Points or triangles that a sweep makes before it lets its host take over.
const BATCH: usize = 1 << 14;
/// Counts the work of a sweep and pauses it after every batch.
#[derive(Default)]
struct Batches(usize);
impl Batches {
    async fn done(&mut self, work: usize) {
        self.0 += work;
        if self.0 >= BATCH {
            self.0 = 0;
            pause().await;
        }
    }
}

/// The surface of a sweep with equal corners shared and without the triangles that vanished
/// where the profile meets the axis.
async fn welded(positions: Vec<f64>, indices: Vec<usize>) -> Result<Mesh> {
    pause().await;
    let mut mesh = crate::solid::proximity::weld_exact(&Mesh {
        positions,
        indices,
        uv: None,
    })?;
    mesh.indices = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
        .flatten()
        .copied()
        .collect();
    pause().await;
    Ok(mesh)
}

/// Revolve a closed r/z profile around the Z axis. Full turns are welded;
/// partial turns optionally get planar caps. Axis vertices are welded.
pub fn revolve(
    profile: &[[f64; 2]],
    angle_degrees: f64,
    segments: usize,
    caps: bool,
) -> Result<BuiltMesh> {
    complete(revolve_in_steps(profile, angle_degrees, segments, caps))
}
/// [`revolve`] for a host that takes control back between its parts.
pub async fn revolve_in_steps(
    profile: &[[f64; 2]],
    angle_degrees: f64,
    segments: usize,
    caps: bool,
) -> Result<BuiltMesh> {
    check(
        angle_degrees.is_finite()
            && angle_degrees != 0.
            && angle_degrees.abs() <= 360.
            && (1..=512).contains(&segments),
        "Invalid revolve angle or segments",
    )?;
    check(
        profile
            .iter()
            .all(|p| p[0] >= 0. && p.iter().all(|v| v.is_finite())),
        "Revolve requires nonnegative radii",
    )?;
    let full = angle_degrees.abs() == 360.;
    let n = profile.len();
    check(
        n >= 3 && n.saturating_mul(segments * 2) <= crate::MAX_MESH_TRIANGLES,
        "Revolve profile/budget exceeded",
    )?;
    let turned = |points: &[[f64; 2]], row: usize| -> Vec<Point> {
        let a = angle_degrees.to_radians() * row as f64 / segments as f64;
        let (s, c) = (a.sin(), a.cos());
        points.iter().map(|p| [p[0] * c, p[0] * s, p[1]]).collect()
    };
    // Either way refuses an outline that crosses itself.
    let long_cap = if n > EAR_CLIPPED {
        Some(planar_geometry::triangulation::triangulate_mesh_profile(
            profile,
            &[],
        )?)
    } else {
        cap(&turned(profile, 0))?;
        None
    };
    let mut batches = Batches::default();
    let rows = if full { segments } else { segments + 1 };
    let mut positions: Vec<f64> = Vec::with_capacity(3 * n * rows);
    for row in 0..rows {
        positions.extend(turned(profile, row).iter().flatten());
        batches.done(n).await;
    }
    let mut indices = Vec::with_capacity(6 * n * segments);
    for k in 0..segments {
        for i in 0..n {
            let a = k * n + i;
            let b = k * n + (i + 1) % n;
            let c = ((k + 1) % rows) * n + (i + 1) % n;
            let d = ((k + 1) % rows) * n + i;
            indices.extend([a, b, c, a, c, d]);
        }
        batches.done(n).await;
    }
    if let (Some(fill), false, true) = (&long_cap, full, caps) {
        // Welding joins the points of the caps with those of the sides.
        for row in [0, segments] {
            let base = positions.len() / 3;
            positions.extend(turned(&fill.positions, row).into_iter().flatten());
            let along = (row == segments) == (area(profile) > 0.);
            for t in fill.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| base + i as usize);
                indices.extend(if along { [a, b, c] } else { [a, c, b] });
            }
        }
    } else if !full && caps {
        for t in cap(&turned(profile, 0))?.as_chunks::<3>().0 {
            indices.extend([t[0], t[2], t[1]]);
        }
        let last = cap(&turned(profile, segments))?;
        indices.extend(last.iter().map(|i| segments * n + i));
    }
    finish(welded(positions, indices).await?, full || caps)
}

/// Revolve normalized rings, retaining holes and disconnected profile regions.
pub fn revolve_rings(rings: &Rings, angle: f64, segments: usize) -> Result<Mesh> {
    complete(revolve_rings_in_steps(rings, angle, segments))
}
/// [`revolve_rings`] for a host that takes control back between its parts.
pub async fn revolve_rings_in_steps(rings: &Rings, angle: f64, segments: usize) -> Result<Mesh> {
    check(
        angle.is_finite()
            && angle != 0.
            && angle.abs() <= 360.
            && (1..=512).contains(&segments),
        "Invalid revolve angle or segments",
    )?;
    check(
        rings
            .iter()
            .flatten()
            .all(|p| p[0] >= 0. && p.iter().all(|v| v.is_finite())),
        "Revolve requires nonnegative radii",
    )?;
    let points = rings.iter().map(Vec::len).sum::<usize>();
    check(
        points.saturating_mul(2 * segments) <= crate::MAX_MESH_TRIANGLES,
        "Revolve profile/budget exceeded",
    )?;
    let full = angle.abs() == 360.;
    check(
        !full || segments >= 3,
        "Full revolution requires at least three segments",
    )?;
    let rows = if full { segments } else { segments + 1 };
    let mut batches = Batches::default();
    let mut pieces = Vec::new();
    for region in regions(rings) {
        let base = crate::solid::primitives::triangulate(&region.into())?;
        let count = base.positions.len() / 3;
        let mut mesh = crate::solid::primitives::empty();
        for row in 0..rows {
            let theta = (angle * row as f64 / segments as f64).to_radians();
            let (s, c) = (theta.sin(), theta.cos());
            for point in base.positions.as_chunks::<3>().0 {
                mesh.positions
                    .extend([point[0] * c, point[0] * s, point[1]]);
            }
            batches.done(count).await;
        }
        for ring in base.boundary_loops()? {
            for row in 0..segments {
                let next = (row + 1) % rows;
                for edge in ring.windows(2) {
                    let a = row * count + edge[0];
                    let b = row * count + edge[1];
                    let c = next * count + edge[1];
                    let d = next * count + edge[0];
                    mesh.indices.extend([a, c, b, a, d, c]);
                }
                batches.done(ring.len()).await;
            }
        }
        if !full {
            let last = segments * count;
            for t in base.indices.as_chunks::<3>().0 {
                let caps = [t[0], t[1], t[2], last + t[2], last + t[1], last + t[0]];
                mesh.indices.extend(caps);
            }
        }
        if angle < 0. {
            mesh.reverse_winding();
        }
        pieces.push(welded(mesh.positions, mesh.indices).await?);
    }
    crate::solid::primitives::join(&pieces)
}

/// Linear extrude of closed rings (OpenSCAD-style height / twist / scale).
pub fn extrude_rings(
    rings: &Rings,
    height: f64,
    slices: usize,
    twist: f64,
    scale: [f64; 2],
    center: bool,
) -> Result<Mesh> {
    complete(extrude_rings_in_steps(
        rings, height, slices, twist, scale, center,
    ))
}
/// [`extrude_rings`] for a host that takes control back between its parts.
pub async fn extrude_rings_in_steps(
    rings: &Rings,
    height: f64,
    slices: usize,
    twist: f64,
    scale: [f64; 2],
    center: bool,
) -> Result<Mesh> {
    check(
        height.is_finite() && height > 0. && slices <= 513,
        "Invalid extrusion",
    )?;
    let straight = twist == 0. && scale == [1., 1.];
    let steps = if straight { 1 } else { slices.max(1) };
    let points = rings.iter().map(Vec::len).sum::<usize>();
    check(
        points.saturating_mul(2 * steps) <= crate::MAX_MESH_TRIANGLES,
        "Extrusion triangle budget exceeded",
    )?;
    let mut batches = Batches::default();
    let mut pieces = Vec::new();
    for region in regions(rings) {
        let base = crate::solid::primitives::triangulate(&Profile::from(region))?;
        batches.done(base.positions.len() / 3).await;
        // Whatever the shape of the sides, the straight prism has to be a solid.
        let mut m = base.thicken([0., 0., height])?.mesh;
        if !straight {
            m = twisted(&base, height, steps, twist, scale, &mut batches).await?;
        }
        if center {
            for p in m.positions.as_chunks_mut::<3>().0 {
                p[2] -= height / 2.
            }
        }
        batches.done(m.indices.len() / 3).await;
        pieces.push(m);
    }
    crate::solid::primitives::join(&pieces)
}
/// Subdivides every vertical side consistently, retaining the triangulated caps.
async fn twisted(
    base: &Mesh,
    height: f64,
    steps: usize,
    twist: f64,
    scale: [f64; 2],
    batches: &mut Batches,
) -> Result<Mesh> {
    let mut m = crate::solid::primitives::empty();
    let n = base.positions.len() / 3;
    for row in 0..=steps {
        let f = row as f64 / steps as f64;
        let a = (-twist * f).to_radians();
        let (s, c) = (a.sin(), a.cos());
        for p in base.positions.as_chunks::<3>().0 {
            let x = p[0] * (1. + (scale[0] - 1.) * f);
            let y = p[1] * (1. + (scale[1] - 1.) * f);
            m.positions.extend([x * c - y * s, x * s + y * c, height * f]);
        }
        batches.done(n).await;
    }
    let top = steps * n;
    for t in base.indices.as_chunks::<3>().0 {
        m.indices
            .extend([t[2], t[1], t[0], t[0] + top, t[1] + top, t[2] + top]);
    }
    for ring in base.boundary_loops()? {
        for row in 0..steps {
            for i in 0..ring.len() - 1 {
                let a = ring[i] + row * n;
                let b = ring[i + 1] + row * n;
                m.indices.extend([a, b, b + n, a, b + n, a + n]);
            }
            batches.done(ring.len()).await;
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_ring_inside_a_ring_keeps_both_holes() {
        // Four squares around one center: a ring, a gap and a smaller ring.
        let square = |half: f64, hole: bool| -> Vec<[f64; 2]> {
            let mut ring = vec![[10. - half, -half], [10. + half, -half], [10. + half, half], [10. - half, half]];
            if hole {
                ring.reverse();
            }
            ring
        };
        let rings = vec![square(4., false), square(1., true), square(3., true), square(2., false)];
        let area = 64. - 36. + 16. - 4.;
        let volume = |mesh: Mesh| mesh.inspect().unwrap().signed_volume_mm3;
        let straight = extrude_rings(&rings, 3., 0, 0., [1.; 2], false).unwrap();
        assert!((volume(straight) - 3. * area).abs() < 1e-9);
        let twisted = extrude_rings(&rings, 3., 90, 5., [1.; 2], false).unwrap();
        // The flat triangles of a twisted side miss it a little.
        assert!((volume(twisted) / (3. * area) - 1.).abs() < 5e-3);
        for angle in [360., 90.] {
            let turned = revolve_rings(&rings, angle, 90).unwrap();
            let exact = (angle / 360.) * std::f64::consts::TAU * 10. * area;
            assert!((volume(turned) / exact - 1.).abs() < 1e-3);
        }
    }

    #[test]
    fn revolve_rings_preserves_holes_caps_and_axis_poles() {
        let rings = vec![
            vec![[1., 0.], [4., 0.], [4., 3.], [1., 3.]],
            vec![[2., 1.], [2., 2.], [3., 2.], [3., 1.]],
        ];
        for angle in [360_f64, 90., -90.] {
            let mesh = revolve_rings(&rings, angle, 16).unwrap();
            let report = mesh.inspect().unwrap();
            assert!(report.closed);
            let expected = (45. - 5.) * 16. / 2. * (angle.abs() / 16.).to_radians().sin();
            assert!((report.signed_volume_mm3 - expected).abs() < 1e-8);
        }
        let axis = vec![vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.]]];
        for angle in [360., 90., -90.] {
            let report = revolve_rings(&axis, angle, 16).unwrap().inspect().unwrap();
            assert!(report.closed);
            assert!(report.signed_volume_mm3 > 0.);
        }
        assert!(revolve_rings(&vec![], 360., 16).unwrap().indices.is_empty());
        assert!(revolve_rings(&rings, 0., 16).is_err());
    }
    #[test]
    fn dense_twists_and_revolutions_fit_the_mesh_limit() {
        let ring: Vec<[f64; 2]> =
            (0..100).map(|i| f64::from(i) * std::f64::consts::TAU / 100.).map(|a| [9. + a.cos(), a.sin()]).collect();
        let twisted = extrude_rings(&vec![ring.clone()], 50., 400, 720., [1.; 2], false).unwrap();
        assert!(twisted.inspect().unwrap().closed && twisted.indices.len() / 3 > 80_000);
        assert!(revolve(&ring, 360., 360, true).unwrap().report.closed);
        assert!(revolve_rings(&vec![ring.clone()], 360., 360).unwrap().inspect().unwrap().closed);
        let beyond: Vec<[f64; 2]> = ring.iter().flat_map(|&p| [p; 3]).collect();
        assert!(extrude_rings(&vec![beyond], 50., 513, 720., [1.; 2], false).is_err());
    }
    #[test]
    fn a_long_outline_is_revolved_like_a_short_one() {
        let ring = |n: usize| -> Vec<[f64; 2]> {
            let at = |i: usize| i as f64 * std::f64::consts::TAU / n as f64;
            (0..n).map(at).map(|a| [20. + 5. * a.cos(), 5. * a.sin()]).collect()
        };
        // A torus and a quarter of it: length of the middle circle times the section.
        for (angle, outline) in [(360., ring(400)), (90., ring(400)), (-90., ring(129))] {
            for reversed in [false, true] {
                let mut outline = outline.clone();
                if reversed {
                    outline.reverse();
                }
                let built = revolve(&outline, angle, 240, true).unwrap();
                let exact = f64::abs(angle).to_radians() * 20. * area(&outline).abs();
                assert!(built.report.closed);
                assert!((built.report.signed_volume_mm3 / exact - 1.).abs() < 1e-3);
                let open = revolve(&outline, angle, 240, false).unwrap();
                assert_eq!(open.report.closed, angle == 360.);
            }
        }
        let mut crossed = ring(200);
        crossed.swap(10, 60);
        assert!(revolve(&crossed, 360., 100, true).is_err());
    }
    fn square() -> Vec<[f64; 2]> {
        vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
    }
    #[test]
    fn extrude_hole_and_oblique_vector() {
        let p = Profile {
            outer: square(),
            holes: vec![vec![[-0.5, -0.5], [-0.5, 0.5], [0.5, 0.5], [0.5, -0.5]]],
        };
        let m = extrude(&p, [1., 2., 3.]).unwrap();
        assert!(m.report.closed);
        assert!((m.report.signed_volume_mm3 - 9.).abs() < 1e-9);
    }
    #[test]
    fn loft_concave_sections() {
        let p = [[0., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]];
        let sections = [0., 3.].map(|z| p.iter().map(|p| [p[0], p[1], z]).collect());
        let m = loft(&sections, true).unwrap();
        assert!((m.report.signed_volume_mm3 - 9.).abs() < 1e-9);
    }
    #[test]
    fn sweep_straight_and_curved() {
        let m = sweep(&square(), &[[0.; 3], [0., 0., 5.]], [1., 0., 0.], true).unwrap();
        assert!((m.report.signed_volume_mm3 - 20.).abs() < 1e-9);
        assert!(
            sweep(
                &square(),
                &[[0.; 3], [0., 0., 5.], [3., 0., 8.]],
                [1., 0., 0.],
                true
            )
            .unwrap()
            .report
            .closed
        );
    }
    #[test]
    fn extrude_rings_difference_volume() {
        let a = vec![vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]]];
        let b = vec![vec![[1., 1.], [3., 1.], [3., 3.], [1., 3.]]];
        let r = planar_geometry::rings::planar(&a, &b, "difference").unwrap();
        let m = extrude_rings(&r, 2., 1, 0., [1., 1.], false).unwrap();
        assert!((m.inspect().unwrap().signed_volume_mm3 - 24.).abs() < 1e-8);
    }
    #[test]
    fn revolve_full_and_partial() {
        let p = vec![[1., 0.], [2., 0.], [2., 3.], [1., 3.]];
        let full = revolve(&p, 360., 32, true).unwrap();
        assert!(full.report.closed);
        assert!((full.report.signed_volume_mm3 - 9. * std::f64::consts::PI).abs() < 0.2);
        assert!(revolve(&p, 90., 8, true).unwrap().report.closed);
    }
}
