//! Shapes with known distances, scans of them by a ring of cameras, and the checks
//! every closed body has to pass.
use super::*;
use std::collections::HashMap;

pub type Shape<'a> = &'a dyn Fn(V3) -> f64;
pub const SIDE: usize = 120;

// --- shapes as distance functions, positive outside ---

pub fn ball(p: V3, center: V3, radius: f64) -> f64 {
    norm(sub(p, center)) - radius
}
pub fn cuboid(p: V3, center: V3, half: V3) -> f64 {
    let d: V3 = std::array::from_fn(|k| (p[k] - center[k]).abs() - half[k]);
    norm(d.map(|v| v.max(0.))) + d[0].max(d[1]).max(d[2]).min(0.)
}
pub fn ring(p: V3, large: f64, small: f64) -> f64 {
    let d = (p[0] * p[0] + p[1] * p[1]).sqrt() - large;
    (d * d + p[2] * p[2]).sqrt() - small
}
/// Upright cylinder from `low` to `high`.
pub fn cylinder(p: V3, radius: f64, low: f64, high: f64) -> f64 {
    let d = [
        (p[0] * p[0] + p[1] * p[1]).sqrt() - radius,
        (p[2] - (low + high) / 2.).abs() - (high - low) / 2.,
    ];
    (d[0].max(0.).powi(2) + d[1].max(0.).powi(2)).sqrt() + d[0].max(d[1]).min(0.)
}

// --- cameras and patches ---

pub fn look(from: V3, to: V3) -> Camera {
    let unit = |v: V3| scale(v, 1. / norm(v));
    let z = unit(sub(to, from));
    let up = if z[2].abs() > 0.95 {
        [0., 1., 0.]
    } else {
        [0., 0., 1.]
    };
    let x = unit(cross(z, up));
    let y = cross(z, x);
    let mut camera = Camera::identity(SIDE as f64 * 1.3, SIDE as f64 / 2., SIDE as f64 / 2.);
    camera.rotation = [x, y, z];
    camera.translation = scale(mv(camera.rotation, from), -1.);
    camera
}
/// Rings of cameras at the given heights above the horizon, in degrees.
pub fn cameras(center: V3, distance: f64, rings: &[(f64, usize)]) -> Vec<Camera> {
    let mut all = Vec::new();
    for (ri, &(elevation, count)) in rings.iter().enumerate() {
        let e = elevation.to_radians();
        for i in 0..count {
            let a = TAU * (i as f64 + 0.37 * ri as f64) / count as f64;
            let d = [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()];
            all.push(look(add(center, scale(d, distance)), center));
        }
    }
    all
}
pub fn all_around(center: V3, distance: f64) -> Vec<Camera> {
    cameras(
        center,
        distance,
        &[(-65., 5), (-25., 9), (15., 9), (50., 8), (88., 1)],
    )
}
pub fn from_above(center: V3, distance: f64) -> Vec<Camera> {
    cameras(center, distance, &[(20., 10), (45., 9), (70., 5), (89., 1)])
}
pub fn sparse(cameras: &[Camera]) -> Reconstruction {
    Reconstruction {
        cameras: cameras.iter().cloned().map(Some).collect(),
        points: vec![],
        input_images: cameras.len(),
        reprojection_rmse: 0.,
    }
}

struct Noise(u64);
impl Noise {
    /// Nearly normal, with a spread of one.
    fn next(&mut self) -> f64 {
        let mut sum = 0.;
        for _ in 0..12 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            sum += (self.0 >> 11) as f64 / (1u64 << 53) as f64;
        }
        sum - 6.
    }
}

pub fn normal_of(shape: Shape, p: V3) -> V3 {
    let g: V3 = std::array::from_fn(|k| {
        let mut d = [0.; 3];
        d[k] = 1e-5;
        shape(add(p, d)) - shape(sub(p, d))
    });
    scale(g, 1. / norm(g).max(1e-300))
}

