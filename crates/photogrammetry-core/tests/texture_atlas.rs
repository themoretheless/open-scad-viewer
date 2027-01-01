//! The atlas is checked against small analytic scenes: a ray caster paints the
//! photos from a colour that is known at every point of the surface.
use math_core::*;
use photogrammetry_core::{
    Image, Point, Reconstruction,
    calibration::Calibration,
    camera::Camera,
    dense::{DenseOptions, Surface, compact, densify_with_options},
    texture::{AtlasOptions, bake_atlas, encode_png, write_textured_glb},
};
#[allow(dead_code)]
#[path = "support/atlas_checks.rs"]
mod atlas_checks;
#[path = "../examples/support/dense_fixture.rs"]
mod fixture;
#[path = "support/glb_reader.rs"]
mod glb_reader;
#[path = "support/painted_scene.rs"]
mod painted_scene;
use atlas_checks::*;
use painted_scene::{Scene, around, look};

#[test]
fn colours_read_back_through_uv_match_the_surface() {
    let mut block = Scene::default();
    block.block(0, [-0.7, -0.5, -0.4], [0.7, 0.5, 0.4], 6);
    for (name, scene) in [("block", block), ("ball", Scene::ball(0.9, 24))] {
        let cameras = around(3.5, 6, 260., 200);
        let images = scene.photos(&cameras, smooth, 200);
        let atlas = bake(&scene, &images, &cameras, &AtlasOptions::default());
        let (mean, worst) = color_error(&scene, &atlas, smooth, 5);
        eprintln!("{name}: mean {mean:.3} worst {worst:.2} {:?}", atlas.report);
        check_layout(&scene, &atlas, 4);
        assert!(atlas.views.iter().all(Option::is_some));
        assert_eq!(atlas.report.scale, 1.);
        assert_eq!(atlas.report.unseen_area_share, 0.);
        assert!(atlas.report.charts < 40, "{}", atlas.report.charts);
        assert!(mean < 0.8 && worst < 8., "{name}: {mean} {worst}");
    }
}

/// A steep ramp turns a colour error into a distance: perspective and lens
/// must be undone to far below one texel although the triangles are huge.
#[test]
fn uv_interpolation_meets_the_photo_below_a_tenth_of_a_texel() {
    fn ramp(p: V3, _: usize) -> [f64; 3] {
        // About two levels per photo pixel, folded smoothly to stay in range.
        let wave = |v: f64| 128. + 110. * (v * 3.6).sin();
        [wave(p[0]), wave(p[1]), wave(p[0] + p[1])]
    }
    let mut wall = Scene::default();
    wall.quad(0, [-1., 1., 0.], [2., 0., 0.], [0., -2., 0.], 1);
    let side = 320;
    let camera = look([1.5, -1.2, -2.6], [0., 0., 0.1], 300., side);
    let lens = Calibration {
        width: side,
        height: side,
        fx: 300.,
        fy: 300.,
        cx: side as f64 / 2.,
        cy: side as f64 / 2.,
        k1: -0.18,
        k2: 0.03,
        k3: 0.,
        p1: 0.,
        p2: 0.,
    };
    for lens in [None, Some(lens)] {
        let image = wall.photo(&camera, lens.as_ref(), ramp, side);
        let cameras = [camera.clone()];
        let options = AtlasOptions {
            lenses: vec![lens.clone()],
            ..Default::default()
        };
        let atlas = bake(&wall, std::slice::from_ref(&image), &cameras, &options);
        let texel = (wall.surface.triangles.iter().zip(&atlas.uvs))
            .map(|(t, uv)| {
                let [a, b, _] = t.map(|i| wall.surface.positions[i as usize]);
                let d = [0, 1].map(|k| (uv[1][k] - uv[0][k]) as f64 * atlas.width as f64);
                norm(sub(b, a)) / d[0].hypot(d[1])
            })
            .fold(0., f64::max);
        // The whole chain back: photo noise of half a level included.
        let slope = 110. * 3.6;
        let (mut sum, mut count) = (0., 0);
        for (_, p, uv) in probes(&wall, &atlas, 90) {
            let edge = p[0].abs().max(p[1].abs());
            if edge > 0.97 || (p[0] * 3.6).cos().abs() < 0.7 {
                continue;
            }
            let d = atlas.sample(uv)[0] as f64 - ramp(p, 0)[0];
            sum += (d / (slope * (p[0] * 3.6).cos())).powi(2);
            count += 1;
        }
        let rms = (sum / count as f64).sqrt() / texel;
        eprintln!("lens {}: {rms:.4} texels rms over {count}", lens.is_some());
        assert!(count > 500 && rms < 0.1, "{rms}");
        if lens.is_some() {
            // The same photo taken for a pinhole image must fail this check.
            let wrong = bake(&wall, &[image], &cameras, &AtlasOptions::default());
            let (bad, _) = color_error(&wall, &wrong, ramp, 40);
            let (good, _) = color_error(&wall, &atlas, ramp, 40);
            eprintln!("colour error {good:.2} with the lens, {bad:.2} without");
            assert!(bad > 5. * good);
        }
    }
}

