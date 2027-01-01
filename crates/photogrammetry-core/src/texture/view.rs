//! One photo as seen from the surface: projection with the lens, and a depth
//! buffer that tells whether a surface point is really visible there.
use super::{AtlasOptions, mesh::Mesh, work::Work};
use crate::{Image, Result, calibration::Calibration, camera::Camera, math::*};

/// Largest side of a depth buffer. Only a lens with strong barrel distortion
/// needs more than the photo itself, because straight edges are kept straight.
const MAX_DEPTH_SIDE: usize = 4096;

/// Pixels searched around an outline point for a clean colour.
const RIM_REACH: isize = 3;

pub(super) struct View<'a> {
    pub image: &'a Image,
    pub camera: &'a Camera,
    lens: Option<&'a Calibration>,
    /// Squared ray radius beyond which the lens polynomial folds back.
    lens_limit: f64,
    near: f64,
    /// The depth buffer lives in undistorted pixels: sample (i, j) stands at
    /// `origin + step * (i, j)`.
    origin: [f64; 2],
    step: f64,
    width: usize,
    height: usize,
    tolerance: [f64; 2],
    margin: isize,
}

/// How well a photo shows a surface point.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sight {
    Hidden,
    /// Visible, but the outline of the surface is so close that the background
    /// may be mixed into the colour.
    Rim,
    Clear,
}

/// First squared radius at which the radial polynomial stops growing. Rays
/// beyond it would land inside the photo a second time.
fn fold_limit(lens: &Calibration) -> f64 {
    for i in 1..=2000 {
        let r2 = (i as f64 * 0.01).powi(2);
        let slope = 1. + r2 * (3. * lens.k1 + r2 * (5. * lens.k2 + r2 * 7. * lens.k3));
        if slope <= 1e-3 {
            return ((i - 1) as f64 * 0.01).powi(2);
        }
    }
    400.
}

/// Ray of a measured pixel, by Newton steps on the lens model.
fn unproject(lens: &Calibration, pixel: [f64; 2], limit: f64) -> Option<[f64; 2]> {
    let mut ray = [
        (pixel[0] - lens.cx) / lens.fx,
        (pixel[1] - lens.cy) / lens.fy,
    ];
    let radius = ray[0].hypot(ray[1]);
    if radius * radius > limit {
        let s = 0.9 * limit.sqrt() / radius;
        ray = [ray[0] * s, ray[1] * s];
    }
    for _ in 0..40 {
        let at = lens.project_ray(ray)?;
        let miss = [pixel[0] - at[0], pixel[1] - at[1]];
        if miss[0].hypot(miss[1]) < 1e-3 {
            return (ray[0] * ray[0] + ray[1] * ray[1] <= limit).then_some(ray);
        }
        let h = 1e-6;
        let dx = lens.project_ray([ray[0] + h, ray[1]])?;
        let dy = lens.project_ray([ray[0], ray[1] + h])?;
        let (a, b) = ((dx[0] - at[0]) / h, (dy[0] - at[0]) / h);
        let (c, d) = ((dx[1] - at[1]) / h, (dy[1] - at[1]) / h);
        let det = a * d - b * c;
        if det.abs() < 1e-9 {
            return None;
        }
        ray[0] += (d * miss[0] - b * miss[1]) / det;
        ray[1] += (a * miss[1] - c * miss[0]) / det;
    }
    None
}

