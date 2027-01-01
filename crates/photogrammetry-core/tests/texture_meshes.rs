//! Atlases of surfaces as they come: noisy, with separate corners, with
//! triangles without area, far larger than the photos, and of any size.
use math_core::*;
use photogrammetry_core::{
    Image,
    camera::Camera,
    dense::Surface,
    texture::{AtlasOptions, TextureAtlas, bake_atlas, write_textured_glb},
};
#[allow(dead_code)]
#[path = "support/atlas_checks.rs"]
mod atlas_checks;
#[allow(dead_code)]
#[path = "support/glb_reader.rs"]
mod glb_reader;
#[allow(dead_code)]
#[path = "support/painted_scene.rs"]
mod painted_scene;
use atlas_checks::*;
use painted_scene::{Scene, ball_photos, look};

/// Cameras spread evenly over a sphere around the origin.
fn all_around(count: usize, distance: f64, focal: f64, side: usize) -> Vec<Camera> {
    (0..count)
        .map(|i| {
            let (a, z) = (
                i as f64 * 2.399_963,
                1. - 2. * (i as f64 + 0.5) / count as f64,
            );
            let r = (1. - z * z).sqrt();
            let from = scale([a.cos() * r, a.sin() * r, z], distance);
            look(from, [0.; 3], focal, side)
        })
        .collect()
}

fn random(state: &mut u64) -> f64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

/// Ball whose vertices are off by a share of the edge length.
fn rough_ball(rings: usize, noise: f64) -> Scene {
    let mut scene = Scene::ball(1., rings);
    let edge = std::f64::consts::PI / rings as f64;
    let mut state = 88_172_645_463_325_252;
    for p in &mut scene.surface.positions {
        // Triangles get thin towards the poles; the offsets do so too.
        let size = edge * noise * (1. - p[2] * p[2]).max(0.).sqrt();
        for v in p {
            let normal = (0..12).map(|_| random(&mut state)).sum::<f64>() - 6.;
            *v += size * normal;
        }
    }
    scene
}

#[test]
fn noise_and_many_photos_do_not_tear_the_surface_apart() {
    let scene = rough_ball(70, 0.2);
    let count = scene.surface.triangles.len();
    let mut charts = Vec::new();
    for photos in [16, 80] {
        let cameras = all_around(photos, 4., 500., 280);
        let images = ball_photos(&cameras, 1., smooth, 280);
        let atlas = bake(&scene, &images, &cameras, &AtlasOptions::default());
        check_layout(&scene, &atlas, 4);
        let (mean, _) = color_error(&scene, &atlas, |p, o| smooth(unit(p), o), 2);
        let r = &atlas.report;
        eprintln!(
            "{count} triangles, {photos} photos: {} charts, {}x{}, scale {}, flat {:.4}, unseen {:.4}, error {mean:.2}",
            r.charts, atlas.width, atlas.height, r.scale, r.flat_area_share, r.unseen_area_share
        );
        assert_eq!(r.scale, 1.);
        assert!(mean < 1.5, "{mean}");
        assert!(r.flat_area_share < 0.01);
        charts.push(r.charts);
    }
    assert!(charts[0] < count / 40, "{charts:?}");
    // More photos of the same thing must not multiply the charts: each photo
    // may add its own, but not one per triangle.
    assert!(charts[1] < charts[0] * 2 + 80, "{charts:?}");
}

#[test]
fn an_overfull_atlas_gives_up_specks_before_resolution_and_says_so() {
    let scene = rough_ball(70, 0.5);
    let cameras = all_around(24, 4., 500., 280);
    let images = ball_photos(&cameras, 1., smooth, 280);
    let bake = |max_side: usize| {
        let options = AtlasOptions {
            max_side,
            ..Default::default()
        };
        bake(&scene, &images, &cameras, &options)
    };
    let (small, large) = (bake(512), bake(4096));
    for atlas in [&small, &large] {
        check_layout(&scene, atlas, 4);
        let r = &atlas.report;
        eprintln!(
            "{}x{}: {} charts, scale {:.3}, flat {:.3}",
            atlas.width, atlas.height, r.charts, r.scale, r.flat_area_share
        );
    }
    assert_eq!(large.report.scale, 1.);
    assert!(small.report.charts < large.report.charts);
    assert!(small.report.flat_area_share > large.report.flat_area_share);
    // A flat triangle has one place in the atlas and a photo if one shows it.
    let flat = |a: &TextureAtlas| {
        let one = |uv: &&[[f32; 2]; 3]| uv[0] == uv[1] && uv[1] == uv[2];
        a.uvs.iter().filter(one).count()
    };
    assert!(flat(&small) > flat(&large));
    let seen = |a: &TextureAtlas| a.views.iter().filter(|v| v.is_some()).count();
    assert_eq!(seen(&small), seen(&large));
}