fn plate_scene() -> (Scene, Vec<Camera>) {
    let mut scene = Scene::default();
    // Wall at z = 0 and a plate at z = -1 in front; the cameras stand at
    // negative z and look towards positive z.
    scene.quad(0, [-1.5, 1.5, 0.], [3., 0., 0.], [0., -3., 0.], 1);
    scene.quad(1, [-0.4, 0.3, -1.], [0.8, 0., 0.], [0., -0.6, 0.], 2);
    let cameras = [
        [-2.2, 0.2, -4.],
        [2.2, -0.2, -4.],
        [0.1, 1.7, -4.],
        [0., 0., -4.2],
    ]
    .map(|from| look(from, [0.; 3], 220., 240));
    (scene, cameras.to_vec())
}

fn plate_paint(p: V3, object: usize) -> [f64; 3] {
    if object == 1 {
        [240., 10., 10.]
    } else {
        [
            20.,
            130. + 60. * (p[0] * 4.).sin(),
            130. + 60. * (p[1] * 4.).cos(),
        ]
    }
}

#[test]
fn hidden_surface_never_takes_the_colour_of_what_stands_in_front() {
    let (scene, cameras) = plate_scene();
    let images = scene.photos(&cameras, plate_paint, 240);
    let atlas = bake(&scene, &images, &cameras, &AtlasOptions::default());
    eprintln!("{:?}", atlas.report);
    let mut reddest = 0f32;
    let mut palest = 255f32;
    for (t, p, uv) in probes(&scene, &atlas, 120) {
        let red = atlas.sample(uv)[0];
        if scene.object[t] == 0 {
            reddest = reddest.max(red);
        } else if p[0].abs() < 0.38 && p[1].abs() < 0.28 {
            palest = palest.min(red);
        }
    }
    eprintln!("wall red at most {reddest}, plate red at least {palest}");
    assert!(reddest <= 22. && palest >= 235., "{reddest} {palest}");
    let (mean, worst) = color_error(&scene, &atlas, plate_paint, 60);
    eprintln!("mean {mean:.2} worst {worst:.1}");
    assert!(mean < 1.);
    assert!(atlas.report.borrowed_texel_share > 0.01);
    assert_eq!(atlas.report.unseen_area_share, 0.);

    // With the frontal photo alone the wall behind the plate is unknown, and
    // the report says how much of it.
    let only = [cameras[3].clone()];
    let atlas = bake(&scene, &images[3..], &only, &AtlasOptions::default());
    let worst = probes(&scene, &atlas, 120)
        .into_iter()
        .filter(|q| scene.object[q.0] == 0)
        .map(|q| atlas.sample(q.2)[0])
        .fold(0., f32::max);
    assert!(worst <= 22., "{worst}");
    // Shadow of the plate: 0.8 x 0.6 seen from 4.2, grown by 4.2 / 3.2.
    let shadow = 0.48 * (4.2f64 / 3.2).powi(2) / (9. + 0.48);
    let share = atlas.report.unseen_area_share;
    eprintln!("unseen {share:.4}, geometric shadow {shadow:.4}");
    assert!(share > shadow && share < shadow * 1.35);
}

