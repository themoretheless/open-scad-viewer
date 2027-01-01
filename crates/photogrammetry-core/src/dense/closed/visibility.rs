//! Space that the cameras saw to be empty.
//! A camera that sees a piece of surface also saw nothing in front of it. Which
//! camera saw which piece is not stored in a surface, so it is found again by drawing
//! the surface into a small depth picture per camera. A pixel that first meets the
//! back of the surface looks through a missing piece and proves nothing. Where a piece
//! is missing and no back is in the way, the picture alone cannot tell a hole in the
//! object from a hole in the data. The depths that each view measured itself can: a
//! pixel without one proves nothing either.
use super::{BasePlane, Surface, grid::Grid};
use crate::{Reconstruction, Result, camera::Camera, dense::ViewDepth, math::*};

/// More agreeing cameras than this add nothing.
pub(super) const VOTE_CAP: u8 = 4;
const MAX_SIDE: usize = 512;
/// Work over all cameras, in visited nodes. Drawing a triangle costs about as much as
/// visiting five nodes. Fewer cameras are used when a grid or a surface is large.
const MAX_WORK: usize = 300_000_000;
const TRIANGLE_WORK: usize = 5;
const MIN_CAMERAS: usize = 8;
/// Pixels visited while drawing, over all cameras. Only many large triangles on top of
/// each other reach it; the cameras drawn until then are used.
const MAX_PIXELS: usize = 1_000_000_000;
/// Pixels drawn between two calls of the progress function.
const PIXELS_PER_CALL: usize = 4_000_000;
/// Distance kept from the seen surface, in grid steps along its normal.
const CLEARANCE: f64 = 1.5;
/// Surface seen flatter than this hides what is behind it but proves nothing.
const MIN_COSINE: f64 = 0.15;

/// Camera with the grid as its world.
struct View {
    rotation: M3,
    translation: V3,
    focal: f64,
    /// Image position of the picture's corner and size of its pixels.
    corner: [f64; 2],
    pixel: f64,
    center: [f64; 2],
    size: [usize; 2],
}