impl<'a> View<'a> {
    /// `size` is the extent of the scene; it only sets how close to the camera
    /// plane a triangle may come before it is cut.
    pub fn new(
        image: &'a Image,
        camera: &'a Camera,
        lens: Option<&'a Calibration>,
        size: f64,
        options: &AtlasOptions,
    ) -> Self {
        let mut view = Self {
            image,
            camera,
            lens,
            lens_limit: lens.map_or(f64::INFINITY, fold_limit),
            near: size * 1e-6,
            origin: [0.; 2],
            step: 1.,
            width: image.width,
            height: image.height,
            tolerance: [
                options.depth_tolerance_pixels,
                options.relative_depth_tolerance,
            ],
            margin: options.occlusion_margin as isize,
        };
        if let Some(lens) = lens {
            view.cover_lens(lens);
        }
        view
    }
    /// Undistorted rectangle that holds every pixel of the distorted photo.
    fn cover_lens(&mut self, lens: &Calibration) {
        let (w, h) = (self.image.width as f64 - 1., self.image.height as f64 - 1.);
        let mut low = [0f64; 2];
        let mut high = [w, h];
        for i in 0..=32 {
            let t = i as f64 / 32.;
            for pixel in [[t * w, 0.], [t * w, h], [0., t * h], [w, t * h]] {
                let Some(ray) = unproject(lens, pixel, self.lens_limit) else {
                    continue;
                };
                let p = self.flat([ray[0], ray[1], 1.]);
                for k in 0..2 {
                    low[k] = low[k].min(p[k] - 2.);
                    high[k] = high[k].max(p[k] + 2.);
                }
            }
        }
        let span = (high[0] - low[0]).max(high[1] - low[1]);
        self.step = (span / (MAX_DEPTH_SIDE - 1) as f64).max(1.);
        self.origin = low;
        self.width = (((high[0] - low[0]) / self.step).ceil() as usize + 1).min(MAX_DEPTH_SIDE);
        self.height = (((high[1] - low[1]) / self.step).ceil() as usize + 1).min(MAX_DEPTH_SIDE);
    }
    /// Undistorted pixel of a point in the camera frame; the depth must be positive.
    pub fn flat(&self, p: V3) -> [f64; 2] {
        [
            self.camera.focal * p[0] / p[2] + self.camera.cx,
            self.camera.focal * p[1] / p[2] + self.camera.cy,
        ]
    }
    /// Undistorted pixel used as chart coordinate, refused close to or behind
    /// the camera and far outside the photo, where perspective explodes.
    pub fn chart_point(&self, world: V3) -> Option<[f64; 2]> {
        let p = self.camera.camera_point(world);
        if p[2] <= self.near {
            return None;
        }
        let q = self.flat(p);
        let (w, h) = (self.image.width as f64, self.image.height as f64);
        (q[0] > -w && q[0] < 2. * w && q[1] > -h && q[1] < 2. * h).then_some(q)
    }
    /// Pixel in the photo as taken, lens included; None outside the raster.
    pub fn pixel(&self, p: V3) -> Option<[f64; 2]> {
        if p[2] <= self.near {
            return None;
        }
        let uv = match self.lens {
            // Not the camera's own projection: it refuses small depths in
            // scene units, and a scene may be of any size.
            None => self.flat(p),
            Some(lens) => {
                let ray = [p[0] / p[2], p[1] / p[2]];
                if ray[0] * ray[0] + ray[1] * ray[1] > self.lens_limit {
                    return None;
                }
                lens.project_ray(ray)?
            }
        };
        let (w, h) = (self.image.width as f64 - 1., self.image.height as f64 - 1.);
        // False for numbers that are not finite, too.
        (uv[0] >= 0. && uv[1] >= 0. && uv[0] <= w && uv[1] <= h).then_some(uv)
    }
    /// Planes `normal * p = offset` in the camera frame that bound what the
    /// depth buffer covers; inside is above the offset.
    pub fn frustum(&self) -> [(V3, f64); 5] {
        let c = self.camera;
        let low = self.origin;
        let high = [
            low[0] + (self.width - 1) as f64 * self.step,
            low[1] + (self.height - 1) as f64 * self.step,
        ];
        [
            ([0., 0., 1.], self.near * 1.001),
            ([c.focal, 0., c.cx - low[0]], 0.),
            ([-c.focal, 0., high[0] - c.cx], 0.),
            ([0., c.focal, c.cy - low[1]], 0.),
            ([0., -c.focal, high[1] - c.cy], 0.),
        ]
    }
    fn tolerance(&self, z: f64) -> f64 {
        (self.tolerance[0] * self.step * z / self.camera.focal).max(self.tolerance[1] * z)
    }
    /// Depth of the plane `normal * x = offset` along a depth-buffer sample.
    fn plane_depth(&self, normal: V3, offset: f64, x: f64, y: f64) -> f64 {
        let ray = self.camera.ray([
            self.origin[0] + x * self.step,
            self.origin[1] + y * self.step,
        ]);
        offset / dot(normal, ray)
    }