#[test]
fn unseen_triangles_are_reported_and_keep_vertex_colours() {
    let mut scene = Scene::default();
    scene.block(0, [-0.5; 3], [0.5; 3], 3);
    let cameras = [[0.3, 0.2, 4.], [-0.3, -0.2, 4.]].map(|f| look(f, [0.; 3], 300., 160));
    let images = scene.photos(&cameras, smooth, 160);
    let atlas = bake(&scene, &images, &cameras, &AtlasOptions::default());
    check_layout(&scene, &atlas, 4);
    for (t, triangle) in scene.surface.triangles.iter().enumerate() {
        let top = triangle
            .iter()
            .all(|&i| scene.surface.positions[i as usize][2] == 0.5);
        assert_eq!(atlas.views[t].is_some(), top);
    }
    assert!((atlas.report.unseen_area_share - 5. / 6.).abs() < 1e-9);
    for (t, _, uv) in probes(&scene, &atlas, 4) {
        if atlas.views[t].is_none() {
            assert_eq!(atlas.sample(uv), [10., 20., 30.]);
        }
    }
    let mut blind = sparse(&cameras);
    blind.cameras[0] = None;
    blind.cameras[1] = Some(look([0., 0., 4.], [0., 0., 8.], 300., 160));
    let atlas = bake_atlas(
        &scene.surface,
        &images,
        &blind,
        &AtlasOptions::default(),
        |_, _, _| true,
    )
    .unwrap();
    assert_eq!(atlas.report.unseen_area_share, 1.);
}

#[test]
fn brightness_differences_between_photos_are_levelled() {
    let scene = Scene::ball(0.9, 24);
    let cameras = around(3.5, 5, 240., 180);
    let mut images = scene.photos(&cameras, smooth, 180);
    let factor = |i: usize| 0.75 + 0.1 * ((i * 7) % 5) as f64;
    for (i, image) in images.iter_mut().enumerate() {
        for v in &mut image.rgb {
            *v = (*v as f64 * factor(i)).round().min(255.) as u8;
        }
    }
    let level = bake(&scene, &images, &cameras, &AtlasOptions::default());
    let raw = AtlasOptions {
        level_colors: false,
        ..Default::default()
    };
    let raw = bake(&scene, &images, &cameras, &raw);
    let corrected: Vec<f64> = (level.report.gains.iter().enumerate())
        .map(|(i, g)| g[1] as f64 * factor(i))
        .collect();
    let mean = corrected.iter().sum::<f64>() / corrected.len() as f64;
    let spread = corrected
        .iter()
        .map(|c| (c / mean - 1.).abs())
        .fold(0., f64::max);
    let (before, after) = (
        level.report.seam_step_before.unwrap(),
        level.report.seam_step_after.unwrap(),
    );
    eprintln!("gain spread left {spread:.5}, seams {before:.2} -> {after:.2}");
    assert!(spread < 0.01, "{spread}");
    assert!(after < 0.1 * before && after < 2., "{before} {after}");
    assert_eq!(raw.report.seam_step_after, raw.report.seam_step_before);
}

#[test]
fn a_small_atlas_shrinks_all_charts_alike() {
    let scene = Scene::ball(0.9, 20);
    let cameras = around(3.5, 5, 380., 260);
    let images = scene.photos(&cameras, smooth, 260);
    let options = AtlasOptions {
        max_side: 256,
        smoothing: 1.,
        ..Default::default()
    };
    let atlas = bake(&scene, &images, &cameras, &options);
    let (mean, worst) = color_error(&scene, &atlas, smooth, 4);
    eprintln!("mean {mean:.2} worst {worst:.1} {:?}", atlas.report);
    assert!(atlas.width <= 256 && atlas.height <= 256);
    assert!(atlas.report.scale < 1. && atlas.report.scale > 0.1);
    check_layout(&scene, &atlas, 4);
    assert!(mean < 2.5, "{mean}");
    let tiny = AtlasOptions {
        max_side: 64,
        padding: 16,
        smoothing: 0.,
        ..Default::default()
    };
    let error = bake_atlas(
        &scene.surface,
        &images,
        &sparse(&cameras),
        &tiny,
        |_, _, _| true,
    )
    .unwrap_err();
    assert!(error.message.contains("64 pixels"), "{}", error.message);
}

#[test]
fn same_input_gives_same_bytes_and_cancel_works_at_every_stage() {
    let (scene, cameras) = plate_scene();
    let images = scene.photos(&cameras, plate_paint, 240);
    let options = AtlasOptions::default();
    let a = bake(&scene, &images, &cameras, &options);
    assert!(a == bake(&scene, &images, &cameras, &options));
    let mut stages: Vec<String> = Vec::new();
    bake_atlas(
        &scene.surface,
        &images,
        &sparse(&cameras),
        &options,
        |s, done, total| {
            assert!(done <= total);
            if stages.last().is_none_or(|l| l != s) {
                stages.push(s.into());
            }
            true
        },
    )
    .unwrap();
    assert!(stages.len() >= 5, "{stages:?}");
    for stop in &stages {
        let result = bake_atlas(
            &scene.surface,
            &images,
            &sparse(&cameras),
            &options,
            |s, _, _| s != stop,
        );
        assert_eq!(result.unwrap_err().message, "Cancelled");
    }
}