#[test]
fn separate_corners_give_the_atlas_of_shared_ones() {
    let scene = Scene::ball(1., 40);
    let cameras = all_around(12, 4., 400., 240);
    let images = ball_photos(&cameras, 1., smooth, 240);
    let shared = bake(&scene, &images, &cameras, &AtlasOptions::default());
    let mut soup = Scene {
        surface: Surface::default(),
        object: scene.object.clone(),
    };
    for triangle in &scene.surface.triangles {
        let n = soup.surface.positions.len() as u32;
        for &i in triangle {
            (soup.surface.positions).push(scene.surface.positions[i as usize]);
            (soup.surface.colors).push(scene.surface.colors[i as usize]);
        }
        soup.surface.triangles.push([n, n + 1, n + 2]);
    }
    let separate = bake(&soup, &images, &cameras, &AtlasOptions::default());
    assert!(shared.report.charts <= 12);
    assert!(shared == separate);
}

#[test]
fn triangles_without_area_take_no_room() {
    let scene = Scene::ball(1., 30);
    let cameras = all_around(12, 4., 400., 240);
    let images = ball_photos(&cameras, 1., smooth, 240);
    let clean = bake(&scene, &images, &cameras, &AtlasOptions::default());
    let mut untidy = Scene {
        surface: scene.surface.clone(),
        object: scene.object.clone(),
    };
    let s = &mut untidy.surface;
    for t in scene.surface.triangles.iter().step_by(2) {
        // A doubled corner, a point, and a flat triangle with a corner in the
        // middle of an edge, as mesh repair leaves them.
        s.triangles.extend([[t[0], t[1], t[1]], [t[2]; 3]]);
        let [a, b] = [t[0], t[1]].map(|i| s.positions[i as usize]);
        let middle = s.positions.len() as u32;
        s.positions.push(scale(add(a, b), 0.5));
        s.colors.push([0; 3]);
        s.triangles.push([t[0], middle, t[1]]);
    }
    untidy.object.resize(s.triangles.len(), 0);
    let atlas = bake(&untidy, &images, &cameras, &AtlasOptions::default());
    let count = scene.surface.triangles.len();
    eprintln!("{} and {} charts", clean.report.charts, atlas.report.charts);
    assert_eq!(atlas.report.charts, clean.report.charts);
    assert_eq!((atlas.width, atlas.height), (clean.width, clean.height));
    assert!(atlas.uvs[..count] == clean.uvs[..]);
    assert!(atlas.views[..count] == clean.views[..]);
    assert!(atlas.report.unseen_area_share < 1e-9 && atlas.report.flat_area_share == 0.);
    check_layout(&untidy, &atlas, 4);
    // Every corner keeps its own uv through the split into vertices.
    let model = glb_reader::read(&write_textured_glb(&untidy.surface, &atlas).unwrap());
    for (t, triangle) in model.triangles.iter().enumerate() {
        assert_eq!(triangle.map(|i| model.uvs[i as usize]), atlas.uvs[t]);
    }
    // Nothing but such triangles is refused with the reason.
    let mut only = scene.surface.clone();
    only.triangles = vec![[0, 1, 1]; 5];
    let error = bake_atlas(
        &only,
        &images,
        &sparse(&cameras),
        &AtlasOptions::default(),
        |_, _, _| true,
    )
    .unwrap_err();
    assert!(error.message.contains("no area"), "{}", error.message);
}

/// Print on a floor, about ten photo pixels per wave.
fn print(p: V3, _: usize) -> [f64; 3] {
    let wave = |v: f64| 128. + 90. * (v * 150.).sin();
    [wave(p[0]), wave(p[1]), wave(p[0] + p[1])]
}