pub(super) fn empty_votes(
    surface: &Surface,
    sparse: &Reconstruction,
    views: &[ViewDepth],
    grid: &Grid,
    base: Option<&BasePlane>,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<(Vec<u8>, usize)> {
    let mut votes = vec![0u8; grid.nodes()];
    let positions: Vec<V3> = surface.positions.iter().map(|&p| grid.local(p)).collect();
    let cameras = choose(sparse, views, surface.triangles.len(), grid);
    let mut sides = Sides::new(grid, &positions, &surface.triangles);
    let mut used = 0;
    let mut pixels = MAX_PIXELS;
    for (ci, &(camera, measured)) in cameras.iter().enumerate() {
        super::cancelled(progress, "close-empty", ci, cameras.len())?;
        let Some(view) = View::new(camera, grid) else {
            continue;
        };
        let Some(mut picture) = view.draw(&positions, &surface.triangles, &mut pixels, progress)?
        else {
            if ci == 0 {
                return Err(crate::error(
                    "Closing view budget exceeded; the surface covers itself too many times",
                ));
            }
            break;
        };
        // A depth that was measured was measured from the front, so what the camera
        // missed is taken back first. Without depths all it sees has to count.
        if let Some(measured) = measured {
            view.confirm(&mut picture, measured, grid.step);
        }
        sides.add(&view, &picture, &positions, &surface.triangles);
        if picture.empty.iter().all(|&e| e <= 0.) {
            continue;
        }
        used += 1;
        view.vote(&picture.limits(view.size), grid, &mut votes, progress)?;
    }
    if sides.reversed() {
        return Err(crate::error(
            "Surface triangles face away from the cameras; closing needs them to face the cameras",
        ));
    }
    if let Some(plane) = base {
        // Under the base nothing is asked, so nothing is claimed either.
        for (v, below) in votes.iter_mut().zip(grid.below(plane)) {
            if below {
                *v = 0;
            }
        }
    }
    Ok((votes, used))
}

/// Which side of the surface the cameras see, place by place. Of several patches over
/// each other only the outer one is seen from either side, so triangles cannot be
/// judged one by one.
struct Sides {
    size: [usize; 3],
    limit: V3,
    places: Vec<Place>,
}
#[derive(Clone, Default)]
struct Place {
    /// Sums over the triangles, weighted with their area.
    middle: V3,
    normal: V3,
    area: f64,
    /// Cameras in front of the place and behind it, and those of them that see it.
    able: [u32; 2],
    seen: [u32; 2],
}
impl Sides {
    /// Side of a place in grid steps.
    const SPAN: usize = 4;

    fn new(grid: &Grid, positions: &[V3], triangles: &[[u32; 3]]) -> Self {
        let size = grid.size.map(|n| n / Self::SPAN + 1);
        let mut sides = Self {
            size,
            limit: grid.size.map(|n| (n - 1) as f64),
            places: vec![Place::default(); size[0] * size[1] * size[2]],
        };
        for t in triangles {
            let p = t.map(|i| positions[i as usize]);
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            if let Some(at) = sides.at(p[0]) {
                let place = &mut sides.places[at];
                let area = norm(normal);
                place.middle = add(place.middle, scale(p[0], area));
                place.normal = add(place.normal, normal);
                place.area += area;
            }
        }
        for place in &mut sides.places {
            // The two faces of a thin wall in one place say nothing about it.
            if place.area > 0. && norm(place.normal) > 0.5 * place.area {
                place.middle = scale(place.middle, 1. / place.area);
            } else {
                place.area = 0.;
            }
        }
        sides
    }
    fn at(&self, p: V3) -> Option<usize> {
        (0..3)
            .all(|k| p[k] >= 0. && p[k] <= self.limit[k])
            .then(|| {
                let at = p.map(|v| v as usize / Self::SPAN);
                at[0] + self.size[0] * (at[1] + self.size[1] * at[2])
            })
    }
    fn add(&mut self, view: &View, picture: &Picture, positions: &[V3], triangles: &[[u32; 3]]) {
        let mut now = vec![[false; 2]; self.places.len()];
        for ((&depth, &empty), &owner) in
            picture.depth.iter().zip(&picture.empty).zip(&picture.owner)
        {
            if depth < f32::INFINITY && empty != 0. {
                let p = positions[triangles[owner as usize][0] as usize];
                if let Some(at) = self.at(p) {
                    now[at][usize::from(empty < 0.)] = true;
                }
            }
        }
        let center = scale(mv(tr(view.rotation), view.translation), -1.);
        for (place, now) in self.places.iter_mut().zip(now) {
            if place.area > 0. && view.holds(place.middle) {
                let behind = dot(sub(center, place.middle), place.normal) < 0.;
                let side = usize::from(behind);
                place.able[side] += 1;
                place.seen[side] += u32::from(now[side]);
            }
        }
    }
    /// A piece of surface is seen by most cameras in front of it. Its back is seen as
    /// well if the other side of the object is missing, and by any number of cameras,
    /// so only the shares count. In a reversed surface the near side hides the far one,
    /// and only cameras that look in through a hole see a front.
    fn reversed(&self) -> bool {
        let share = |p: &Place, side: usize| p.seen[side] as f64 / p.able[side].max(1) as f64;
        let seen = self.places.iter().filter(|p| p.seen != [0, 0]);
        let (mut all, mut reversed) = (0usize, 0usize);
        for place in seen {
            all += 1;
            reversed += usize::from(share(place, 1) > 2. * share(place, 0));
        }
        reversed * 2 > all
    }
}

/// A camera and the depths it measured, if they are known.
type Viewer<'a> = (&'a Camera, Option<&'a ViewDepth>);

/// All cameras if the drawing budget allows, else those that look from the most
/// different sides. With measured depths only the cameras that have some can vote.
fn choose<'a>(
    sparse: &'a Reconstruction,
    views: &'a [ViewDepth],
    triangles: usize,
    grid: &Grid,
) -> Vec<Viewer<'a>> {
    let cameras: Vec<Viewer> = sparse
        .cameras
        .iter()
        .enumerate()
        .filter_map(|(i, c)| Some((i, c.as_ref()?)))
        .map(|(i, c)| (c, views.iter().find(|v| v.image == i)))
        .filter(|(_, measured)| views.is_empty() || measured.is_some())
        .collect();
    let allowed = (MAX_WORK / (grid.nodes() + triangles * TRIANGLE_WORK)).max(MIN_CAMERAS);
    if cameras.len() <= allowed {
        return cameras;
    }
    let middle = grid.world(grid.size.map(|n| (n - 1) as f64 * 0.5));
    let directions: Vec<V3> = cameras
        .iter()
        .map(|(c, _)| {
            let d = sub(c.center(), middle);
            scale(d, 1. / norm(d).max(1e-300))
        })
        .collect();
    let mut nearest = vec![f64::INFINITY; cameras.len()];
    let mut chosen = Vec::with_capacity(allowed);
    let mut next = 0;
    for _ in 0..allowed {
        chosen.push(next);
        nearest[next] = f64::NEG_INFINITY;
        for (n, &d) in nearest.iter_mut().zip(&directions) {
            let gap = sub(d, directions[next]);
            *n = n.min(dot(gap, gap));
        }
        next = (0..cameras.len()).fold(0, |a, b| if nearest[b] > nearest[a] { b } else { a });
    }
    chosen.sort_unstable();
    chosen.into_iter().map(|i| cameras[i]).collect()
}