#[test]
fn wrong_input_is_refused() {
    let (scene, cameras) = plate_scene();
    let images = scene.photos(&cameras, plate_paint, 240);
    let good = sparse(&cameras);
    let fails = |surface: &Surface, images: &[Image], sparse: &Reconstruction, o: &AtlasOptions| {
        bake_atlas(surface, images, sparse, o, |_, _, _| true).unwrap_err();
    };
    let o = AtlasOptions::default();
    let s = &scene.surface;
    fails(&Surface::default(), &images, &good, &o);
    fails(s, &images[1..], &good, &o);
    let mut bad = s.clone();
    bad.triangles[0][0] = 9999;
    fails(&bad, &images, &good, &o);
    let mut bad = s.clone();
    bad.positions[0][1] = f64::NAN;
    fails(&bad, &images, &good, &o);
    let mut bad = s.clone();
    bad.colors.pop();
    fails(&bad, &images, &good, &o);
    let mut none = good.clone();
    none.cameras = vec![None; 4];
    fails(s, &images, &none, &o);
    let mut nan = good.clone();
    nan.cameras[0].as_mut().unwrap().focal = f64::NAN;
    fails(s, &images, &nan, &o);
    for options in [
        AtlasOptions {
            max_side: 1000,
            ..o.clone()
        },
        AtlasOptions {
            max_side: 8192,
            ..o.clone()
        },
        AtlasOptions {
            padding: 0,
            ..o.clone()
        },
        AtlasOptions {
            min_view_cosine: f64::NAN,
            ..o.clone()
        },
        AtlasOptions {
            smoothing: -1.,
            ..o.clone()
        },
        AtlasOptions {
            lenses: vec![None],
            ..o.clone()
        },
    ] {
        fails(s, &images, &good, &options);
    }
}

#[test]
fn glb_and_png_bytes_read_back() {
    let mut scene = Scene::default();
    scene.block(0, [999.5, -0.5, -0.5], [1000.5, 0.5, 0.5], 2);
    let cameras = [[1003., 2., 2.], [997., -2., -2.5]].map(|f| look(f, [1000., 0., 0.], 300., 128));
    let images = scene.photos(&cameras, smooth, 128);
    let atlas = bake(&scene, &images, &cameras, &AtlasOptions::default());
    let glb = write_textured_glb(&scene.surface, &atlas).unwrap();
    let model = glb_reader::read(&glb);
    assert_eq!((model.width, model.height), (atlas.width, atlas.height));
    assert!(model.rgb == atlas.rgb);
    assert_eq!(model.triangles.len(), scene.surface.triangles.len());
    for (t, triangle) in model.triangles.iter().enumerate() {
        for k in 0..3 {
            let i = triangle[k] as usize;
            let want = scene.surface.positions[scene.surface.triangles[t][k] as usize];
            for c in 0..3 {
                let got = model.positions[i][c] as f64 + model.translation[c];
                assert!((got - want[c]).abs() < 1e-6);
            }
            assert_eq!(model.uvs[i], atlas.uvs[t][k]);
        }
    }
    // More than one stored block, and a size whose rows do not align with it.
    let rgb: Vec<u8> = (0..301 * 97 * 3).map(|i| (i * 31 % 251) as u8).collect();
    let (w, h, back) = glb_reader::read_png(&encode_png(301, 97, &rgb).unwrap());
    assert!((w, h) == (301, 97) && back == rgb);
    assert!(encode_png(3, 3, &[0; 5]).is_err());
    let mut other = scene.surface.clone();
    other.triangles.pop();
    assert!(write_textured_glb(&other, &atlas).is_err());
}