    /// Nearest depth per sample. Each triangle grows by half a sample so that
    /// features thinner than a pixel still hide what is behind them. Triangles
    /// without area have no plane, so their depths would be wrong; the triangles
    /// around them cover the same pixels.
    pub fn depth_buffer(&self, mesh: &Mesh, work: &mut Work) -> Result<Vec<f32>> {
        let mut depth = vec![f32::INFINITY; self.width * self.height];
        let surface = mesh.surface;
        let points: Vec<V3> = surface
            .positions
            .iter()
            .map(|&p| self.camera.camera_point(p))
            .collect();
        for (t, &empty) in surface.triangles.iter().zip(&mesh.empty) {
            work.spend(4)?;
            if empty {
                continue;
            }
            let p = t.map(|i| points[i as usize]);
            self.draw(p, &mut depth, work)?;
        }
        Ok(depth)
    }
    fn draw(&self, p: [V3; 3], depth: &mut [f32], work: &mut Work) -> Result<()> {
        let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        if p.iter().all(|q| q[2] <= self.near) || norm(normal) == 0. {
            return Ok(());
        }
        let offset = dot(normal, p[0]);
        // Cut at the near plane: a wall that passes beside the camera still hides.
        let mut polygon = [[0.; 2]; 4];
        let mut count = 0;
        let (mut near, mut far) = (f64::INFINITY, 0f64);
        let mut put = |q: V3| {
            let uv = self.flat(q);
            polygon[count] = [
                (uv[0] - self.origin[0]) / self.step,
                (uv[1] - self.origin[1]) / self.step,
            ];
            count += 1;
            near = near.min(q[2]);
            far = far.max(q[2]);
        };
        for i in 0..3 {
            let (a, b) = (p[i], p[(i + 1) % 3]);
            if a[2] > self.near {
                put(a);
            }
            if (a[2] > self.near) != (b[2] > self.near) {
                let t = (self.near - a[2]) / (b[2] - a[2]);
                let mut q = add(a, scale(sub(b, a), t));
                q[2] = self.near;
                put(q);
            }
        }
        let polygon = &polygon[..count];
        let (mut top, mut bottom) = (f64::INFINITY, f64::NEG_INFINITY);
        for q in polygon {
            top = top.min(q[1]);
            bottom = bottom.max(q[1]);
        }
        let first = (top - 0.5).ceil().max(0.);
        let last = (bottom + 0.5).floor().min(self.height as f64 - 1.);
        if first > last {
            return Ok(());
        }
        for y in first as usize..=last as usize {
            let row = (y as f64).clamp(top, bottom);
            let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
            for i in 0..count {
                let (a, b) = (polygon[i], polygon[(i + 1) % count]);
                if row < a[1].min(b[1]) || row > a[1].max(b[1]) {
                    continue;
                }
                if a[1] == b[1] {
                    left = left.min(a[0].min(b[0]));
                    right = right.max(a[0].max(b[0]));
                } else {
                    let x = a[0] + (b[0] - a[0]) * (row - a[1]) / (b[1] - a[1]);
                    left = left.min(x);
                    right = right.max(x);
                }
            }
            let from = (left - 0.5).ceil().max(0.);
            let to = (right + 0.5).floor().min(self.width as f64 - 1.);
            if from > to {
                continue;
            }
            work.spend((to - from) as u64 + 1)?;
            for x in from as usize..=to as usize {
                let z = self.plane_depth(normal, offset, x as f64, y as f64);
                let z = if z > 0. { z.clamp(near, far) } else { near } as f32;
                let cell = &mut depth[y * self.width + x];
                *cell = cell.min(z);
            }
        }
        Ok(())
    }

