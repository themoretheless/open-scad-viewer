//! Small analytic scenes and a ray caster that paints photos of them from a
//! colour known at every point of the surface.
use math_core::*;
use photogrammetry_core::{Image, calibration::Calibration, camera::Camera, dense::Surface};

pub type Paint = fn(V3, usize) -> [f64; 3];

/// Triangle mesh whose parts (objects) may have different paint.
#[derive(Default)]
pub struct Scene {
    pub surface: Surface,
    pub object: Vec<usize>,
}
impl Scene {
    pub fn quad(&mut self, object: usize, corner: V3, u: V3, v: V3, n: usize) {
        let base = self.surface.positions.len() as u32;
        for j in 0..=n {
            for i in 0..=n {
                let p = add(
                    corner,
                    add(scale(u, i as f64 / n as f64), scale(v, j as f64 / n as f64)),
                );
                self.surface.positions.push(p);
                self.surface.colors.push([10, 20, 30]);
            }
        }
        let row = n as u32 + 1;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = base + j * row + i;
                self.surface.triangles.push([a, a + 1, a + row]);
                self.surface.triangles.push([a + 1, a + row + 1, a + row]);
                self.object.extend([object; 2]);
            }
        }
    }
    /// Six faces that look outwards.
    pub fn block(&mut self, object: usize, low: V3, high: V3, n: usize) {
        let d = sub(high, low);
        let (x, y, z) = ([d[0], 0., 0.], [0., d[1], 0.], [0., 0., d[2]]);
        for (corner, u, v) in [
            (low, y, x),
            (add(low, z), x, y),
            (low, z, y),
            (add(low, x), y, z),
            (low, x, z),
            (add(low, y), z, x),
        ] {
            self.quad(object, corner, u, v, n);
        }
    }
    pub fn ball(radius: f64, rings: usize) -> Self {
        let mut scene = Self::default();
        let s = &mut scene.surface;
        let sides = rings * 2;
        for j in 0..=rings {
            for i in 0..sides {
                let a = std::f64::consts::PI * j as f64 / rings as f64;
                let b = std::f64::consts::TAU * i as f64 / sides as f64;
                s.positions.push([
                    radius * a.sin() * b.cos(),
                    radius * a.sin() * b.sin(),
                    radius * a.cos(),
                ]);
                s.colors.push([10, 20, 30]);
            }
        }
        for j in 0..rings {
            for i in 0..sides {
                let at = |j: usize, i: usize| (j * sides + i % sides) as u32;
                let (a, b, c, d) = (at(j, i), at(j + 1, i), at(j + 1, i + 1), at(j, i + 1));
                if j + 1 < rings {
                    s.triangles.push([a, b, c]);
                }
                if j > 0 {
                    s.triangles.push([a, c, d]);
                }
            }
        }
        scene.object = vec![0; s.triangles.len()];
        scene
    }
    pub fn hit(&self, origin: V3, ray: V3) -> Option<(V3, usize)> {
        let mut best = f64::INFINITY;
        let mut object = 0;
        for (t, triangle) in self.surface.triangles.iter().enumerate() {
            let [a, b, c] = triangle.map(|i| self.surface.positions[i as usize]);
            let (e, f) = (sub(b, a), sub(c, a));
            let h = cross(ray, f);
            let det = dot(e, h);
            if det.abs() < 1e-14 {
                continue;
            }
            let s = sub(origin, a);
            let u = dot(s, h) / det;
            let q = cross(s, e);
            let v = dot(ray, q) / det;
            let z = dot(f, q) / det;
            if u >= -1e-9 && v >= -1e-9 && u + v <= 1. + 1e-9 && z > 1e-6 && z < best {
                best = z;
                object = self.object[t];
            }
        }
        best.is_finite()
            .then(|| (add(origin, scale(ray, best)), object))
    }
    pub fn photo(
        &self,
        camera: &Camera,
        lens: Option<&Calibration>,
        paint: Paint,
        side: usize,
    ) -> Image {
        let center = camera.center();
        let turn = tr(camera.rotation);
        let mut rgb = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let pixel = [x as f64, y as f64];
                let ray = lens.map_or(camera.ray(pixel), |lens| straighten(lens, pixel));
                let color = self
                    .hit(center, mv(turn, ray))
                    .map_or([255., 0., 255.], |(p, object)| paint(p, object));
                rgb.extend(color.map(|v| v.round().clamp(0., 255.) as u8));
            }
        }
        Image {
            width: side,
            height: side,
            rgb,
            focal: camera.focal,
        }
    }
    pub fn photos(&self, cameras: &[Camera], paint: Paint, side: usize) -> Vec<Image> {
        cameras
            .iter()
            .map(|c| self.photo(c, None, paint, side))
            .collect()
    }
}

pub fn straighten(lens: &Calibration, pixel: [f64; 2]) -> V3 {
    let start = [
        (pixel[0] - lens.cx) / lens.fx,
        (pixel[1] - lens.cy) / lens.fy,
    ];
    let mut ray = start;
    for _ in 0..200 {
        let r2 = ray[0] * ray[0] + ray[1] * ray[1];
        let radial = 1. + r2 * (lens.k1 + r2 * lens.k2);
        ray = [start[0] / radial, start[1] / radial];
    }
    [ray[0], ray[1], 1.]
}

pub fn look(from: V3, to: V3, focal: f64, side: usize) -> Camera {
    let z = unit(sub(to, from));
    let up = if z[2].abs() > 0.9 {
        [0., 1., 0.]
    } else {
        [0., 0., 1.]
    };
    let x = unit(cross(z, up));
    let rotation = [x, cross(z, x), z];
    Camera {
        rotation,
        translation: scale(mv(rotation, from), -1.),
        focal,
        cx: side as f64 / 2.,
        cy: side as f64 / 2.,
    }
}

/// Cameras all around at three heights.
pub fn around(distance: f64, count: usize, focal: f64, side: usize) -> Vec<Camera> {
    let mut cameras = Vec::new();
    for lift in [-0.9f64, 0., 0.9] {
        for i in 0..count {
            let a = std::f64::consts::TAU * (i as f64 + 0.3) / count as f64;
            let from = [
                distance * a.cos() * lift.cos(),
                distance * a.sin() * lift.cos(),
                distance * lift.sin(),
            ];
            cameras.push(look(from, [0.; 3], focal, side));
        }
    }
    cameras
}

/// Photos of a whole ball around the origin, without going through triangles.
pub fn ball_photos(cameras: &[Camera], radius: f64, paint: Paint, side: usize) -> Vec<Image> {
    let photo = |c: &Camera| {
        let (center, turn) = (c.center(), tr(c.rotation));
        let mut rgb = Vec::new();
        for i in 0..side * side {
            let ray = unit(mv(turn, c.ray([(i % side) as f64, (i / side) as f64])));
            let b = dot(center, ray);
            let d = b * b - dot(center, center) + radius * radius;
            let color = if d > 0. {
                paint(add(center, scale(ray, -b - d.sqrt())), 0)
            } else {
                [255., 0., 255.]
            };
            rgb.extend(color.map(|v| v.round() as u8));
        }
        Image {
            width: side,
            height: side,
            rgb,
            focal: c.focal,
        }
    };
    cameras.iter().map(photo).collect()
}
