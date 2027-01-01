//! A texture atlas for a reconstructed surface, taken from the source photos.
//!
//! The photos are the ones the surface came from: pinhole images after
//! `calibration::rectify`, or photos as taken together with their lens in
//! [`AtlasOptions::lenses`]. The scale of the surface is unknown, so every
//! limit here is in pixels or relative to the depth.
mod bake;
mod chart;
mod glb;
mod level;
mod mesh;
mod select;
mod view;
mod wide;
mod work;

pub use glb::{encode_png, write_textured_glb};

use crate::{
    Image, Reconstruction, Result, area_samples, calibration::Calibration, dense::Surface, math::*,
};
use bake::{Canvas, EMPTY, Tracer, UNSEEN};
use chart::{AXIS, Chart, Layout, WIDE};
use mesh::{Mesh, NONE};
use select::{Choice, Selection};
use std::collections::BTreeMap;
use view::View;
use wide::Wide;
use work::Work;

/// Same element limits as the dense surface itself.
pub const MAX_ATLAS_TRIANGLES: usize = 1_000_000;
pub const MAX_ATLAS_VERTICES: usize = 3_000_000;
pub const MAX_ATLAS_SIDE: usize = 4096;
pub const MAX_ATLAS_IMAGES: usize = 200;
/// Resolution of parts no photo shows, relative to the rest of the atlas.
const UNSEEN_RESOLUTION: f64 = 0.25;

