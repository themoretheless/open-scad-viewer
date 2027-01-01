//! Scans that are awkward in ordinary ways: a flat object on a large table, a noisy
//! table, loose specks, a front that failed to match, patches seen from behind, rooms.
use math_core::*;
use photogrammetry_core::{
    Reconstruction,
    camera::Camera,
    dense::{
        DenseOptions, Surface, ViewDepth,
        closed::{
            BasePlane, BaseSupport, ClosedOptions, ClosedSurface, Origin, close_surface,
            close_surface_with_views,
        },
        densify_with_options,
    },
};
use std::f64::consts::{PI, TAU};
#[allow(dead_code)]
#[path = "../examples/support/dense_fixture.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "support/closed_scan.rs"]
mod scans;
use photogrammetry_core::{Image, Point};
use scans::*;

fn close_with_views(
    input: &Surface,
    cams: &[Camera],
    views: &[ViewDepth],
    options: &ClosedOptions,
) -> ClosedSurface {
    let closed =
        close_surface_with_views(input, &sparse(cams), views, options, |_, _, _| true).unwrap();
    println!("{:?}", closed.report);
    assert_closed(&closed);
    closed
}
fn failure(input: &Surface, cams: &[Camera], options: &ClosedOptions) -> String {
    close_surface(input, &sparse(cams), options, |_, _, _| true)
        .unwrap_err()
        .message
}
fn estimated(n: usize) -> ClosedOptions {
    ClosedOptions {
        base: BaseSupport::Estimate,
        ..cells(n)
    }
}

/// Table with its top at zero and `half` to each side, without its sides.
fn table(p: V3, half: f64) -> f64 {
    cuboid(p, [0., 0., -0.5], [half, half, 0.5])
}
fn off_table(half: f64) -> impl Fn(V3) -> bool {
    move |p| p[2] < -1e-3 || (p[2] < 1e-3 && p[0].abs().max(p[1].abs()) > half - 1e-3)
}
/// Observed vertices further than `steps` beyond the sides of an upright box.
fn skirt(closed: &ClosedSurface, half: [f64; 2], steps: f64) -> usize {
    let gap = steps * closed.report.spacing;
    closed
        .surface
        .positions
        .iter()
        .zip(&closed.vertex_origin)
        .filter(|(p, origin)| {
            **origin == Origin::Observed && (0..2).any(|k| p[k].abs() > half[k] + gap)
        })
        .count()
}

#[test]
fn a_flat_object_on_a_large_table_keeps_its_top() {
    // Like a book on a table five times its size. In steps of a grid around the table
    // the book is no thicker than what was taken for the support.
    let cams = cameras([0.; 3], 5., &[(25., 9), (45., 9), (70., 6), (89., 1)]);
    for (thickness, half, noise) in [(0.05, 2., 2e-4), (0.03, 1.5, 2e-4), (0.05, 2., 2e-3)] {
        let book = |p: V3| cuboid(p, [0., 0., thickness / 2.], [0.4, 0.3, thickness / 2.]);
        let scene = |p: V3| book(p).min(table(p, half));
        let input = scan_on_table(&scene, &cams, noise, &off_table(half));
        let bounded = ClosedOptions {
            bounds: Some([[-0.5, -0.4, -0.1], [0.5, 0.4, 1.]]),
            ..on_plane(96, 0.)
        };
        for options in [on_plane(96, 0.), estimated(96), bounded] {
            let closed = close(&input, &cams, &options);
            let fit = measure(&closed, &book, 0.48 * thickness);
            println!("{thickness} {noise} {fit:?}");
            assert!(fit.volume.abs() < 0.05, "{fit:?}");
            assert!(closed.report.support_layer < 0.25 * thickness);
            let top = closed.surface.positions.iter().map(|p| p[2]);
            assert!((top.fold(0., f64::max) / thickness - 1.).abs() < 0.1);
            // A triangle at the foot may reach one pixel of a flat view, 0.08, outwards.
            let step = closed.report.spacing * 86.;
            assert!((0.79..0.96).contains(&step), "{step}");
        }
    }
}