struct Picture {
    /// Depth of the first surface, infinite where there is none.
    depth: Vec<f32>,
    /// Depth up to which the space is empty; zero where nothing is proved.
    empty: Vec<f32>,
    /// Triangle that is seen first; only meaningful where the depth is finite.
    owner: Vec<u32>,
}

impl View {
    fn new(camera: &Camera, grid: &Grid) -> Option<Self> {
        let rotation = camera.rotation;
        // Camera coordinates are measured in grid steps as well.
        let translation = scale(
            add(mv(rotation, grid.origin), camera.translation),
            1. / grid.step,
        );
        let mut low = [0f64; 2];
        let mut high = [2. * camera.cx, 2. * camera.cy];
        if !(high[0] > 0. && high[1] > 0.) {
            return None;
        }
        let mut nearest = f64::INFINITY;
        let mut box_low = [f64::INFINITY; 2];
        let mut box_high = [f64::NEG_INFINITY; 2];
        for corner in 0..8usize {
            let p = std::array::from_fn(|k| (corner >> k & 1) as f64 * (grid.size[k] - 1) as f64);
            let q = add(mv(rotation, p), translation);
            nearest = nearest.min(q[2]);
            let pixel = [
                camera.focal * q[0] / q[2] + camera.cx,
                camera.focal * q[1] / q[2] + camera.cy,
            ];
            for k in 0..2 {
                box_low[k] = box_low[k].min(pixel[k]);
                box_high[k] = box_high[k].max(pixel[k]);
            }
        }
        // With a corner beside or behind the camera the box has no outline.
        if nearest > 1. {
            for k in 0..2 {
                low[k] = low[k].max(box_low[k]);
                high[k] = high[k].min(box_high[k]);
            }
        }
        let extent = [high[0] - low[0], high[1] - low[1]];
        if !(extent[0] > 0. && extent[1] > 0.) {
            return None;
        }
        let pixel = (camera.focal / nearest.max(1.) * 0.4)
            .max(extent[0].max(extent[1]) / (MAX_SIDE - 1) as f64);
        Some(Self {
            rotation,
            translation,
            focal: camera.focal,
            corner: low,
            pixel,
            center: [camera.cx, camera.cy],
            size: extent.map(|e| ((e / pixel).ceil() as usize).clamp(1, MAX_SIDE)),
        })
    }

    /// Whether a point lies in the picture.
    fn holds(&self, p: V3) -> bool {
        let p = add(mv(self.rotation, p), self.translation);
        p[2] > 1e-3
            && (0..2).all(|k| {
                let at = (self.focal * p[k] / p[2] + self.center[k] - self.corner[k]) / self.pixel;
                at >= 0. && at < self.size[k] as f64
            })
    }

