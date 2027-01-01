//! Checks of a texture atlas that do not use its own code: colours read back
//! through uv, and the layout of the charts.
use super::painted_scene::Scene;
use math_core::*;
use photogrammetry_core::{
    Image, Reconstruction,
    camera::Camera,
    texture::{AtlasOptions, TextureAtlas, bake_atlas},
};

pub fn sparse(cameras: &[Camera]) -> Reconstruction {
    Reconstruction {
        cameras: cameras.iter().cloned().map(Some).collect(),
        points: Vec::new(),
        input_images: cameras.len(),
        reprojection_rmse: 0.,
    }
}

pub fn smooth(p: V3, _: usize) -> [f64; 3] {
    [
        128. + 60. * (p[0] * 3.).sin() + 30. * (p[1] * 2.).cos(),
        128. + 60. * (p[1] * 3. + 1.).sin() + 30. * (p[2] * 2.).cos(),
        128. + 60. * (p[2] * 3. + 2.).sin() + 30. * (p[0] * 2.).cos(),
    ]
}

/// Points inside each triangle with their place in the atlas.
pub fn probes(scene: &Scene, atlas: &TextureAtlas, n: usize) -> Vec<(usize, V3, [f64; 2])> {
    let mut result = Vec::new();
    for (t, triangle) in scene.surface.triangles.iter().enumerate() {
        let corners = triangle.map(|i| scene.surface.positions[i as usize]);
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                let w = [1. - u - v, u, v];
                let p = std::array::from_fn(|k| (0..3).map(|c| corners[c][k] * w[c]).sum());
                let uv =
                    std::array::from_fn(|k| (0..3).map(|c| atlas.uvs[t][c][k] as f64 * w[c]).sum());
                result.push((t, p, uv));
            }
        }
    }
    result
}

/// Mean and largest colour error against the paint, over triangles with a photo.
pub fn color_error(
    scene: &Scene,
    atlas: &TextureAtlas,
    paint: impl Fn(V3, usize) -> [f64; 3],
    n: usize,
) -> (f64, f64) {
    let (mut sum, mut worst, mut count) = (0., 0f64, 0);
    for (t, p, uv) in probes(scene, atlas, n) {
        if atlas.views[t].is_none() {
            continue;
        }
        let (got, want) = (atlas.sample(uv), paint(p, scene.object[t]));
        for k in 0..3 {
            let d = (got[k] as f64 - want[k]).abs();
            sum += d;
            worst = worst.max(d);
            count += 1;
        }
    }
    (sum / count as f64, worst)
}

pub fn bake(
    scene: &Scene,
    images: &[Image],
    cameras: &[Camera],
    options: &AtlasOptions,
) -> TextureAtlas {
    bake_atlas(
        &scene.surface,
        images,
        &sparse(cameras),
        options,
        |_, _, _| true,
    )
    .unwrap()
}

/// Independent check of the layout: uv inside, no texel under two triangles,
/// and free space between charts.
pub fn check_layout(scene: &Scene, atlas: &TextureAtlas, padding: usize) {
    let (w, h) = (atlas.width as f64, atlas.height as f64);
    let mut chart_at = vec![u32::MAX; atlas.width * atlas.height];
    let mut cover = vec![0u8; atlas.width * atlas.height];
    for t in 0..scene.surface.triangles.len() {
        let q = atlas.uvs[t].map(|uv| [uv[0] as f64 * w - 0.5, uv[1] as f64 * h - 0.5]);
        for p in q {
            let pad = padding as f64 - 1e-3;
            assert!(p[0] >= pad && p[1] >= pad && p[0] <= w - 1. - pad && p[1] <= h - 1. - pad);
        }
        let edge = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        let area = edge(q[0], q[1], q[2]);
        let range = |k: usize| {
            let low = q.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
            let high = q.iter().map(|p| p[k]).fold(0., f64::max);
            low.floor() as usize..=high.ceil() as usize
        };
        for y in range(1) {
            for x in range(0) {
                let p = [x as f64, y as f64];
                let inside = (0..3).all(|i| {
                    let (a, b) = (q[i], q[(i + 1) % 3]);
                    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                    edge(a, b, p) * area.signum() / length.max(1e-12) > 1e-2
                });
                if inside {
                    cover[y * atlas.width + x] += 1;
                    chart_at[y * atlas.width + x] = atlas.charts[t];
                }
            }
        }
    }
    assert!(
        cover.iter().all(|&c| c <= 1),
        "triangles overlap in the atlas"
    );
    for y in 0..atlas.height {
        for x in 0..atlas.width {
            let chart = chart_at[y * atlas.width + x];
            if chart == u32::MAX {
                continue;
            }
            for j in y..(y + 2 * padding).min(atlas.height) {
                for i in x.saturating_sub(2 * padding - 1)..(x + 2 * padding).min(atlas.width) {
                    let other = chart_at[j * atlas.width + i];
                    assert!(other == u32::MAX || other == chart, "charts are too close");
                }
            }
        }
    }
}