#[test]
fn a_table_hardly_larger_than_the_object_is_still_found_level() {
    // The top of the object is half as large as what is left to see of the table, so a
    // tilted plane through both of them holds a lot of surface.
    let cams = cameras([0.; 3], 3.5, &[(25., 10), (45., 9), (70., 5), (89., 1)]);
    for (thickness, half) in [(0.1, 0.6), (0.1, 0.7), (0.2, 0.6), (0.5, 0.6)] {
        let object = |p: V3| cuboid(p, [0., 0., thickness / 2.], [0.4, 0.3, thickness / 2.]);
        let scene = |p: V3| object(p).min(table(p, half));
        for noise in [0.0005, 0.002] {
            let input = scan_on_table(&scene, &cams, noise, &off_table(half));
            let fit = measure(
                &close(&input, &cams, &estimated(96)),
                &object,
                0.48 * thickness,
            );
            println!("{thickness} {half} {noise} {fit:?}");
            assert!(fit.volume.abs() < 0.03, "{fit:?}");
        }
    }
}

#[test]
fn noise_of_the_table_neither_stretches_the_grid_nor_sticks_to_the_object() {
    let object = |p: V3| cuboid(p, [0., 0., 0.25], [0.4, 0.3, 0.25]);
    let scene = |p: V3| object(p).min(table(p, 1.));
    // Close enough that a pixel, 0.014, is about two grid steps.
    let mut cams = cameras([0., 0., 0.2], 3., &[(25., 8), (45., 7), (70., 4), (89., 1)]);
    cams.iter_mut().for_each(|c| c.focal = 208.);
    for noise in [0.001, 0.002, 0.004, 0.008] {
        let input = scan_on_table(&scene, &cams, noise, &off_table(1.));
        let bounded = ClosedOptions {
            bounds: Some([[-0.55, -0.45, -0.1], [0.55, 0.45, 1.]]),
            ..on_plane(128, 0.)
        };
        for options in [on_plane(128, 0.), estimated(128), bounded] {
            let closed = close(&input, &cams, &options);
            let fit = measure(&closed, &object, 0.24);
            println!("{noise} {fit:?}");
            // The object is 0.8 wide, and 118 cells lie between the margins. A triangle
            // at the foot may reach a few pixels of a flat view outwards. A grid
            // around the table would be two and a half times as coarse.
            let step = closed.report.spacing * 118.;
            assert!((0.79..1.).contains(&step), "{noise} {step}");
            assert!(fit.volume.abs() < 0.01, "{fit:?}");
            assert!(fit.mean < 0.25 && fit.p99 < 1., "{noise} {fit:?}");
            assert_eq!(skirt(&closed, [0.4, 0.3], 3.), 0);
        }
    }
}

#[test]
fn a_plane_given_beside_the_table_still_drops_it() {
    let object = |p: V3| cuboid(p, [0., 0., 0.05], [0.4, 0.3, 0.05]);
    let scene = |p: V3| object(p).min(table(p, 1.5));
    let cams = cameras([0.; 3], 4., &[(25., 9), (45., 9), (70., 6), (89., 1)]);
    let input = scan_on_table(&scene, &cams, 0.001, &off_table(1.5));
    for offset in [-0.02, -0.005, -0.002, 0.002, 0.005, 0.02] {
        let closed = close(&input, &cams, &on_plane(96, offset));
        let volume = closed.report.signed_volume / (0.48 * (0.1 - offset));
        println!("{offset} {volume}");
        assert!((volume - 1.).abs() < 0.05, "{offset} {volume}");
        assert!(closed.report.spacing < 0.011, "{:?}", closed.report);
    }
}

#[test]
fn an_object_lower_than_the_noise_is_refused() {
    let cams = from_above([0.; 3], 3.);
    let input = scan(&|p| table(p, 1.), &cams, 0.004, &off_table(1.));
    let error = failure(&input, &cams, &on_plane(64, 0.));
    assert!(
        error.contains("base plane") || error.contains("bound any body"),
        "{error}"
    );
}