    /// Depth picture of the surface, or none if `budget` pixels do not suffice.
    fn draw(
        &self,
        positions: &[V3],
        triangles: &[[u32; 3]],
        budget: &mut usize,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<Option<Picture>> {
        let [width, height] = self.size;
        let mut picture = Picture {
            depth: vec![f32::INFINITY; width * height],
            empty: vec![0.; width * height],
            owner: vec![0; width * height],
        };
        let points: Vec<V3> = positions
            .iter()
            .map(|&p| add(mv(self.rotation, p), self.translation))
            .collect();
        let screen = |p: V3| -> [f64; 2] {
            std::array::from_fn(|k| {
                (self.focal * p[k] / p[2] + self.center[k] - self.corner[k]) / self.pixel
            })
        };
        let mut told = *budget;
        for (ti, t) in triangles.iter().enumerate() {
            if ti % 65_536 == 65_535 || told - *budget > PIXELS_PER_CALL {
                super::cancelled(progress, "close-draw", ti, triangles.len())?;
                told = *budget;
            }
            let p = t.map(|i| points[i as usize]);
            if p.iter().any(|p| p[2] <= 1e-3) {
                continue;
            }
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = norm(normal);
            if length <= 1e-12 {
                continue;
            }
            let normal = scale(normal, 1. / length);
            let s = p.map(screen);
            let Some((low, high)) = self.pixels(s) else {
                continue;
            };
            let count = (high[0] - low[0] + 1) * (high[1] - low[1] + 1);
            if count > *budget {
                return Ok(None);
            }
            *budget -= count;
            self.draw_triangle(&mut picture, ti as u32, p, s, normal, (low, high));
        }
        Ok(Some(picture))
    }

    /// Take back what the camera did not measure itself, and shorten what it measured
    /// nearer than the surface drawn here.
    fn confirm(&self, picture: &mut Picture, measured: &ViewDepth, step: f64) {
        for (i, empty) in picture.empty.iter_mut().enumerate() {
            if *empty == 0. {
                continue;
            }
            let at: [f64; 2] = std::array::from_fn(|k| {
                let pixel = [i % self.size[0], i / self.size[0]][k] as f64 + 0.5;
                ((pixel * self.pixel + self.corner[k]) / measured.step).round()
            });
            // Rounding can give a negative zero, which is inside.
            let inside = at[0] >= 0.
                && at[1] >= 0.
                && at[0] < measured.width as f64
                && at[1] < measured.height as f64;
            let depth = if inside {
                measured.depth[at[1] as usize * measured.width + at[0] as usize]
            } else {
                0.
            };
            *empty = if depth > 0. && *empty < 0. {
                // The back of a surface close to the measured depth, or far from it.
                let apart = ((depth as f64 / step) as f32 - picture.depth[i]).abs();
                if apart < 2. * CLEARANCE as f32 {
                    *empty
                } else {
                    0.
                }
            } else if depth > 0. {
                let nearer = (depth as f64 / step) as f32 - picture.depth[i];
                (*empty + nearer.min(0.)).max(0.)
            } else {
                0.
            };
        }
    }

    /// First and last pixel whose centre can lie in a triangle.
    fn pixels(&self, s: [[f64; 2]; 3]) -> Option<([usize; 2], [usize; 2])> {
        let (mut first, mut last) = ([0; 2], [0; 2]);
        for k in 0..2 {
            let low = s[0][k].min(s[1][k]).min(s[2][k]);
            let high = s[0][k].max(s[1][k]).max(s[2][k]);
            let from = (low - 0.5).ceil().max(0.);
            let to = (high - 0.5).floor().min(self.size[k] as f64 - 1.);
            if from.is_nan() || to.is_nan() || from > to {
                return None;
            }
            (first[k], last[k]) = (from as usize, to as usize);
        }
        Some((first, last))
    }

    fn draw_triangle(
        &self,
        picture: &mut Picture,
        triangle: u32,
        p: [V3; 3],
        s: [[f64; 2]; 3],
        normal: V3,
        (low, high): ([usize; 2], [usize; 2]),
    ) {
        let width = self.size[0];
        let area =
            (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
        if area.is_nan() || area.abs() <= 1e-12 {
            return;
        }
        let inverse = p.map(|p| 1. / p[2]);
        for y in low[1]..=high[1] {
            // Pixel centres lie at one half.
            let v = y as f64 + 0.5;
            for x in low[0]..=high[0] {
                let u = x as f64 + 0.5;
                let side = |a: usize, b: usize| {
                    ((s[b][0] - s[a][0]) * (v - s[a][1]) - (s[b][1] - s[a][1]) * (u - s[a][0]))
                        / area
                };
                let w = [side(1, 2), side(2, 0), side(0, 1)];
                if w.iter().any(|&w| w < 0.) {
                    continue;
                }
                let z = 1. / (w[0] * inverse[0] + w[1] * inverse[1] + w[2] * inverse[2]);
                let i = y * width + x;
                if z.is_nan() || z >= picture.depth[i] as f64 {
                    continue;
                }
                picture.depth[i] = z as f32;
                picture.owner[i] = triangle;
                let ray = [
                    (u * self.pixel + self.corner[0] - self.center[0]) / self.focal,
                    (v * self.pixel + self.corner[1] - self.center[1]) / self.focal,
                    1.,
                ];
                // Depth changes by one while the distance to the plane changes by this.
                let facing = -dot(ray, normal);
                let cosine = facing / norm(ray);
                picture.empty[i] = if cosine >= MIN_COSINE {
                    (z - CLEARANCE / facing).max(0.) as f32
                } else if cosine < 0. {
                    -1.
                } else {
                    0.
                };
            }
        }
    }

    fn vote(
        &self,
        limits: &[f32],
        grid: &Grid,
        votes: &mut [u8],
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<()> {
        let [width, height] = self.size;
        let step: V3 = std::array::from_fn(|k| self.rotation[k][0]);
        let zoom = self.focal / self.pixel;
        let shift: [f64; 2] =
            std::array::from_fn(|k| (self.center[k] - self.corner[k]) / self.pixel);
        for (row, votes) in votes.chunks_exact_mut(grid.size[0]).enumerate() {
            if row % 2048 == 2047 {
                super::cancelled(progress, "close-vote", row, grid.size[1] * grid.size[2])?;
            }
            let start = add(
                mv(
                    self.rotation,
                    [0., (row % grid.size[1]) as f64, (row / grid.size[1]) as f64],
                ),
                self.translation,
            );
            for (x, vote) in votes.iter_mut().enumerate() {
                if *vote >= VOTE_CAP {
                    continue;
                }
                let x = x as f64;
                let z = start[2] + x * step[2];
                if z <= 1e-3 {
                    continue;
                }
                let inverse = zoom / z;
                let u = (start[0] + x * step[0]) * inverse + shift[0];
                let v = (start[1] + x * step[1]) * inverse + shift[1];
                if !(u >= 0. && v >= 0. && u < width as f64 && v < height as f64) {
                    continue;
                }
                if (z as f32) < limits[v as usize * width + u as usize] {
                    *vote += 1;
                }
            }
        }
        Ok(())
    }
}

impl Picture {
    /// Emptiness that also holds for the neighbouring pixels: at an outline the pixel
    /// beside a node may look past the surface that is right behind the node.
    fn limits(&self, [width, height]: [usize; 2]) -> Vec<f32> {
        let mut limits = vec![0.; self.depth.len()];
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let mut limit = self.empty[i];
                if limit <= 0. {
                    continue;
                }
                for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let j = ny * width + nx;
                        let near = if self.empty[j] > 0. {
                            self.empty[j]
                        } else {
                            self.depth[j] - CLEARANCE as f32
                        };
                        limit = limit.min(near);
                    }
                }
                limits[i] = limit;
            }
        }
        limits
    }
}