/// Patches of all cameras. `missing` marks surface that matching failed on; it still
/// hides what is behind it. Noise is a length along the ray.
pub fn scan(shape: Shape, cameras: &[Camera], noise: f64, missing: &dyn Fn(V3) -> bool) -> Surface {
    scan_with_views(shape, cameras, noise, missing).0
}
/// The same with the depths that every camera measured.
pub fn scan_with_views(
    shape: Shape,
    cameras: &[Camera],
    noise: f64,
    missing: &dyn Fn(V3) -> bool,
) -> (Surface, Vec<ViewDepth>) {
    let mut views = Vec::new();
    let mut random = Noise(0x9e3779b97f4a7c15);
    let mut out = Surface::default();
    for (image, camera) in cameras.iter().enumerate() {
        let from = camera.center();
        let back = tr(camera.rotation);
        let mut ids = vec![u32::MAX; SIDE * SIDE];
        let mut depth = vec![0.; SIDE * SIDE];
        for i in 0..SIDE * SIDE {
            let pixel = [(i % SIDE) as f64, (i / SIDE) as f64];
            let ray = mv(back, camera.ray(pixel));
            let length = norm(ray);
            let mut t = 0.;
            let mut hit = false;
            for _ in 0..400 {
                let d = shape(add(from, scale(ray, t)));
                if d < 1e-6 {
                    hit = true;
                    break;
                }
                t += d / length;
                if t * length > 30. {
                    break;
                }
            }
            let p = add(from, scale(ray, t));
            if !hit || missing(p) || -dot(normal_of(shape, p), ray) < 0.2 * length {
                continue;
            }
            let p = add(p, scale(ray, random.next() * noise / length));
            depth[i] = t;
            ids[i] = out.positions.len() as u32;
            out.positions.push(p);
            out.colors.push(paint(p));
        }
        views.push(ViewDepth {
            image,
            width: SIDE,
            height: SIDE,
            step: 1.,
            depth: depth.iter().map(|&d| d as f32).collect(),
        });
        for y in 0..SIDE - 1 {
            for x in 0..SIDE - 1 {
                let i = y * SIDE + x;
                for t in [[i, i + SIDE, i + 1], [i + 1, i + SIDE, i + SIDE + 1]] {
                    let near = t.iter().map(|&j| depth[j]).fold(f64::INFINITY, f64::min);
                    let far = t.iter().map(|&j| depth[j]).fold(0., f64::max);
                    if t.iter().all(|&j| ids[j] != u32::MAX) && far - near < near * 0.05 {
                        out.triangles.push(t.map(|j| ids[j]));
                    }
                }
            }
        }
    }
    (out, views)
}
/// A scan of an object on a table, without the triangles that span the step between
/// the two. Noise does not change which triangles there are, so a scan without noise
/// tells which of them leave the true surface.
pub fn scan_on_table(
    shape: Shape,
    cameras: &[Camera],
    noise: f64,
    missing: &dyn Fn(V3) -> bool,
) -> Surface {
    let clean = scan(shape, cameras, 0., missing);
    let mut surface = scan(shape, cameras, noise, missing);
    assert_eq!(surface.triangles, clean.triangles);
    surface.triangles.retain(|t| {
        (0..3).all(|k| {
            let ends = [t[k], t[(k + 1) % 3]].map(|i| clean.positions[i as usize]);
            shape(scale(add(ends[0], ends[1]), 0.5)).abs() < 0.004
        })
    });
    surface
}
pub fn paint(p: V3) -> [u8; 3] {
    p.map(|v| (128. + 60. * v).clamp(0., 255.) as u8)
}
pub fn nothing(_: V3) -> bool {
    false
}

// --- checks ---

/// Every edge twice in opposite directions, one fan per vertex, no flat triangle.
pub fn assert_closed(closed: &ClosedSurface) {
    let s = &closed.surface;
    let n = s.positions.len();
    assert_eq!(s.colors.len(), n);
    assert_eq!(closed.vertex_origin.len(), n);
    let mut next: HashMap<(u32, u32), u32> = HashMap::new();
    let mut degree = vec![0usize; n];
    for t in &s.triangles {
        for k in 0..3 {
            let edge = (t[k], t[(k + 1) % 3]);
            assert!(
                next.insert(edge, t[(k + 2) % 3]).is_none(),
                "edge used twice one way"
            );
            degree[t[k] as usize] += 1;
        }
        let p = t.map(|i| s.positions[i as usize]);
        let area = norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) / 2.;
        assert!(
            area > 1e-5 * closed.report.spacing.powi(2),
            "flat triangle {area}"
        );
    }
    assert!(
        next.keys().all(|&(a, b)| next.contains_key(&(b, a))),
        "open edge"
    );
    let mut first = vec![u32::MAX; n];
    for t in &s.triangles {
        for k in 0..3 {
            first[t[k] as usize] = t[(k + 1) % 3];
        }
    }
    for v in 0..n {
        let (start, mut at, mut count) = (first[v], first[v], 0);
        assert_ne!(start, u32::MAX, "unused vertex");
        loop {
            at = next[&(v as u32, at)];
            count += 1;
            if at == start || count > degree[v] {
                break;
            }
        }
        assert_eq!(count, degree[v], "pinched vertex");
    }
    let volume: f64 = s
        .triangles
        .iter()
        .map(|t| {
            let p = t.map(|i| sub(s.positions[i as usize], s.positions[0]));
            dot(p[0], cross(p[1], p[2])) / 6.
        })
        .sum();
    assert!(volume > 0.);
    assert!((volume - closed.report.signed_volume).abs() < 1e-6 * volume);
    assert!(closed.report.body_volumes.iter().all(|&v| v > 0.));
}
/// Euler number over all bodies: two per ball, zero per ring.
pub fn euler(s: &Surface) -> i64 {
    s.positions.len() as i64 - s.triangles.len() as i64 / 2
}