fn speck(surface: &mut Surface, at: V3) {
    let i = surface.positions.len() as u32;
    for corner in [[0.; 3], [0.01, 0., 0.], [0., 0.01, 0.]] {
        surface.positions.push(add(at, corner));
        surface.colors.push([0; 3]);
    }
    surface.triangles.push([i, i + 1, i + 2]);
}

#[test]
fn loose_specks_do_not_take_the_cells_of_the_object() {
    let shape = |p: V3| ball(p, [0.; 3], 1.);
    let cams = all_around([0.; 3], 4.);
    let input = scan(&shape, &cams, 0.004, &nothing);
    let clean = close(&input, &cams, &cells(64));
    assert_eq!(clean.report.strays_ignored, 0);
    for distance in [1.5, 5., 50., 1e3, 1e6] {
        let mut dirty = input.clone();
        speck(&mut dirty, [distance, 0.1, 0.]);
        let closed = close(&dirty, &cams, &cells(64));
        assert_eq!(closed.report.strays_ignored, 1);
        assert_eq!(closed.report.triangles_ignored, 1);
        assert_eq!(closed.surface.positions, clean.surface.positions);
    }
    let mut cloud = input.clone();
    let mut state = 1u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f64 / (1 << 23) as f64 - 1.
    };
    for _ in 0..3000 {
        let at = std::array::from_fn(|_| 2. * next());
        speck(&mut cloud, at);
    }
    let closed = close(&cloud, &cams, &cells(64));
    assert!(closed.report.strays_ignored > 1500);
    assert!((closed.report.spacing / clean.report.spacing - 1.).abs() < 0.02);
    assert!((closed.report.signed_volume / clean.report.signed_volume - 1.).abs() < 0.01);
    // A caller who wants every piece gets it, with the coarse grid that goes with it.
    let mut dirty = input.clone();
    speck(&mut dirty, [5., 0.1, 0.]);
    let all = ClosedOptions {
        min_body_share: 0.,
        ..cells(64)
    };
    let closed = close(&dirty, &cams, &all);
    assert_eq!(closed.report.strays_ignored, 0);
    assert!(closed.report.spacing > 2. * clean.report.spacing);
}

/// A cube photographed from the front only, with a wall behind it. A bare square in
/// the middle of the front did not match.
#[test]
fn a_bare_patch_on_the_front_does_not_hollow_the_object_out() {
    let object = |p: V3| cuboid(p, [0., 0., 0.5], [0.5; 3]);
    let scene = |p: V3| {
        object(p)
            .min(cuboid(p, [0., 0.5, -0.1], [1.3, 1.5, 0.1]))
            .min(cuboid(p, [0., 2.1, 1.], [1.3, 0.1, 1.2]))
    };
    let mut cams = Vec::new();
    for z in [0.3, 0.9, 1.6] {
        for i in 0..8 {
            let a = (i as f64 / 7. - 0.5) * 1.6;
            cams.push(look([3.5 * a.sin(), -3.5 * a.cos(), z], [0., 0., 0.5]));
        }
    }
    let (input, views) = scan_with_views(&scene, &cams, 0.001, &|p| {
        p[2] < -0.001 || (p[1] < -0.499 && p[0].abs() < 0.27 && (p[2] - 0.5).abs() < 0.27)
    });
    let options = ClosedOptions {
        bounds: Some([[-0.7, -0.7, -0.1], [0.7, 0.7, 1.2]]),
        ..on_plane(80, 0.)
    };
    // The back was never photographed either, so some volume is lost in any case.
    let known = close_with_views(&input, &cams, &views, &options);
    assert!((0.8..1.02).contains(&known.report.signed_volume));
    assert!(known.report.carved_share < 0.15, "{:?}", known.report);
    assert_eq!(known.report.cameras_used, cams.len());
    // Without the depths the cameras seem to look through the patch. The report has to
    // say how much hangs on that, and the option that ignores them has to help.
    let guessed = close(&input, &cams, &options);
    assert!(guessed.report.signed_volume < 0.5);
    assert!(guessed.report.carved_share > 0.5, "{:?}", guessed.report);
    let blind = ClosedOptions {
        min_empty_views: 0,
        ..options
    };
    let blind = close(&input, &cams, &blind);
    assert!((0.8..1.02).contains(&blind.report.signed_volume));
    assert_eq!(blind.report.carved_share, 0.);
}