#[derive(Clone, Debug)]
pub struct AtlasOptions {
    /// Largest side of the atlas, a power of two from 64 to 4096. A smaller
    /// atlas is made when it holds everything at photo resolution.
    pub max_side: usize,
    /// Texels around each chart that repeat its border, 2 to 16.
    pub padding: usize,
    /// Smallest cosine between the surface normal and the line of sight.
    pub min_view_cosine: f64,
    /// Wish for neighbours to share a photo, against the quality of the view;
    /// zero takes the best photo for every triangle on its own.
    pub smoothing: f64,
    /// Something nearer by more than this many pixels of the photo, measured
    /// at that depth, hides the surface.
    pub depth_tolerance_pixels: f64,
    /// The same as a share of the depth; the larger of both counts. It covers
    /// the noise of surfaces made of overlapping patches.
    pub relative_depth_tolerance: f64,
    /// Extra pixels around a bilinear read that must be free of occluders, 0 to 4.
    pub occlusion_margin: usize,
    /// Even out the brightness of the photos.
    pub level_colors: bool,
    /// Lens per photo for photos that are not rectified. Empty when all are
    /// pinhole images, as the reconstruction itself expects.
    pub lenses: Vec<Option<Calibration>>,
}
impl Default for AtlasOptions {
    fn default() -> Self {
        Self {
            max_side: 4096,
            padding: 4,
            min_view_cosine: 0.17,
            smoothing: 0.5,
            depth_tolerance_pixels: 3.,
            relative_depth_tolerance: 0.005,
            occlusion_margin: 1,
            level_colors: true,
            lenses: Vec::new(),
        }
    }
}
impl AtlasOptions {
    fn validate(&self, images: &[Image]) -> Result<()> {
        let within = |v: f64, low: f64, high: f64| v.is_finite() && (low..=high).contains(&v);
        if !self.max_side.is_power_of_two()
            || !(64..=MAX_ATLAS_SIDE).contains(&self.max_side)
            || !(2..=16).contains(&self.padding)
            || !within(self.min_view_cosine, 0.01, 0.95)
            || !within(self.smoothing, 0., 4.)
            || !within(self.depth_tolerance_pixels, 0.5, 50.)
            || !within(self.relative_depth_tolerance, 0., 0.1)
            || self.occlusion_margin > 4
        {
            return Err(crate::error("Invalid texture atlas options"));
        }
        if !self.lenses.is_empty() && self.lenses.len() != images.len() {
            return Err(crate::error(
                "Texture lenses must be absent or one entry per photo",
            ));
        }
        for (lens, image) in self.lenses.iter().zip(images) {
            let Some(lens) = lens else {
                continue;
            };
            lens.validate()?;
            if [lens.width, lens.height] != [image.width, image.height] {
                return Err(crate::error(
                    "Texture lens dimensions do not match the photo",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AtlasReport {
    /// Texels per photo pixel in the charts that lie in one photo; 1 unless
    /// all had to shrink to fit.
    pub scale: f64,
    /// Texels per photo pixel in the coarsest chart that shows photo colours.
    /// It is below `scale` when a triangle larger than the photos, such as a
    /// floor of two triangles, had to be held within the atlas. Smaller
    /// triangles avoid that.
    pub lowest_scale: f64,
    pub charts: usize,
    /// Share of the atlas inside triangles.
    pub occupancy: f64,
    /// Share of the surface area that no photo shows. It has vertex colours,
    /// except for the flat parts below.
    pub unseen_area_share: f64,
    /// Share of the surface area in specks that have one flat colour, that of a
    /// corner, because their own chart would be mostly padding: tiny unseen
    /// pieces inside a photo chart, and, when the atlas is too full, also seen
    /// ones. It grows with the noise of the surface.
    pub flat_area_share: f64,
    /// Share of the texels hidden or at an outline in the photo of their chart
    /// and therefore taken from another photo.
    pub borrowed_texel_share: f64,
    /// Brightness factor applied to each photo, per channel.
    pub gains: Vec<[f32; 3]>,
    /// Mean colour step across seams between photos, in levels of 255, before
    /// and after the brightness factors. None without such seams.
    pub seam_step_before: Option<f64>,
    pub seam_step_after: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextureAtlas {
    pub width: usize,
    pub height: usize,
    /// Row by row from the top, three bytes per texel.
    pub rgb: Vec<u8>,
    /// Texture coordinates per triangle corner, from 0 to 1 with v downwards
    /// from the first row, as glTF has it. The centre of texel (x, y) is at
    /// `((x + 0.5) / width, (y + 0.5) / height)`.
    pub uvs: Vec<[[f32; 2]; 3]>,
    /// Photo chosen per triangle; None where no photo shows it well enough.
    /// A triangle too large for one photo has the one that shows a part best.
    pub views: Vec<Option<u32>>,
    /// Chart of each triangle.
    pub charts: Vec<u32>,
    pub report: AtlasReport,
}

/// One vertex per corner group that shares position and texture coordinate.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitVertices {
    /// Vertex of the original surface.
    pub source: Vec<u32>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
}

impl TextureAtlas {
    /// Bilinear read as a renderer does it, without mip levels.
    pub fn sample(&self, uv: [f64; 2]) -> [f32; 3] {
        let p = [
            uv[0] * self.width as f64 - 0.5,
            uv[1] * self.height as f64 - 0.5,
        ];
        view::bilinear(&self.rgb, self.width, self.height, p)
    }

    /// Vertices split along chart borders, for formats with one uv per vertex.
    pub fn split_vertices(&self, surface: &Surface) -> Result<SplitVertices> {
        let n = surface.triangles.len();
        if self.uvs.len() != n || self.charts.len() != n {
            return Err(crate::error("The atlas belongs to another surface"));
        }
        let mut corners = Vec::with_capacity(n * 3);
        for (t, triangle) in surface.triangles.iter().enumerate() {
            for (k, &vertex) in triangle.iter().enumerate() {
                // A chart may hold triangles without area whose corners sit on
                // the place of another vertex.
                let uv = self.uvs[t][k].map(f32::to_bits);
                corners.push((self.charts[t], vertex, uv, t as u32, k as u8));
            }
        }
        corners.sort_unstable();
        let mut result = SplitVertices {
            source: Vec::new(),
            uvs: Vec::new(),
            triangles: vec![[0; 3]; n],
        };
        for group in corners.chunk_by(|a, b| (a.0, a.1, a.2) == (b.0, b.1, b.2)) {
            let (_, vertex, _, t, k) = group[0];
            for &(_, _, _, t, k) in group {
                result.triangles[t as usize][k as usize] = result.source.len() as u32;
            }
            result.source.push(vertex);
            result.uvs.push(self.uvs[t as usize][k as usize]);
        }
        Ok(result)
    }
}

fn check_input(
    surface: &Surface,
    images: &[Image],
    sparse: &Reconstruction,
    options: &AtlasOptions,
) -> Result<()> {
    if images.len() != sparse.cameras.len() || !(1..=MAX_ATLAS_IMAGES).contains(&images.len()) {
        return Err(crate::error(format!(
            "Texture needs 1 to {MAX_ATLAS_IMAGES} photos with one camera slot each"
        )));
    }
    for image in images {
        image.validate()?;
    }
    options.validate(images)?;
    let n = surface.positions.len();
    if surface.triangles.is_empty()
        || surface.colors.len() != n
        || surface
            .positions
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e12)
        || surface.triangles.iter().flatten().any(|&i| i as usize >= n)
    {
        return Err(crate::error("Invalid surface for texturing"));
    }
    if surface.triangles.len() > MAX_ATLAS_TRIANGLES || n > MAX_ATLAS_VERTICES {
        return Err(crate::error(format!(
            "Texture surface exceeds the limit of {MAX_ATLAS_TRIANGLES} triangles or {MAX_ATLAS_VERTICES} vertices"
        )));
    }
    for camera in sparse.cameras.iter().flatten() {
        let numbers = camera.rotation.iter().flatten().chain(&camera.translation);
        if numbers
            .chain([&camera.cx, &camera.cy])
            .any(|v| !v.is_finite())
            || !camera.focal.is_finite()
            || camera.focal <= 0.
        {
            return Err(crate::error("Invalid camera for texturing"));
        }
    }
    if sparse.cameras.iter().all(Option::is_none) {
        return Err(crate::error("Texture needs at least one registered photo"));
    }
    Ok(())
}

/// Colour the surface from the photos.
///
/// Triangles are seen from the side their corners turn counter-clockwise, as
/// the dense stage produces them. The result depends only on the input.
pub fn bake_atlas(
    surface: &Surface,
    images: &[Image],
    sparse: &Reconstruction,
    options: &AtlasOptions,
    mut progress: impl FnMut(&str, usize, usize) -> bool,
) -> Result<TextureAtlas> {
    check_input(surface, images, sparse, options)?;
    let work = &mut Work::new(&mut progress);
    work.stage("texture", 1)?;
    // Only triangles count, not unused vertices: this size sets how close to
    // the camera plane anything may come.
    let corners = |t: usize| surface.triangles[t].map(|i| surface.positions[i as usize]);
    let (_, size) = area_samples::extent(surface.triangles.len(), corners)
        .ok_or_else(|| crate::error("The surface to texture has no area"))?;
    let views: Vec<Option<View>> = images
        .iter()
        .zip(&sparse.cameras)
        .enumerate()
        .map(|(i, (image, camera))| {
            let lens = options.lenses.get(i).and_then(Option::as_ref);
            camera
                .as_ref()
                .map(|camera| View::new(image, camera, lens, size, options))
        })
        .collect();
    let mesh = Mesh::new(surface, work)?;
    let (choice, gains) = choose_views(&mesh, &views, options, work)?;
    let Choice {
        mut label,
        shown,
        mut wide,
    } = choice;
    let density = unseen_density(&mesh, &views, &label, &wide, size);
    let mut parked = vec![false; label.len()];
    for t in 0..label.len() {
        if mesh.empty[t] {
            let fits = label[t] != NONE
                && views[label[t] as usize]
                    .as_ref()
                    .is_some_and(|view| select::chart_points(view, mesh.corners(t)).is_some());
            parked[t] = !fits || mesh.collapsed(t);
        } else if label[t] == NONE {
            label[t] = chart::axis_label(&mesh, t, wide.contains_key(&(t as u32)));
        }
    }
    wide::plan(&mut wide, &mesh, &label, options);
    let layout = Layout {
        mesh: &mesh,
        views: &views,
        density,
        wide: &wide,
    };
    let charts = chart::charts(&label, &layout, options.padding, &mut parked, work)?;
    let (charts, [width, height], scale) = pack(charts, &layout, &mut parked, options, work)?;
    let mut corners = bake::corners(&charts, &layout, scale, options.padding, label.len())?;
    let mut canvas = Canvas {
        width,
        height,
        rgb: vec![0; width * height * 3],
        owner: vec![EMPTY; width * height],
        source: vec![UNSEEN; width * height],
    };
    bake::own(&mut canvas, &charts, &corners, work)?;
    let tracer = Tracer {
        layout: &layout,
        corners: &corners,
        scale,
        min_cosine: options.min_view_cosine,
    };
    bake::fill(&mut canvas, &charts, &label, &tracer, work)?;
    let (texels, borrowed, inside) = bake::coverage(&canvas, &label, &corners);
    let seam_step_before = bake::seam_step(&canvas, &label, &mesh, &corners);
    bake::finish(&mut canvas, &charts, &tracer, &gains, options, work)?;
    let report = AtlasReport {
        scale,
        lowest_scale: lowest_scale(scale, &charts, &wide),
        charts: charts.len(),
        occupancy: inside as f64 / (width * height) as f64,
        unseen_area_share: unseen_share(&mesh, &shown, &texels),
        flat_area_share: flat_share(&mesh, &parked),
        borrowed_texel_share: borrowed as f64 / inside.max(1) as f64,
        gains,
        seam_step_before,
        seam_step_after: bake::seam_step(&canvas, &label, &mesh, &corners),
    };
    let mut chart_of = vec![0; label.len()];
    for (i, c) in charts.iter().enumerate() {
        for &t in &c.triangles {
            chart_of[t as usize] = i as u32;
        }
    }
    let mut photo: Vec<Option<u32>> = (0..label.len())
        .map(|t| match wide.get(&(t as u32)) {
            Some(w) if label[t] >= WIDE => Some(w.view),
            _ => (shown[t] && label[t] < AXIS).then_some(label[t]),
        })
        .collect();
    for (t, host, place) in hosts(&mesh, &label, &shown, &parked) {
        corners[t] = [corners[host][place]; 3];
        chart_of[t] = chart_of[host];
        photo[t] = photo[host].filter(|_| mesh.empty[t] || shown[t]);
    }
    let (w, h) = (width as f64, height as f64);
    Ok(TextureAtlas {
        width,
        height,
        rgb: canvas.rgb,
        uvs: corners
            .iter()
            .map(|c| c.map(|p| [((p[0] + 0.5) / w) as f32, ((p[1] + 0.5) / h) as f32]))
            .collect(),
        views: photo,
        charts: chart_of,
        report,
    })
}

/// Place the charts. Specks give up their charts if no photo shows them, or if
/// that lets all others keep clearly more of the photo resolution.
fn pack(
    charts: Vec<Chart>,
    layout: &Layout,
    parked: &mut [bool],
    options: &AtlasOptions,
    work: &mut Work,
) -> Result<(Vec<Chart>, [usize; 2], f64)> {
    let mut place = |charts: &mut [Chart]| {
        let (w, h, scale) = chart::pack(charts, options.padding, options.max_side, work)?;
        Ok(([w, h], scale))
    };
    let mut drop = |specks: &[Chart]| {
        for &t in specks.iter().flat_map(|c| &c.triangles) {
            parked[t as usize] = true;
        }
    };
    let (mut charts, specks) = chart::split_specks(charts, layout, options.padding, false);
    drop(&specks);
    let full = place(&mut charts);
    if matches!(full, Ok((_, scale)) if scale >= 1.) {
        let (side, scale) = full?;
        return Ok((charts, side, scale));
    }
    let (mut rest, mut specks) = chart::split_specks(charts, layout, options.padding, true);
    if !specks.is_empty()
        && let Ok((side, scale)) = place(&mut rest)
        && full.as_ref().map_or(0., |f: &([usize; 2], f64)| f.1) * 1.1 < scale
    {
        drop(&specks);
        return Ok((rest, side, scale));
    }
    rest.append(&mut specks);
    let (side, scale) = place(&mut rest)?;
    Ok((rest, side, scale))
}

fn flat_share(mesh: &Mesh, parked: &[bool]) -> f64 {
    let (mut flat, mut total) = (0., 0.);
    for (t, &parked) in parked.iter().enumerate() {
        let area = norm(mesh.normal(t));
        total += area;
        if parked && !mesh.empty[t] {
            flat += area;
        }
    }
    if total > 0. { flat / total } else { 0. }
}

/// A photo for every triangle that one shows, and the brightness factors.
fn choose_views(
    mesh: &Mesh,
    views: &[Option<View>],
    options: &AtlasOptions,
    work: &mut Work,
) -> Result<(Choice, Vec<[f32; 3]>)> {
    let mut selection = Selection::new(mesh, views);
    let mut levels = level::Levels::new(mesh);
    work.stage("texture-views", views.len())?;
    for (i, view) in views.iter().enumerate() {
        work.at(i)?;
        let Some(view) = view else {
            continue;
        };
        let depth = view.depth_buffer(mesh, work)?;
        selection.add_view(i, &depth, options, work)?;
        if options.level_colors {
            levels.add_view(i, view, &depth, options.min_view_cosine, work)?;
        }
    }
    let gains = if options.level_colors {
        levels.gains(views.len(), work)?
    } else {
        vec![[1.; 3]; views.len()]
    };
    work.stage("texture-charts", 1)?;
    Ok((selection.choose(options, work)?, gains))
}

/// Chart units per scene unit for parts no photo shows.
fn unseen_density(
    mesh: &Mesh,
    views: &[Option<View>],
    label: &[u32],
    wide: &BTreeMap<u32, Wide>,
    size: f64,
) -> f64 {
    let mut photo = select::resolution(mesh, views, label);
    if photo <= 0. && !wide.is_empty() {
        photo = wide.values().map(|w| w.photo).sum::<f64>() / wide.len() as f64;
    }
    if photo > 0. {
        photo * UNSEEN_RESOLUTION
    } else {
        // Nothing was seen at all: a small atlas of vertex colours.
        64. / size
    }
}

fn lowest_scale(scale: f64, charts: &[Chart], wide: &BTreeMap<u32, Wide>) -> f64 {
    let wide = charts
        .iter()
        .filter(|c| c.label >= WIDE)
        .flat_map(|c| &c.triangles)
        .filter_map(|t| wide.get(t))
        .map(|w| scale * w.density / w.photo);
    wide.fold(scale, f64::min)
}

/// Place in the atlas for triangles without a chart: a corner of another
/// triangle, at the same vertex if there is one and in a photo chart if possible.
fn hosts(
    mesh: &Mesh,
    label: &[u32],
    shown: &[bool],
    parked: &[bool],
) -> Vec<(usize, usize, usize)> {
    if !parked.contains(&true) {
        return Vec::new();
    }
    let mut at = vec![(NONE, 0u8); mesh.surface.positions.len()];
    let mut first = 0;
    // Later ranks replace earlier ones: best is a triangle its photo shows.
    let rank = |t: usize| u8::from(label[t] < AXIS) + u8::from(label[t] < AXIS && shown[t]);
    for wanted in 0..3 {
        let own = (0..mesh.len()).filter(|&t| !parked[t] && rank(t) == wanted);
        for t in own.rev() {
            for (k, &vertex) in mesh.joined[t].iter().enumerate() {
                at[vertex as usize] = (t as u32, k as u8);
            }
            first = t;
        }
    }
    (0..mesh.len())
        .filter(|&t| parked[t])
        .map(|t| {
            let near = mesh.joined[t].iter().map(|&v| at[v as usize]);
            let found = near.into_iter().filter(|h| h.0 != NONE);
            // The first corner among the best ranks.
            let host = found.min_by_key(|h| 2 - rank(h.0 as usize));
            let (host, k) = host.unwrap_or((first as u32, 0));
            (t, host as usize, k as usize)
        })
        .collect()
}

/// Area without any photo. Triangles too small to hold a texel count by
/// whether a photo shows them.
fn unseen_share(mesh: &Mesh, shown: &[bool], texels: &[(u32, u32)]) -> f64 {
    let (mut unseen, mut total) = (0., 0.);
    for (t, &(all, without)) in texels.iter().enumerate() {
        let area = norm(mesh.normal(t));
        total += area;
        unseen += area
            * if all > 0 {
                without as f64 / all as f64
            } else {
                f64::from(u8::from(!shown[t]))
            };
    }
    if total > 0. { unseen / total } else { 0. }
}
