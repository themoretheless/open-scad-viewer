//! Fills the atlas. Every texel goes back to its point on the surface and from
//! there into the photo, so straight interpolation of uv over a triangle meets
//! the photo without any perspective or lens error.
use super::{
    AtlasOptions,
    chart::{AXIS, Chart, Layout, WIDE},
    mesh::Mesh,
    select::blend,
    view::{Sight, View, bilinear},
    work::Work,
};
use crate::{Result, math::*};

pub(super) const EMPTY: u32 = u32::MAX;
/// Source of a texel that no photo shows.
pub(super) const UNSEEN: u16 = u16::MAX;
/// Reach of bilinear reading outside a triangle, in texels.
const RING: f64 = 1.5;
/// Undecided texels handled per sweep over the photos; bounds the memory.
const BATCH: usize = 2_000_000;
/// Finest grid of photo reads per texel when charts are shrunk.
const MAX_SUBSAMPLES: usize = 4;

pub(super) struct Canvas {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    /// Triangle that owns each texel, [`EMPTY`] in the free space.
    pub owner: Vec<u32>,
    pub source: Vec<u16>,
}

/// Corner positions of each triangle, with texel centres at whole numbers.
pub(super) type Corners = Vec<[[f64; 2]; 3]>;

pub(super) fn corners(
    charts: &[Chart],
    layout: &Layout,
    scale: f64,
    padding: usize,
    triangles: usize,
) -> Result<Corners> {
    let mut result = vec![[[0.; 2]; 3]; triangles];
    for c in charts {
        for &t in &c.triangles {
            result[t as usize] = layout.corners(c.label, t as usize)?.map(|p| {
                std::array::from_fn(|k| (c.at[k] + padding) as f64 + (p[k] - c.low[k]) * scale)
            });
        }
    }
    Ok(result)
}

/// Weights of a texel in its triangle; None for a triangle without area.
fn weights(c: &[[f64; 2]; 3], p: [f64; 2]) -> Option<[f64; 3]> {
    let (a, b) = (
        [c[1][0] - c[0][0], c[1][1] - c[0][1]],
        [c[2][0] - c[0][0], c[2][1] - c[0][1]],
    );
    let det = a[0] * b[1] - a[1] * b[0];
    if det.abs() < 1e-14 {
        return None;
    }
    let d = [p[0] - c[0][0], p[1] - c[0][1]];
    let u = (d[0] * b[1] - d[1] * b[0]) / det;
    let v = (a[0] * d[1] - a[1] * d[0]) / det;
    Some([1. - u - v, u, v])
}

