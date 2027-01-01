//! Closing of open surfaces against shapes with a known answer.
//! The input is made the way the dense stage makes it: every camera contributes a
//! patch of its own depth picture, patches overlap without sharing vertices, carry
//! noise, and end where the view gets too flat or the depth jumps.
use math_core::*;
use photogrammetry_core::{
    Image, Point, Reconstruction,
    camera::Camera,
    dense::{
        DenseOptions, Surface, ViewDepth,
        closed::{BasePlane, BaseSupport, ClosedOptions, ClosedSurface, Origin, close_surface},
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
use scans::*;

const BALL: f64 = 4. / 3. * PI;
fn holed_ball() -> (Surface, Vec<Camera>) {
    let cams = all_around([0.; 3], 4.);
    let shape = |p: V3| ball(p, [0.; 3], 1.);
    // A cap with a half angle of 35 degrees was never matched: 9 percent of the ball.
    let input = scan(&shape, &cams, 0.006, &|p| p[0] > 35f64.to_radians().cos());
    (input, cams)
}

#[test]
fn ball_with_a_hole() {
    let (input, cams) = holed_ball();
    let closed = close(&input, &cams, &cells(96));
    let fit = measure(&closed, &|p| ball(p, [0.; 3], 1.), BALL);
    // The lid is flat: it is smaller than the 9 percent cap, and the cap cut off by it
    // holds 2.3 percent of the volume.
    assert_fit(&fit, 0.07..0.09, -0.03..-0.015);
    assert_eq!(euler(&closed.surface), 2);
    assert_eq!(closed.report.cameras_used, cams.len());
    assert!(closed.report.empty_inside_share < 1e-3);
    // Nothing in the middle of the hole may claim to be observed, and nothing far from
    // the hole may be reported as filled.
    let step = closed.report.spacing;
    for (p, origin) in closed.surface.positions.iter().zip(&closed.vertex_origin) {
        let to_rim = p[0] - 35f64.to_radians().cos();
        match origin {
            Origin::Observed => assert!(to_rim < 2. * step, "{p:?}"),
            Origin::Filled => assert!(to_rim > -2. * step, "{p:?}"),
        }
    }
    // The reported distance to the input agrees with an exact measurement.
    let (mean, p95) = input_distance(&input, &closed);
    let r = &closed.report;
    println!("exact {mean} {p95}");
    assert!(mean < 0.2 * step && p95 < 0.5 * step);
    assert!((r.input_distance_mean / mean - 1.).abs() < 0.2);
    assert!((r.input_distance_p95 / p95 - 1.).abs() < 0.2);
    // Colours follow the input where there is one and continue into the lid.
    for (p, c) in closed.surface.positions.iter().zip(&closed.surface.colors) {
        let wanted = paint(*p);
        let limit = if p[0] > 0.75 { 60 } else { 8 };
        assert!(
            (0..3).all(|k| wanted[k].abs_diff(c[k]) < limit),
            "{p:?} {c:?}"
        );
    }
}

#[test]
fn box_with_sharp_edges() {
    let shape = |p: V3| cuboid(p, [0.; 3], [1., 0.7, 0.5]);
    let cams = all_around([0.; 3], 4.);
    let input = scan(&shape, &cams, 0.006, &|p| {
        p[2] > 0.4 && p[0].abs() < 0.4 && p[1].abs() < 0.3
    });
    let closed = close(&input, &cams, &cells(96));
    // The hole is 0.48 of 12.4 square units.
    assert_fit(&measure(&closed, &shape, 2.8), 0.03..0.045, -0.01..0.01);
    assert_eq!(euler(&closed.surface), 2);
}

#[test]
fn torus_keeps_its_hole() {
    let shape = |p: V3| ring(p, 1., 0.35);
    let cams = all_around([0.; 3], 4.5);
    let input = scan(&shape, &cams, 0.006, &|p| p[0] > 1.1 && p[1].abs() < 0.3);
    let closed = close(&input, &cams, &cells(96));
    let fit = measure(&closed, &shape, 2. * PI * PI * 0.35 * 0.35);
    assert_fit(&fit, 0.02..0.05, -0.015..0.01);
    assert_eq!(euler(&closed.surface), 0);
}

#[test]
fn a_bent_plate_three_steps_thick() {
    let t = 0.035;
    let shape = |p: V3| {
        cuboid(p, [0., 0., 0.], [1., 0.6, t]).min(cuboid(p, [1. - t, 0., 0.4], [t, 0.6, 0.4]))
    };
    let cams = all_around([0., 0., 0.3], 4.);
    let input = scan(&shape, &cams, 0.003, &nothing);
    let closed = close(&input, &cams, &cells(96));
    assert!((2. * t / closed.report.spacing - 3.).abs() < 0.1);
    let volume = 2. * 1.2 * 2. * t + 2. * t * 1.2 * (0.8 - t);
    assert_fit(&measure(&closed, &shape, volume), 0. ..0.01, -0.03..0.03);
    assert_eq!(euler(&closed.surface), 2);
}

#[test]
fn two_bodies_stay_apart() {
    let shape = |p: V3| ball(p, [-0.8, 0., 0.], 0.7).min(cuboid(p, [0.5, 0., 0.], [0.4; 3]));
    let cams = all_around([0.; 3], 4.5);
    let input = scan(&shape, &cams, 0.005, &|p| p[2] > 0.55 && p[0] < -0.6);
    let closed = close(&input, &cams, &cells(112));
    let fit = measure(&closed, &shape, BALL * 0.343 + 0.512);
    assert_fit(&fit, 0.03..0.06, -0.02..0.01);
    assert_eq!(euler(&closed.surface), 4);
    let volumes = &closed.report.body_volumes;
    assert_eq!(volumes.len(), 2);
    assert!((volumes[1] / 0.512 - 1.).abs() < 0.01);
    // The smaller one can be dropped, by size or by number, and is accounted for.
    for options in [
        ClosedOptions {
            min_body_share: 0.5,
            ..cells(112)
        },
        ClosedOptions {
            max_bodies: 1,
            ..cells(112)
        },
    ] {
        let one = close(&input, &cams, &options);
        assert_eq!(one.report.body_volumes, volumes[..1]);
        assert_eq!(one.report.bodies_dropped, closed.report.bodies_dropped + 1);
        assert!((one.report.dropped_volume - volumes[1]).abs() < 1e-3);
    }
    // Or cut away before the grid is laid, which then is finer.
    let options = ClosedOptions {
        bounds: Some([[0., -1., -1.], [2., 1., 1.]]),
        ..cells(64)
    };
    let one = close(&input, &cams, &options);
    assert_eq!(one.report.body_volumes.len(), 1);
    assert!((one.report.signed_volume / 0.512 - 1.).abs() < 0.01);
    assert!(one.report.triangles_ignored > 1000);
}

fn cup(p: V3) -> f64 {
    cylinder(p, 0.6, 0., 1.).max(-cylinder(p, 0.48, 0.15, 2.))
}
const CUP: f64 = PI * (0.36 - 0.48 * 0.48 * 0.85);

#[test]
fn a_cup_on_a_table_stays_open() {
    let scene = |p: V3| cup(p).min(p[2]);
    let cams = from_above([0., 0., 0.4], 3.5);
    let input = scan(&scene, &cams, 0.004, &nothing);
    let given = close(&input, &cams, &on_plane(112, 0.));
    let found = close(
        &input,
        &cams,
        &ClosedOptions {
            base: BaseSupport::Estimate,
            ..cells(112)
        },
    );
    for closed in [&given, &found] {
        // The underside is pi 0.36 of 8.5 square units.
        assert_fit(&measure(closed, &cup, CUP), 0.11..0.15, -0.01..0.01);
        assert_eq!(euler(&closed.surface), 2);
        // The table is gone and the underside is exactly flat.
        let base = closed.report.base.unwrap();
        assert!(norm(sub(base.normal, [0., 0., 1.])) < 1e-3 && base.offset.abs() < 1e-3);
        let lowest = closed
            .surface
            .positions
            .iter()
            .map(|&p| base.height(p))
            .fold(f64::INFINITY, f64::min);
        assert!(lowest.abs() < 1e-3 * closed.report.spacing, "{lowest}");
        assert!(
            closed
                .surface
                .positions
                .iter()
                .all(|p| p[0].hypot(p[1]) < 0.6 + closed.report.spacing)
        );
    }
}

#[test]
fn seen_empty_space_is_not_filled() {
    // The cavity wall failed to match; only its floor did. The smallest skin would put
    // a lid on the cup, but the cameras saw the floor through that lid.
    let scene = |p: V3| cup(p).min(p[2]);
    let cams = from_above([0., 0., 0.4], 3.5);
    let input = scan(&scene, &cams, 0.004, &|p| {
        p[2] > 0.16 && p[2] < 0.99 && p[0].hypot(p[1]) < 0.5
    });
    let closed = close(&input, &cams, &on_plane(112, 0.));
    let volume = closed.report.signed_volume / CUP;
    assert!((0.95..1.2).contains(&volume), "{volume}");
    assert!(closed.report.filled_share > 0.35);
    assert!(closed.report.empty_inside_share < 0.01);
    let blind = ClosedOptions {
        min_empty_views: 0,
        ..on_plane(112, 0.)
    };
    let lidded = close(&input, &cams, &blind);
    assert!(lidded.report.signed_volume > 2. * CUP);
    assert_eq!(lidded.report.cameras_used, 0);
}

#[test]
fn a_box_seen_only_from_above() {
    let shape = |p: V3| cuboid(p, [0., 0., 0.5], [0.8, 0.6, 0.5]);
    let cams = from_above([0., 0., 0.5], 3.5);
    let input = scan(&shape, &cams, 0.004, &nothing);
    // The underside is 1.92 of 9.44 square units. Without a plane it bulges a little.
    let open = close(&input, &cams, &cells(96));
    assert_fit(&measure(&open, &shape, 1.92), 0.18..0.22, 0. ..0.04);
    let options = ClosedOptions {
        base: BaseSupport::Estimate,
        ..cells(96)
    };
    // No table in view and no shared rim between the patches: that has to be said.
    let error = close_surface(&input, &sparse(&cams), &options, |_, _, _| true).unwrap_err();
    assert!(error.message.contains("No base plane"), "{error}");
    let flat = close(&input, &cams, &on_plane(96, 0.));
    assert_fit(&measure(&flat, &shape, 1.92), 0.18..0.22, -0.01..0.01);
}

#[test]
fn a_box_with_unmatched_sides() {
    let shape = |p: V3| cuboid(p, [0., 0., 0.5], [0.8, 0.6, 0.5]);
    let scene = |p: V3| shape(p).min(p[2]);
    let cams = from_above([0., 0., 0.4], 3.5);
    let one = scan(&scene, &cams, 0.004, &|p| p[0] > 0.79 && p[2] > 0.01);
    let closed = close(&one, &cams, &on_plane(96, 0.));
    assert_fit(&measure(&closed, &shape, 1.92), 0.28..0.36, -0.03..0.02);
    // With two opposite sides missing the cameras seem to see the table right through
    // the box. The option that ignores them is the way out.
    let two = scan(&scene, &cams, 0.004, &|p| p[0].abs() > 0.79 && p[2] > 0.01);
    let blind = ClosedOptions {
        min_empty_views: 0,
        ..on_plane(96, 0.)
    };
    let closed = close(&two, &cams, &blind);
    let fit = measure(&closed, &shape, 1.92);
    println!("{fit:?}");
    assert!(fit.volume.abs() < 0.06 && fit.mean < 0.1, "{fit:?}");
}

/// One shared mesh instead of patches: the top and wall of a tilted can.
#[test]
fn the_open_rim_gives_the_base_plane() {
    let tilt = rotation([0.4, -0.3, 0.]);
    let mut input = Surface::default();
    let (around, up) = (90, 30);
    for k in 0..=up + 12 {
        for i in 0..around {
            let a = TAU * i as f64 / around as f64;
            let (r, z) = if k <= up {
                (0.5, k as f64 / up as f64)
            } else {
                (0.5 * (1. - (k - up) as f64 / 12.), 1.)
            };
            input
                .positions
                .push(add(mv(tilt, [r * a.cos(), r * a.sin(), z]), [3., 4., 5.]));
            input.colors.push([90; 3]);
            if k > 0 {
                let id = |k: usize, i: usize| (k * around + i % around) as u32;
                input
                    .triangles
                    .push([id(k - 1, i), id(k - 1, i + 1), id(k, i)]);
                input
                    .triangles
                    .push([id(k, i), id(k - 1, i + 1), id(k, i + 1)]);
            }
        }
    }
    let up = mv(tilt, [0., 0., 1.]);
    let cams: Vec<Camera> = from_above([0., 0., 0.5], 4.)
        .iter()
        .map(|c| {
            let target = add(mv(tilt, [0., 0., 0.5]), [3., 4., 5.]);
            look(add(mv(tilt, c.center()), [3., 4., 5.]), target)
        })
        .collect();
    let options = ClosedOptions {
        base: BaseSupport::Estimate,
        ..cells(80)
    };
    let closed = close(&input, &cams, &options);
    let base = closed.report.base.unwrap();
    assert!(norm(sub(base.normal, up)) < 1e-3);
    assert!(base.height([3., 4., 5.]).abs() < 1e-2);
    let volume = closed.report.signed_volume / (PI * 0.25);
    assert!((volume - 1.).abs() < 0.02, "{volume}");
}

fn moved(input: &Surface, cams: &[Camera], size: f64, offset: V3) -> (Surface, Vec<Camera>) {
    let mut surface = input.clone();
    for p in &mut surface.positions {
        *p = add(scale(*p, size), offset);
    }
    let cams = cams
        .iter()
        .map(|c| {
            let mut c = c.clone();
            c.translation = sub(scale(c.translation, size), mv(c.rotation, offset));
            c
        })
        .collect();
    (surface, cams)
}

#[test]
fn unit_and_place_do_not_matter() {
    let (input, cams) = holed_ball();
    let base = close(&input, &cams, &cells(64));
    for (size, offset) in [
        (1e-3, [0.; 3]),
        (1e3, [0.; 3]),
        (1e-3, [5., -70., 300.]),
        (1., [4e5, -6e6, 2e6]),
    ] {
        let (surface, cameras) = moved(&input, &cams, size, offset);
        let other = close(&surface, &cameras, &cells(64));
        let (a, b) = (&base.report, &other.report);
        assert!((b.spacing / size / a.spacing - 1.).abs() < 1e-6);
        assert!((b.signed_volume / size.powi(3) / a.signed_volume - 1.).abs() < 1e-4);
        assert!((b.filled_share - a.filled_share).abs() < 2e-3);
        assert_eq!(a.body_volumes.len(), b.body_volumes.len());
        // Rounding may move a vertex a hair, never the surface.
        let worst = other
            .surface
            .positions
            .iter()
            .map(|&p| norm(scale(sub(p, offset), 1. / size)))
            .filter(|r| *r > 1. + 0.3 * a.spacing)
            .count();
        assert_eq!(worst, 0);
    }
}

#[test]
fn repeated_runs_agree_to_the_last_bit() {
    let (input, cams) = holed_ball();
    let bits = |c: &ClosedSurface| -> Vec<[u64; 3]> {
        c.surface
            .positions
            .iter()
            .map(|p| p.map(f64::to_bits))
            .collect()
    };
    let a = close(&input, &cams, &cells(64));
    let b = close(&input, &cams, &cells(64));
    assert_eq!(bits(&a), bits(&b));
    assert_eq!(a.surface.triangles, b.surface.triangles);
    assert_eq!(a.surface.colors, b.surface.colors);
    assert_eq!(a.vertex_origin, b.vertex_origin);
}

#[test]
fn cancel_works_in_every_stage() {
    let (input, cams) = holed_ball();
    let sparse = sparse(&cams);
    let mut stages: Vec<String> = Vec::new();
    close_surface(&input, &sparse, &cells(48), |stage, done, total| {
        assert!(done <= total);
        if !stages.iter().any(|s| s == stage) {
            stages.push(stage.to_string());
        }
        true
    })
    .unwrap();
    assert!(stages.len() >= 7, "{stages:?}");
    for stop in &stages {
        let mut stopped = false;
        let error = close_surface(&input, &sparse, &cells(48), |stage, _, _| {
            assert!(!stopped, "work went on after the cancel");
            stopped = stage == stop;
            !stopped
        })
        .unwrap_err();
        assert_eq!(error.message, "Cancelled");
    }
}

#[test]
fn wrong_input_and_limits_are_named() {
    let (input, cams) = holed_ball();
    let sparse = sparse(&cams);
    let fail = |surface: &Surface, options: &ClosedOptions| {
        close_surface(surface, &sparse, options, |_, _, _| true)
            .unwrap_err()
            .message
    };
    for n in [0, 23, 161, usize::MAX] {
        assert!(fail(&input, &cells(n)).contains("24 to 160"));
    }
    for options in [
        ClosedOptions {
            min_empty_views: 5,
            ..cells(48)
        },
        ClosedOptions {
            min_body_share: f64::NAN,
            ..cells(48)
        },
        ClosedOptions {
            max_bodies: 0,
            ..cells(48)
        },
        ClosedOptions {
            bounds: Some([[0.; 3], [0., 1., 1.]]),
            ..cells(48)
        },
    ] {
        assert_eq!(fail(&input, &options), "Invalid closing options");
    }
    let plane = ClosedOptions {
        base: BaseSupport::Plane(BasePlane {
            normal: [0.; 3],
            offset: 0.,
        }),
        ..cells(48)
    };
    assert_eq!(fail(&input, &plane), "Invalid base plane");
    assert!(fail(&input, &on_plane(48, 9.)).contains("No surface is left"));
    assert!(fail(&Surface::default(), &cells(48)).contains("with triangles"));
    let mut broken = input.clone();
    broken.positions[0][1] = f64::NAN;
    assert_eq!(fail(&broken, &cells(48)), "Invalid surface for closing");
    broken.positions[0][1] = 1e300;
    assert_eq!(fail(&broken, &cells(48)), "Invalid surface for closing");
    let mut broken = input.clone();
    broken.triangles.push([0, 1, u32::MAX]);
    assert_eq!(fail(&broken, &cells(48)), "Invalid surface for closing");
    let crowded = Surface {
        triangles: vec![[0, 1, 2]; 1_000_001],
        ..input.clone()
    };
    assert!(fail(&crowded, &cells(48)).contains("budget exceeded"));
    // One sheet folded over itself many times needs more samples than allowed.
    let mut folded = Surface {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        colors: vec![[0; 3]; 4],
        triangles: vec![[0, 1, 2]; 60_000],
    };
    folded.triangles.push([0, 1, 3]);
    assert!(fail(&folded, &cells(160)).contains("view budget exceeded"));
    let blind = ClosedOptions {
        min_empty_views: 0,
        ..cells(160)
    };
    assert!(fail(&folded, &blind).contains("sample budget exceeded"));
    let mut reversed = input.clone();
    reversed.triangles.iter_mut().for_each(|t| t.swap(0, 1));
    assert!(fail(&reversed, &cells(48)).contains("face away"));
}

#[test]
fn from_photos_to_a_closed_body() {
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
    let closed = close_surface(&dense.surface, &sparse, &cells(96), |_, _, _| true).unwrap();
    println!("{} {:?}", dense.surface.triangles.len(), closed.report);
    assert_closed(&closed);
    // Four cameras on one side of a wall show its front only. The front must stay where
    // the dense stage put it; the back is made up and has to say so.
    let r = &closed.report;
    assert!((0.45..0.65).contains(&r.filled_share), "{r:?}");
    assert_eq!(r.cameras_used, 4);
    let mean = |points: Vec<V3>| {
        points.iter().map(|&p| scene.distance(p)).sum::<f64>() / points.len() as f64
    };
    let before = mean(dense.surface.positions.clone());
    let after = mean(
        closed
            .surface
            .positions
            .iter()
            .zip(&closed.vertex_origin)
            .filter(|(_, o)| **o == Origin::Observed)
            .map(|(&p, _)| p)
            .collect(),
    );
    println!("distance to the truth {before} dense, {after} closed");
    assert!(after < before * 1.2, "{after} {before}");
    let (exact, _) = input_distance(&dense.surface, &closed);
    assert!(exact < 0.2 * r.spacing, "{exact}");
    // No made up matter in front of the wall, as seen from the cameras.
    let front = closed
        .surface
        .positions
        .iter()
        .filter(|p| p[0] * 0.5 + p[2] * 0.75f64.sqrt() < 4. * 0.75f64.sqrt() - 0.15)
        .count();
    assert!(front * 100 < closed.surface.positions.len(), "{front}");
}

/// Largest grid, close to a million input triangles in eighty patches.
#[test]
#[ignore = "timing, run by hand with --ignored --nocapture"]
fn largest_grid() {
    let shape = |p: V3| cuboid(p, [0.; 3], [1., 1., 0.9]).max(-ball(p, [0., 0., 1.], 0.5));
    let mut cams = all_around([0.; 3], 5.);
    cams.extend(cameras([0.; 3], 5., &[(0., 20), (30., 20), (-40., 12)]));
    let input = scan(&shape, &cams, 0.004, &|p| p[1] > 0.9 && p[0] > 0.);
    let closed = close(&input, &cams, &cells(160));
    // A ball of 0.5 reaches 0.4 below the top: a cap of that height is cut out.
    let cut = PI * 0.16 * (1.5 - 0.4) / 3.;
    let fit = measure(&closed, &shape, 7.2 - cut);
    println!("{fit:?}");
    assert!(fit.mean < 0.07 && (-0.03..0.01).contains(&fit.volume));
}