    /// What the photo shows around `p`, a point of the plane with camera-frame
    /// `normal`. The whole bilinear footprint plus a margin is checked, so no
    /// colour of an occluder leaks in.
    pub fn sight(&self, depth: &[f32], p: V3, normal: V3) -> Sight {
        let q = self.flat(p);
        let x = (q[0] - self.origin[0]) / self.step;
        let y = (q[1] - self.origin[1]) / self.step;
        if !(x >= -1. && y >= -1. && x <= self.width as f64 && y <= self.height as f64) {
            return Sight::Hidden;
        }
        let tolerance = self.tolerance(p[2]);
        let offset = dot(normal, p);
        let (bx, by) = (x.floor() as isize, y.floor() as isize);
        let mut sight = Sight::Clear;
        for j in by - self.margin..=by + 1 + self.margin {
            for i in bx - self.margin..=bx + 1 + self.margin {
                if i < 0 || j < 0 || i >= self.width as isize || j >= self.height as isize {
                    continue;
                }
                let stored = depth[j as usize * self.width + i as usize] as f64;
                let plane = self.plane_depth(normal, offset, i as f64, j as f64);
                let plane = if plane > 0. { plane } else { p[2] };
                // On the far side of a slope the surface may bend away from its
                // plane, so the point's own depth is the stricter honest bound.
                if stored < plane.min(p[2]) - tolerance {
                    return Sight::Hidden;
                }
                if stored > plane.max(p[2]) + tolerance {
                    sight = Sight::Rim;
                }
            }
        }
        sight
    }
    /// True when the surface really continues at `p`, not just its plane.
    pub fn on_surface(&self, depth: &[f32], p: V3) -> bool {
        let q = self.flat(p);
        let x = ((q[0] - self.origin[0]) / self.step).round();
        let y = ((q[1] - self.origin[1]) / self.step).round();
        if !(x >= 0. && y >= 0. && x < self.width as f64 && y < self.height as f64) {
            return false;
        }
        let stored = depth[y as usize * self.width + x as usize] as f64;
        (stored - p[2]).abs() <= self.tolerance(p[2])
    }
    /// Bilinear photo colour; `uv` must come from [`View::pixel`].
    pub fn color(&self, uv: [f64; 2]) -> [f32; 3] {
        bilinear(&self.image.rgb, self.image.width, self.image.height, uv)
    }
    /// Colour for a point at the outline of the surface. Pixels that touch the
    /// background are not read; the closest clean pixel within reach is taken
    /// instead. A feature too thin for a clean pixel gets the plain reading.
    pub fn rim_color(&self, depth: &[f32], uv: [f64; 2], p: V3, normal: V3) -> [f32; 3] {
        let q = self.flat(p);
        let tolerance = self.tolerance(p[2]);
        let offset = dot(normal, p);
        let clean = |x: isize, y: isize| {
            // Over a few pixels the lens is a shift, so photo steps and
            // depth-buffer steps are the same up to the sample spacing.
            let at = |k: usize, v: isize| {
                ((q[k] + v as f64 - uv[k] - self.origin[k]) / self.step).round() as isize
            };
            let (cx, cy) = (at(0, x), at(1, y));
            (cy - 1..=cy + 1).all(|j| {
                (cx - 1..=cx + 1).all(|i| {
                    if i < 0 || j < 0 || i >= self.width as isize || j >= self.height as isize {
                        return true;
                    }
                    let stored = depth[j as usize * self.width + i as usize] as f64;
                    let plane = self.plane_depth(normal, offset, i as f64, j as f64);
                    let plane = if plane > 0. { plane } else { p[2] };
                    stored <= plane.max(p[2]) + tolerance && stored >= plane.min(p[2]) - tolerance
                })
            })
        };
        let (x0, y0) = (uv[0].floor() as isize, uv[1].floor() as isize);
        if (0..4).all(|k| clean(x0 + k % 2, y0 + k / 2)) {
            return self.color(uv);
        }
        let (w, h) = (self.image.width as isize, self.image.height as isize);
        let mut best = (f64::INFINITY, uv);
        for y in (y0 - RIM_REACH).max(0)..=(y0 + 1 + RIM_REACH).min(h - 1) {
            for x in (x0 - RIM_REACH).max(0)..=(x0 + 1 + RIM_REACH).min(w - 1) {
                let pixel = [x as f64, y as f64];
                let distance = (pixel[0] - uv[0]).hypot(pixel[1] - uv[1]);
                if distance < best.0 && clean(x, y) {
                    best = (distance, pixel);
                }
            }
        }
        self.color(best.1)
    }
    /// World normal turned into the camera frame.
    pub fn turn(&self, normal: V3) -> V3 {
        mv(self.camera.rotation, normal)
    }
}

/// Bilinear read with pixel centres at whole numbers, clamped at the border.
pub(super) fn bilinear(rgb: &[u8], width: usize, height: usize, uv: [f64; 2]) -> [f32; 3] {
    let x = uv[0].clamp(0., (width - 1) as f64);
    let y = uv[1].clamp(0., (height - 1) as f64);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    std::array::from_fn(|k| {
        let at = |x: usize, y: usize| rgb[(y * width + x) * 3 + k] as f32;
        let a = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let b = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        a + (b - a) * fy
    })
}