/// The whole way: depth maps of small photos, their noisy open surface of many
/// patches, and the atlas on top of it.
#[test]
fn a_dense_surface_gets_sharper_colours_than_its_vertices() {
    for (thin, volume) in [(false, true), (true, true), (true, false)] {
        let scene = fixture::Scene { angle: 15., thin };
        let (images, sparse, _) = fixture::fixture(scene);
        let options = DenseOptions {
            max_side: fixture::SIDE,
            shared_volume: volume,
            ..DenseOptions::accurate()
        };
        let dense = densify_with_options(&images, &sparse, &options, |_, _, _| true).unwrap();
        // Full density first, for the layout: patches overlap in many layers
        // and most triangles are smaller than a texel.
        let count = dense.surface.triangles.len();
        let whole = Scene {
            surface: dense.surface.clone(),
            object: vec![0; count],
        };
        let atlas = bake_atlas(
            &whole.surface,
            &images,
            &sparse,
            &AtlasOptions::default(),
            |_, _, _| true,
        )
        .unwrap();
        eprintln!("{count} triangles in {} charts", atlas.report.charts);
        check_layout(&whole, &atlas, 4);
        assert!(atlas.report.charts < count / 40);
        // At full density every photo pixel has its own vertex and a texture adds
        // nothing; it pays for the coarse surface an exported model has.
        let surface = compact(&dense.surface, 24).unwrap();
        let atlas = bake_atlas(
            &surface,
            &images,
            &sparse,
            &AtlasOptions::default(),
            |_, _, _| true,
        )
        .unwrap();
        let camera = sparse.cameras[1].as_ref().unwrap();
        let (mut by_atlas, mut by_vertex, mut count) = (0., 0., 0);
        for (t, triangle) in surface.triangles.iter().enumerate() {
            let w = [0.5, 0.3, 0.2];
            let mix = |f: &dyn Fn(usize) -> f64| (0..3).map(|c| f(c) * w[c]).sum::<f64>();
            let p: V3 =
                std::array::from_fn(|k| mix(&|c| surface.positions[triangle[c] as usize][k]));
            let Some(pixel) = camera.project(p) else {
                continue;
            };
            let far = fixture::SIDE as f64 - 2.;
            if pixel.iter().any(|v| !(1. ..far).contains(v))
                || norm(sub(scene.hit(camera, pixel).0, p)) > 0.02
            {
                continue;
            }
            let (x, y) = (pixel[0] as usize, pixel[1] as usize);
            let (fx, fy) = (pixel[0].fract(), pixel[1].fract());
            let at = |x: usize, y: usize| images[1].rgb[(y * fixture::SIDE + x) * 3] as f64;
            let want = (at(x, y) * (1. - fx) + at(x + 1, y) * fx) * (1. - fy)
                + (at(x, y + 1) * (1. - fx) + at(x + 1, y + 1) * fx) * fy;
            let uv = std::array::from_fn(|k| mix(&|c| atlas.uvs[t][c][k] as f64));
            by_atlas += (atlas.sample(uv)[0] as f64 - want).abs();
            by_vertex += (mix(&|c| surface.colors[triangle[c] as usize][0] as f64) - want).abs();
            count += 1;
        }
        let (by_atlas, by_vertex) = (by_atlas / count as f64, by_vertex / count as f64);
        eprintln!(
            "{} triangles, atlas {by_atlas:.2}, vertices {by_vertex:.2}, {:?}",
            surface.triangles.len(),
            atlas.report
        );
        assert!(count > 500 && by_atlas < 0.5 * by_vertex);
        assert!(atlas.report.unseen_area_share < 0.05);
        assert_eq!(atlas.report.scale, 1.);
    }
}

/// Cost on a surface of the size the dense stage makes. Run by hand:
/// `cargo test --release --test texture_atlas -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn large_surface_timing() {
    let side = 1024;
    let scene = Scene::ball(0.9, 400);
    let cameras = around(3.5, 8, 1300., side);
    let images = painted_scene::ball_photos(&cameras, 0.9, smooth, side);
    let start = std::time::Instant::now();
    let mut last = (String::new(), 0.);
    let atlas = bake_atlas(
        &scene.surface,
        &images,
        &sparse(&cameras),
        &AtlasOptions::default(),
        |stage, _, _| {
            if stage != last.0 {
                let now = start.elapsed().as_secs_f64();
                eprintln!("{} {:.2} s", last.0, now - last.1);
                last = (stage.into(), now);
            }
            true
        },
    )
    .unwrap();
    let (mean, worst) = color_error(&scene, &atlas, smooth, 1);
    eprintln!(
        "{} triangles, {} photos, {:.2} s, {} x {}, scale {:.3}, {} charts, error {mean:.2} / {worst:.1}",
        scene.surface.triangles.len(),
        images.len(),
        start.elapsed().as_secs_f64(),
        atlas.width,
        atlas.height,
        atlas.report.scale,
        atlas.report.charts
    );
}