#[test]
fn measured_depths_keep_a_box_without_two_opposite_sides_and_open_a_cup() {
    let object = |p: V3| cuboid(p, [0., 0., 0.5], [0.8, 0.6, 0.5]);
    let scene = |p: V3| object(p).min(p[2]);
    let cams = from_above([0., 0., 0.4], 3.5);
    let (input, views) =
        scan_with_views(&scene, &cams, 0.004, &|p| p[0].abs() > 0.79 && p[2] > 0.01);
    let guessed = close(&input, &cams, &on_plane(96, 0.));
    assert!(guessed.report.carved_share > 0.5);
    let known = close_with_views(&input, &cams, &views, &on_plane(96, 0.));
    let fit = measure(&known, &object, 1.92);
    assert!(fit.volume.abs() < 0.06 && fit.mean < 0.1, "{fit:?}");
    // The floor of a cup was measured through its opening, which is a proof.
    let cup = |p: V3| cylinder(p, 0.6, 0., 1.).max(-cylinder(p, 0.48, 0.15, 2.));
    let scene = |p: V3| cup(p).min(p[2]);
    let (input, views) = scan_with_views(&scene, &cams, 0.004, &|p| {
        p[2] > 0.16 && p[2] < 0.99 && p[0].hypot(p[1]) < 0.5
    });
    let known = close_with_views(&input, &cams, &views, &on_plane(112, 0.));
    let volume = known.report.signed_volume / (PI * (0.36 - 0.48 * 0.48 * 0.85));
    assert!((0.95..1.2).contains(&volume), "{volume}");
}

#[test]
fn a_patch_seen_from_behind_is_accepted_and_a_reversed_surface_is_not() {
    let shape = |p: V3| ball(p, [0.; 3], 1.);
    let cams = all_around([0.; 3], 4.);
    let none: &[ViewDepth] = &[];
    for cut in [0.95, 0.9, 0.8, 0.5, 0., -0.5] {
        let (input, views) = scan_with_views(&shape, &cams, 0.006, &|p| p[0] < cut);
        for views in [none, &views] {
            let closed = close_with_views(&input, &cams, views, &cells(48));
            assert!(closed.report.cameras_used > 0);
        }
    }
    for cut in [0.95, 0.8, 0.5] {
        let (mut input, views) = scan_with_views(&shape, &cams, 0.006, &|p| p[0] > cut);
        input.triangles.iter_mut().for_each(|t| t.swap(0, 1));
        for views in [none, &views] {
            let error =
                close_surface_with_views(&input, &sparse(&cams), views, &cells(48), |_, _, _| true)
                    .unwrap_err();
            assert!(error.message.contains("face away"), "{cut} {error}");
        }
    }
    // Only the top matched, and most cameras look from below.
    let plate = |p: V3| cuboid(p, [0.; 3], [1., 1., 0.1]);
    let cams = cameras([0.; 3], 4., &[(50., 3), (-50., 20)]);
    let input = scan(&plate, &cams, 0.003, &|p| p[2] < 0.099);
    close(&input, &cams, &cells(48));
}

#[test]
fn a_room_from_inside_is_refused_and_one_wrong_camera_is_counted() {
    let room = |p: V3| -cuboid(p, [0.; 3], [2., 1.5, 1.]);
    let mut cams = Vec::new();
    for elevation in [-60f64, -20., 20., 60.] {
        for i in 0..8 {
            let (e, a) = (elevation.to_radians(), TAU * i as f64 / 8.);
            let mut camera = look(
                [0.1, 0.05, 0.],
                [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()],
            );
            camera.focal = 60.;
            cams.push(camera);
        }
    }
    let input = scan(&room, &cams, 0.003, &nothing);
    for views in [0, 2] {
        let options = ClosedOptions {
            min_empty_views: views,
            ..cells(64)
        };
        let error = failure(&input, &cams, &options);
        assert!(error.contains("photographed from inside"), "{error}");
    }
    let mut cams = all_around([0.; 3], 4.);
    let input = scan(&|p| ball(p, [0.; 3], 1.), &cams, 0.006, &nothing);
    assert_eq!(close(&input, &cams, &cells(48)).report.cameras_inside, 0);
    cams.push(look([0.1, 0., 0.], [1., 0., 0.]));
    assert_eq!(close(&input, &cams, &cells(48)).report.cameras_inside, 1);
}