/// Closest point of the triangle in the atlas, as weights, and its distance.
fn clamped(c: &[[f64; 2]; 3], p: [f64; 2]) -> ([f64; 3], f64) {
    if let Some(w) = weights(c, p)
        && w.iter().all(|&v| v >= 0.)
    {
        return (w, 0.);
    }
    let mut best = ([1., 0., 0.], f64::INFINITY);
    for i in 0..3 {
        let (a, b) = (c[i], c[(i + 1) % 3]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let length = e[0] * e[0] + e[1] * e[1];
        let t = if length > 0. {
            (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / length).clamp(0., 1.)
        } else {
            0.
        };
        let distance = (p[0] - a[0] - e[0] * t).hypot(p[1] - a[1] - e[1] * t);
        if distance < best.1 {
            let mut w = [0.; 3];
            w[i] = 1. - t;
            w[(i + 1) % 3] = t;
            best = (w, distance);
        }
    }
    best
}

/// Give texels inside a triangle to it, then a thin ring around the chart to
/// the closest triangle.
pub(super) fn own(
    canvas: &mut Canvas,
    charts: &[Chart],
    corners: &Corners,
    work: &mut Work,
) -> Result<()> {
    for chart in charts {
        for reach in [0., RING] {
            let [w, h] = chart.texels;
            let mut distance = if reach > 0. {
                vec![f32::INFINITY; w * h]
            } else {
                Vec::new()
            };
            for &t in &chart.triangles {
                let c = &corners[t as usize];
                let range = |k: usize| {
                    let low = c[0][k].min(c[1][k]).min(c[2][k]) - reach;
                    let high = c[0][k].max(c[1][k]).max(c[2][k]) + reach;
                    let from = (low.ceil().max(chart.at[k] as f64)) as usize;
                    let to = high
                        .floor()
                        .min((chart.at[k] + chart.texels[k]) as f64 - 1.);
                    (from, to)
                };
                let ((x0, x1), (y0, y1)) = (range(0), range(1));
                if x1 < x0 as f64 || y1 < y0 as f64 {
                    work.spend(1)?;
                    continue;
                }
                for y in y0..=y1 as usize {
                    work.spend((x1 as usize - x0) as u64 + 1)?;
                    for x in x0..=x1 as usize {
                        let at = y * canvas.width + x;
                        let p = [x as f64, y as f64];
                        if reach == 0. {
                            let inside = canvas.owner[at] == EMPTY
                                && weights(c, p).is_some_and(|w| w.iter().all(|&v| v >= -1e-9));
                            if inside {
                                canvas.owner[at] = t;
                            }
                            continue;
                        }
                        let local = (y - chart.at[1]) * w + x - chart.at[0];
                        if canvas.owner[at] != EMPTY && distance[local] == f32::INFINITY {
                            continue;
                        }
                        let d = clamped(c, p).1 as f32;
                        if d as f64 <= reach && d < distance[local] {
                            distance[local] = d;
                            canvas.owner[at] = t;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Everything needed to follow a texel back to a photo.
pub(super) struct Tracer<'a, 'b> {
    pub layout: &'a Layout<'a, 'b>,
    pub corners: &'a Corners,
    pub scale: f64,
    pub min_cosine: f64,
}
impl Tracer<'_, '_> {
    /// Colour, freedom from background and score of one texel in one photo;
    /// None when it is hidden, turned away or outside.
    fn trace(
        &self,
        view: &View,
        depth: &[f32],
        t: usize,
        texel: [f64; 2],
        samples: usize,
    ) -> Option<([u8; 3], bool, f32)> {
        let mesh = self.layout.mesh;
        let p = mesh.corners(t).map(|q| view.camera.camera_point(q));
        let n = view.turn(mesh.normal(t));
        let length = norm(n);
        let c = &self.corners[t];
        let (mut sum, mut count, mut score) = ([0f32; 3], 0, 0f64);
        let mut clear = true;
        for j in 0..samples {
            for i in 0..samples {
                let offset = |i: usize| (i as f64 + 0.5) / samples as f64 - 0.5;
                let at = [texel[0] + offset(i), texel[1] + offset(j)];
                let (inner, outside) = clamped(c, at);
                let mut q = blend(p, inner);
                // Beyond the border the plane is followed only where the
                // surface goes on; elsewhere the border colour is repeated.
                if outside > 0.
                    && let Some(w) = weights(c, at)
                {
                    let beyond = blend(p, w);
                    if beyond[2] > 0. && view.on_surface(depth, beyond) {
                        q = beyond;
                    }
                }
                let facing = -dot(n, q) / (length * norm(q));
                if facing.is_nan() || facing < self.min_cosine {
                    continue;
                }
                let Some(uv) = view.pixel(q) else {
                    continue;
                };
                let color = match view.sight(depth, q, n) {
                    Sight::Hidden => continue,
                    Sight::Rim => {
                        clear = false;
                        view.rim_color(depth, uv, q, n)
                    }
                    Sight::Clear => view.color(uv),
                };
                for k in 0..3 {
                    sum[k] += color[k];
                }
                count += 1;
                score += facing * (view.camera.focal / q[2]).powi(2);
            }
        }
        (count > 0).then(|| {
            (
                sum.map(|v| (v / count as f32).round().clamp(0., 255.) as u8),
                clear,
                (score / count as f64) as f32,
            )
        })
    }
    /// Cheap test before [`Tracer::trace`]: with many photos most texels are
    /// outside or behind most of them.
    fn in_photo(&self, view: &View, t: usize, texel: [f64; 2]) -> bool {
        let p = (self.layout.mesh.corners(t)).map(|q| view.camera.camera_point(q));
        let n = view.turn(self.layout.mesh.normal(t));
        let (w, _) = clamped(&self.corners[t], texel);
        dot(n, p[0]) < 0. && view.pixel(blend(p, w)).is_some()
    }
    fn samples(&self, label: u32, t: usize) -> usize {
        let wide = self.layout.wide.get(&(t as u32));
        let scale = match wide {
            _ if label < AXIS => self.scale,
            Some(w) if label >= WIDE => self.scale * w.density / w.photo,
            _ => self.scale * super::UNSEEN_RESOLUTION,
        };
        ((1. / scale - 1e-9).ceil() as usize).clamp(1, MAX_SUBSAMPLES)
    }
}

/// First the photo chosen for the chart, then, for texels hidden or mixed with
/// the background there, the best other photo.
pub(super) fn fill(
    canvas: &mut Canvas,
    charts: &[Chart],
    label: &[u32],
    tracer: &Tracer,
    work: &mut Work,
) -> Result<()> {
    let views = tracer.layout.views;
    let mut by_view: Vec<Vec<usize>> = vec![Vec::new(); views.len()];
    for (i, c) in charts.iter().enumerate() {
        if c.label < AXIS {
            by_view[c.label as usize].push(i);
        }
    }
    let mut waiting: Vec<u32> = Vec::new();
    work.stage("texture-sample", views.len())?;
    for (v, list) in by_view.iter().enumerate() {
        work.at(v)?;
        let Some(view) = views[v].as_ref().filter(|_| !list.is_empty()) else {
            continue;
        };
        let depth = view.depth_buffer(tracer.layout.mesh, work)?;
        for &i in list {
            let c = &charts[i];
            for y in c.at[1]..c.at[1] + c.texels[1] {
                for x in c.at[0]..c.at[0] + c.texels[0] {
                    let at = y * canvas.width + x;
                    let t = canvas.owner[at];
                    if t == EMPTY {
                        continue;
                    }
                    let samples = tracer.samples(v as u32, t as usize);
                    work.spend((samples * samples * 16) as u64)?;
                    let p = [x as f64, y as f64];
                    let seen = tracer.trace(view, &depth, t as usize, p, samples);
                    if let Some((color, clear, _)) = seen {
                        canvas.rgb[at * 3..at * 3 + 3].copy_from_slice(&color);
                        canvas.source[at] = v as u16;
                        if !clear {
                            waiting.push(at as u32);
                        }
                    }
                }
            }
        }
    }
    waiting.extend(
        (0..canvas.owner.len())
            .filter(|&i| canvas.owner[i] != EMPTY && canvas.source[i] == UNSEEN)
            .map(|i| i as u32),
    );
    let batches = waiting.len().div_ceil(BATCH);
    work.stage("texture-hidden", batches * views.len())?;
    for (b, batch) in waiting.chunks(BATCH).enumerate() {
        // A colour the chart's own photo gave, even close to the outline,
        // gives way only to a colour without that doubt.
        let mut best: Vec<(bool, f32)> = batch
            .iter()
            .map(|&at| {
                let known = canvas.source[at as usize] != UNSEEN;
                (false, if known { f32::INFINITY } else { -1. })
            })
            .collect();
        for (v, view) in views.iter().enumerate() {
            work.at(b * views.len() + v)?;
            let Some(view) = view else {
                continue;
            };
            let depth = view.depth_buffer(tracer.layout.mesh, work)?;
            for (&at, best) in batch.iter().zip(&mut best) {
                let at = at as usize;
                let t = canvas.owner[at] as usize;
                let p = [(at % canvas.width) as f64, (at / canvas.width) as f64];
                work.spend(4)?;
                if !tracer.in_photo(view, t, p) {
                    continue;
                }
                let samples = tracer.samples(label[t], t);
                work.spend((samples * samples * 16) as u64)?;
                if let Some((color, clear, score)) = tracer.trace(view, &depth, t, p, samples)
                    && (clear, score) > *best
                {
                    *best = (clear, score);
                    canvas.rgb[at * 3..at * 3 + 3].copy_from_slice(&color);
                    canvas.source[at] = v as u16;
                }
            }
        }
    }
    Ok(())
}

/// Per triangle, the texels inside it and how many of them no photo shows.
/// Also the number of texels inside triangles that come from another photo
/// than the one of their chart. Charts along an axis have no photo of their own.
pub(super) fn coverage(
    canvas: &Canvas,
    label: &[u32],
    corners: &Corners,
) -> (Vec<(u32, u32)>, usize, usize) {
    let mut result = vec![(0u32, 0u32); label.len()];
    let (mut other, mut all) = (0, 0);
    for (at, &t) in canvas.owner.iter().enumerate() {
        if t == EMPTY {
            continue;
        }
        let p = [(at % canvas.width) as f64, (at / canvas.width) as f64];
        if clamped(&corners[t as usize], p).1 > 1e-6 {
            continue;
        }
        let cell = &mut result[t as usize];
        cell.0 += 1;
        cell.1 += u32::from(canvas.source[at] == UNSEEN);
        all += 1;
        let own = label[t as usize];
        let source = canvas.source[at];
        other += usize::from(own < AXIS && source != UNSEEN && source as u32 != own);
    }
    (result, other, all)
}

/// Apply the brightness factors, take vertex colours where no photo helps, and
/// spread border colours over the padding.
pub(super) fn finish(
    canvas: &mut Canvas,
    charts: &[Chart],
    tracer: &Tracer,
    gains: &[[f32; 3]],
    options: &AtlasOptions,
    work: &mut Work,
) -> Result<()> {
    work.stage("texture-finish", charts.len())?;
    let surface = tracer.layout.mesh.surface;
    let mut total = [0u64; 3];
    let mut count = 0u64;
    for at in 0..canvas.owner.len() {
        work.spend(1)?;
        let t = canvas.owner[at] as usize;
        if canvas.owner[at] == EMPTY {
            continue;
        }
        let texel = &mut canvas.rgb[at * 3..at * 3 + 3];
        if canvas.source[at] == UNSEEN {
            let p = [(at % canvas.width) as f64, (at / canvas.width) as f64];
            let (w, _) = clamped(&tracer.corners[t], p);
            let colors = surface.triangles[t].map(|i| surface.colors[i as usize].map(f64::from));
            let c = blend(colors, w);
            for k in 0..3 {
                texel[k] = c[k].round().clamp(0., 255.) as u8;
            }
        } else {
            let gain = gains[canvas.source[at] as usize];
            for k in 0..3 {
                texel[k] = (texel[k] as f32 * gain[k]).round().clamp(0., 255.) as u8;
            }
        }
        for k in 0..3 {
            total[k] += texel[k] as u64;
        }
        count += 1;
    }
    // Free space gets the average colour, which keeps coarse mip levels calm.
    let average = total.map(|v| (v / count.max(1)) as u8);
    for at in 0..canvas.owner.len() {
        if canvas.owner[at] == EMPTY {
            canvas.rgb[at * 3..at * 3 + 3].copy_from_slice(&average);
        }
    }
    for chart in charts {
        spread(canvas, chart, options.padding, work)?;
    }
    Ok(())
}

/// Grow the chart colours outwards by one texel per round.
fn spread(canvas: &mut Canvas, chart: &Chart, rounds: usize, work: &mut Work) -> Result<()> {
    let [w, h] = chart.texels;
    let index = |x: usize, y: usize| (y + chart.at[1]) * canvas.width + x + chart.at[0];
    let mut known: Vec<bool> = (0..w * h)
        .map(|i| canvas.owner[index(i % w, i / w)] != EMPTY)
        .collect();
    for _ in 0..rounds {
        work.spend((w * h) as u64)?;
        let mut grown = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if known[y * w + x] {
                    continue;
                }
                let (mut sum, mut n) = ([0u32; 3], 0u32);
                for j in y.saturating_sub(1)..(y + 2).min(h) {
                    for i in x.saturating_sub(1)..(x + 2).min(w) {
                        if known[j * w + i] {
                            let at = index(i, j) * 3;
                            for k in 0..3 {
                                sum[k] += canvas.rgb[at + k] as u32;
                            }
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    grown.push((y * w + x, sum.map(|v| ((v + n / 2) / n) as u8)));
                }
            }
        }
        if grown.is_empty() {
            break;
        }
        for (i, color) in grown {
            let at = index(i % w, i / w) * 3;
            canvas.rgb[at..at + 3].copy_from_slice(&color);
            known[i] = true;
        }
    }
    Ok(())
}

/// Mean colour step across seams between charts of different photos, in levels
/// from 0 to 255. None without such seams.
pub(super) fn seam_step(
    canvas: &Canvas,
    label: &[u32],
    mesh: &Mesh,
    corners: &Corners,
) -> Option<f64> {
    let triangles = &mesh.joined;
    let (mut sum, mut count) = (0f64, 0usize);
    let read = |p: [f64; 2]| {
        let nearest = p[1].round() as usize * canvas.width + p[0].round() as usize;
        (canvas.source[nearest] != UNSEEN)
            .then(|| bilinear(&canvas.rgb, canvas.width, canvas.height, p))
    };
    for (t, sides) in mesh.neighbours.iter().enumerate() {
        for (k, &n) in sides.iter().enumerate() {
            let n = n as usize;
            if n == EMPTY as usize
                || n < t
                || label[n] == label[t]
                || label[n].max(label[t]) >= AXIS
            {
                continue;
            }
            let place = |t: usize, vertex: u32| {
                triangles[t]
                    .iter()
                    .position(|&v| v == vertex)
                    .map(|i| corners[t][i])
            };
            let (a, b) = (triangles[t][k], triangles[t][(k + 1) % 3]);
            let (Some(p), Some(q), Some(r), Some(s)) =
                (place(t, a), place(t, b), place(n, a), place(n, b))
            else {
                continue;
            };
            let middle = |p: [f64; 2], q: [f64; 2]| [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
            let (Some(one), Some(other)) = (read(middle(p, q)), read(middle(r, s))) else {
                continue;
            };
            sum += (0..3)
                .map(|k| (one[k] - other[k]).abs() as f64)
                .sum::<f64>()
                / 3.;
            count += 1;
        }
    }
    (count > 0).then_some(sum / count as f64)
}