#[derive(Debug)]
pub struct Fit {
    /// Vertices marked as observed against the true shape, in grid steps.
    pub mean: f64,
    pub p99: f64,
    /// Share of the area marked as filled.
    pub filled: f64,
    /// Volume error as a share of the true volume.
    pub volume: f64,
}
pub fn measure(closed: &ClosedSurface, shape: Shape, volume: f64) -> Fit {
    let r = &closed.report;
    let mut d: Vec<f64> = closed
        .surface
        .positions
        .iter()
        .zip(&closed.vertex_origin)
        .filter(|(_, o)| **o == Origin::Observed)
        .map(|(&p, _)| shape(p).abs() / r.spacing)
        .collect();
    d.sort_by(f64::total_cmp);
    Fit {
        mean: d.iter().sum::<f64>() / d.len().max(1) as f64,
        p99: d.get(d.len() * 99 / 100).copied().unwrap_or(0.),
        filled: r.filled_share,
        volume: r.signed_volume / volume - 1.,
    }
}
pub fn close(surface: &Surface, cameras: &[Camera], options: &ClosedOptions) -> ClosedSurface {
    let start = std::time::Instant::now();
    let closed = close_surface(surface, &sparse(cameras), options, |_, _, _| true).unwrap();
    println!(
        "{} triangles in, {} out, {:.2} s, {:?}",
        surface.triangles.len(),
        closed.surface.triangles.len(),
        start.elapsed().as_secs_f64(),
        closed.report
    );
    assert_closed(&closed);
    closed
}
pub fn cells(cells: usize) -> ClosedOptions {
    ClosedOptions {
        cells,
        ..Default::default()
    }
}
pub fn on_plane(cells: usize, offset: f64) -> ClosedOptions {
    ClosedOptions {
        cells,
        base: BaseSupport::Plane(BasePlane {
            normal: [0., 0., 2.],
            offset: 2. * offset,
        }),
        ..Default::default()
    }
}
pub fn to_triangle(p: V3, [a, b, c]: [V3; 3]) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    let inside = [(a, b), (b, c), (c, a)]
        .iter()
        .all(|&(a, b)| dot(cross(sub(b, a), sub(p, a)), n) >= 0.);
    if inside {
        return dot(sub(p, a), n).abs() / norm(n);
    }
    [(a, b), (b, c), (c, a)]
        .iter()
        .map(|&(a, b)| {
            let d = sub(b, a);
            let t = (dot(sub(p, a), d) / dot(d, d)).clamp(0., 1.);
            norm(sub(p, add(a, scale(d, t))))
        })
        .fold(f64::INFINITY, f64::min)
}
/// True mean and 95 percent distance from input vertices to the closed triangles.
pub fn input_distance(input: &Surface, closed: &ClosedSurface) -> (f64, f64) {
    let s = &closed.surface;
    let step = input.positions.len() / 1500 + 1;
    let mut d: Vec<f64> = input
        .positions
        .iter()
        .step_by(step)
        .map(|&p| {
            s.triangles
                .iter()
                .map(|t| t.map(|i| s.positions[i as usize]))
                .filter(|t| norm(sub(t[0], p)) < 6. * closed.report.spacing)
                .map(|t| to_triangle(p, t))
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    d.sort_by(f64::total_cmp);
    (
        d.iter().sum::<f64>() / d.len() as f64,
        d[d.len() * 95 / 100],
    )
}
/// Observed vertices must lie on the truth: tight on average, and at edges, where a
/// grid rounds, still within a fraction of a step.
pub fn assert_fit(fit: &Fit, filled: std::ops::Range<f64>, volume: std::ops::Range<f64>) {
    println!("{fit:?}");
    assert!(fit.mean < 0.07, "{fit:?}");
    assert!(fit.p99 < 0.4, "{fit:?}");
    assert!(filled.contains(&fit.filled), "{fit:?}");
    assert!(volume.contains(&fit.volume), "{fit:?}");
}