#[test]
fn cancel_works_with_a_base_and_wrong_views_are_named() {
    let scene = |p: V3| cuboid(p, [0., 0., 0.25], [0.4, 0.3, 0.25]).min(table(p, 1.));
    let cams = from_above([0., 0., 0.2], 3.);
    let (input, views) = scan_with_views(&scene, &cams, 0.002, &off_table(1.));
    let sparse = sparse(&cams);
    let run = |progress: &mut dyn FnMut(&str) -> bool| {
        close_surface_with_views(&input, &sparse, &views, &estimated(32), |stage, _, _| {
            progress(stage)
        })
    };
    let mut stages: Vec<String> = Vec::new();
    run(&mut |stage| {
        if !stages.iter().any(|s| s == stage) {
            stages.push(stage.to_string());
        }
        true
    })
    .unwrap();
    for stage in ["close-base", "close-object", "close-strays"] {
        assert!(stages.iter().any(|s| s == stage), "{stages:?}");
    }
    for stop in &stages {
        let mut stopped = false;
        let error = run(&mut |stage| {
            assert!(!stopped, "work went on after the cancel");
            stopped = stage == stop;
            !stopped
        })
        .unwrap_err();
        assert_eq!(error.message, "Cancelled");
    }
    let wrong: [fn(&mut ViewDepth); 5] = [
        |v| v.image = 1000,
        |v| v.step = 0.,
        |v| v.width += 1,
        |v| v.depth[7] = f32::NAN,
        |v| v.width = usize::MAX,
    ];
    for spoil in wrong {
        let mut views = views.clone();
        spoil(&mut views[0]);
        let error = close_surface_with_views(&input, &sparse, &views, &cells(32), |_, _, _| true)
            .unwrap_err();
        assert_eq!(error.message, "Invalid view depths for closing");
    }
}

#[test]
fn the_dense_stage_hands_over_what_each_view_measured() {
    let scene = fixture::Scene {
        angle: 30.,
        thin: false,
    };
    let (images, sparse, _) = fixture::fixture(scene);
    let options = DenseOptions {
        max_side: fixture::SIDE,
        ..DenseOptions::accurate()
    };
    let dense = densify_with_options(&images, &sparse, &options, |_, _, _| true).unwrap();
    assert_eq!(dense.views.len(), dense.diagnostics.view_reports.len());
    for (view, report) in dense.views.iter().zip(&dense.diagnostics.view_reports) {
        assert_eq!(view.image, report.image);
        let measured = view.depth.iter().filter(|&&d| d > 0.).count();
        assert_eq!(measured, report.consistent_samples);
        // Lifted back into space the depths lie on the scene.
        let camera = sparse.cameras[view.image].as_ref().unwrap();
        let sum: f64 = (0..view.depth.len())
            .filter(|&i| view.depth[i] > 0.)
            .map(|i| {
                let pixel = [i % view.width, i / view.width].map(|v| v as f64 * view.step);
                let p = scale(camera.ray(pixel), view.depth[i] as f64);
                scene.distance(mv(tr(camera.rotation), sub(p, camera.translation)))
            })
            .sum();
        assert!(sum / (measured as f64) < 0.03, "{}", sum / measured as f64);
    }
    let closed = close_surface_with_views(
        &dense.surface,
        &sparse,
        &dense.views,
        &cells(96),
        |_, _, _| true,
    )
    .unwrap();
    println!("{:?}", closed.report);
    assert_closed(&closed);
    assert_eq!(closed.report.cameras_used, 4);
    assert!((0.45..0.65).contains(&closed.report.filled_share));
}