#[test]
fn a_floor_of_two_triangles_keeps_the_photo_resolution() {
    let side = 400;
    let cameras: Vec<Camera> = (0..6)
        .map(|i| {
            let a = i as f64 * 1.047;
            look([0.7 * a.cos(), 0.7 * a.sin(), 1.5], [0.; 3], 420., side)
        })
        .collect();
    // Painted from a small floor: the photos show nothing beyond it.
    let images: Vec<Image> = cameras
        .iter()
        .map(|c| {
            let mut rgb = Vec::new();
            for i in 0..side * side {
                let ray = mv(
                    tr(c.rotation),
                    c.ray([(i % side) as f64, (i / side) as f64]),
                );
                let p = add(c.center(), scale(ray, -c.center()[2] / ray[2]));
                rgb.extend(print(p, 0).map(|v| v.round() as u8));
            }
            Image {
                width: side,
                height: side,
                rgb,
                focal: c.focal,
            }
        })
        .collect();
    let error = |size: f64, n: usize, max_side: usize| {
        let mut floor = Scene::default();
        let corner = [-size / 2., -size / 2., 0.];
        floor.quad(0, corner, [size, 0., 0.], [0., size, 0.], n);
        let options = AtlasOptions {
            max_side,
            ..Default::default()
        };
        let atlas = bake(&floor, &images, &cameras, &options);
        check_layout(&floor, &atlas, 4);
        let (mut sum, mut count) = (0., 0);
        for (_, p, uv) in probes(&floor, &atlas, (size * 200.) as usize / n) {
            if p[0].hypot(p[1]) < 0.3 {
                sum += (atlas.sample(uv)[0] as f64 - print(p, 0)[0]).abs();
                count += 1;
            }
        }
        assert!(count > 500, "{count}");
        let mean = sum / count as f64;
        let r = &atlas.report;
        eprintln!(
            "{size} m, {} triangles: {}x{}, scale {:.3}, lowest {:.3}, unseen {:.2}, error {mean:.2}",
            2 * n * n,
            atlas.width,
            atlas.height,
            r.scale,
            r.lowest_scale,
            r.unseen_area_share
        );
        if n == 1 {
            assert!(atlas.views.iter().all(Option::is_some));
        }
        (mean, atlas.report)
    };
    for size in [4., 7.] {
        let (fine, _) = error(size, 40, 4096);
        for n in [1, 2] {
            let (coarse, report) = error(size, n, 4096);
            assert!(coarse < 1.5 * fine + 0.5, "{size} {n}: {coarse} {fine}");
            assert!(report.lowest_scale > 0.99, "{}", report.lowest_scale);
        }
    }
    // Too large for the atlas: coarser, and the report says how much.
    let (_, report) = error(4., 1, 512);
    assert!(report.scale > 0.99 && (0.2..0.5).contains(&report.lowest_scale));
}

#[test]
fn neither_the_unit_nor_an_unused_vertex_matters() {
    let scene = Scene::ball(1., 24);
    let cameras = all_around(8, 4., 300., 180);
    let images = ball_photos(&cameras, 1., smooth, 180);
    let wanted = bake(&scene, &images, &cameras, &AtlasOptions::default());
    assert_eq!(wanted.report.unseen_area_share, 0.);
    for unit in [1e-9, 1e-12, 1e7] {
        let mut small = scene.surface.clone();
        for p in &mut small.positions {
            *p = scale(*p, unit);
        }
        let mut near = cameras.clone();
        for c in &mut near {
            c.translation = scale(c.translation, unit);
        }
        let sparse = sparse(&near);
        let options = AtlasOptions::default();
        let atlas = bake_atlas(&small, &images, &sparse, &options, |_, _, _| true).unwrap();
        assert_eq!(atlas.report.unseen_area_share, 0., "{unit}");
        assert_eq!(atlas.views, wanted.views);
        assert_eq!((atlas.width, atlas.height), (wanted.width, wanted.height));
    }
    let mut stray = Scene {
        surface: scene.surface.clone(),
        object: scene.object.clone(),
    };
    stray.surface.positions.push([1e9, 0., 0.]);
    stray.surface.colors.push([0; 3]);
    let atlas = bake(&stray, &images, &cameras, &AtlasOptions::default());
    assert!(atlas == wanted);
}
