//! Cases in which a comparison could look better or worse than it is: partial
//! scans, stray pieces, untidy meshes, tiny units and layouts that take long.
use math_core::*;
use photogrammetry_core::metrology::*;
#[allow(dead_code)]
#[path = "support/bodies.rs"]
mod bodies;
use bodies::*;

fn block(low: V3, high: V3) -> Body {
    let d = sub(high, low);
    Body::prism(&[[0., 0.], [d[0], 0.], [d[0], d[1]], [0., d[1]]], d[2])
        .refined(3)
        .moved(&pose(1., [0.; 3], low))
}
fn joined(parts: &[Body]) -> Body {
    let mut all = parts[0].clone();
    for part in &parts[1..] {
        let base = all.positions.len() as u32;
        all.positions.extend(&part.positions);
        let moved = part.triangles.iter().map(|t| t.map(|i| i + base));
        all.triangles.extend(moved);
    }
    all
}
fn angle_part() -> Body {
    joined(&[
        block([0.; 3], [60., 40., 5.]),
        block([0., 0., 5.], [5., 40., 45.]),
    ])
}
fn plate_part() -> Body {
    joined(&[
        block([0.; 3], [100., 70., 4.]),
        block([10., 10., 4.], [25., 20., 16.]),
        block([70., 45., 4.], [80., 60., 9.]),
    ])
}
fn step_part() -> Body {
    joined(&[
        block([0.; 3], [60., 40., 15.]),
        block([0., 0., 15.], [25., 25., 40.]),
    ])
}
/// What photos of a part on a table give: everything but the face it stands on.
fn without_bottom(body: &Body) -> Body {
    let mut open = body.clone();
    let p = &body.positions;
    open.triangles
        .retain(|t| t.iter().any(|&i| p[i as usize][2] > 1e-9));
    open
}

#[test]
fn a_scan_without_its_bottom_is_never_called_reliable_without_a_start() {
    let mut noise = Noise(0x0ABC_DEF1_2345_6789);
    let (mut found, mut runs) = (0, 0);
    for (name, part) in [("angle", angle_part()), ("plate", plate_part())] {
        let scan = without_bottom(&part);
        let size = 110.;
        for fit in [FitMode::Similarity, FitMode::Rigid] {
            let unit = if fit == FitMode::Rigid { 1. } else { 37. };
            for _ in 0..5 {
                let turn = scale(direction(noise.vector(1.)), 3.1 * noise.flat());
                let truth = pose(unit, turn, noise.vector(50.));
                let mut body = scan.moved(&truth.inverse());
                for p in &mut body.positions {
                    *p = add(*p, noise.vector(0.001 * size / unit));
                }
                let options = CompareOptions {
                    fit,
                    ..Default::default()
                };
                let result = compare(&body, &part, &options).fit;
                let right = pose_error(&body, &result.transform, &truth) < 0.02 * size;
                assert_ne!(result.status, FitStatus::Reliable, "{name} {result:?}");
                if right {
                    assert_eq!(result.status, FitStatus::Unchecked, "{name} {result:?}");
                    assert!(result.missing_share > 0.15);
                }
                found += usize::from(right);
                runs += 1;

                // A start from a few marks settles the doubt.
                let start = Similarity {
                    rotation: mm(rotation(noise.vector(0.01)), truth.rotation),
                    translation: add(truth.translation, noise.vector(0.5)),
                    ..truth
                };
                let options = CompareOptions {
                    start: Some(start),
                    ..options
                };
                let result = compare(&body, &part, &options).fit;
                assert_eq!(result.status, FitStatus::Reliable, "{name} {result:?}");
                assert!(pose_error(&body, &result.transform, &truth) < 0.02 * size);
            }
        }
    }
    eprintln!("right pose without a start: {found} of {runs}");
    // The shifted starts must find the right pose mostly, not only stay silent.
    assert!(found * 3 >= runs * 2, "{found} of {runs}");
}
fn direction(v: V3) -> V3 {
    scale(v, 1. / norm(v))
}

#[test]
fn stray_vertices_and_triangles_do_not_soften_the_judgement() {
    let cube = Body::cube(50.).refined(3);
    let ball = Body::round(30, |_, _| 40.).moved(&pose(1., [0.; 3], [25.; 3]));
    let options = CompareOptions::default();
    for far in [0., 1e4, 1e6] {
        let mut unused = cube.clone();
        unused.positions.push([far, 0., 0.]);
        let mut stray = unused.clone();
        let n = stray.positions.len() as u32;
        stray.positions.extend([[far, 0.01, 0.], [far, 0., 0.01]]);
        stray.triangles.push([n - 1, n, n + 1]);
        for reference in [&unused, &stray] {
            let fit = compare(&cube, reference, &options).fit;
            assert_eq!(fit.status, FitStatus::Ambiguous, "{far}");
            assert_eq!(fit.other_poses, 23);
            let fit = compare(&ball, reference, &options).fit;
            assert_eq!(fit.status, FitStatus::Poor, "{far}");
        }
    }
}

#[test]
fn floating_debris_does_not_spoil_a_right_fit() {
    let part = step_part();
    let area: f64 = (part.triangles.iter())
        .map(|t| {
            let [a, b, c] = t.map(|i| part.positions[i as usize]);
            0.5 * norm(cross(sub(b, a), sub(c, a)))
        })
        .sum();
    let mut noise = Noise(99);
    for share in [0.005, 0.03, 0.2] {
        let side = (area * share / 30. * 2.).sqrt();
        let mut scan = part.clone();
        for _ in 0..30 {
            let o = add([30., 20., 20.], noise.vector(33.));
            let n = scan.positions.len() as u32;
            (scan.positions).extend([o, add(o, [side, 0., 0.]), add(o, [0., side, 0.])]);
            scan.triangles.push([n, n + 1, n + 2]);
        }
        for start in [None, Some(Similarity::default())] {
            let options = CompareOptions {
                start,
                ..Default::default()
            };
            let result = compare(&scan, &part, &options);
            let fit = &result.fit;
            eprintln!("{share}: {:?} outliers {}", fit.status, fit.outlier_share);
            if share > 0.1 {
                // Too much to be debris; the fit must not pass.
                assert_ne!(fit.status, FitStatus::Reliable);
                continue;
            }
            assert_eq!(fit.status, FitStatus::Reliable, "{share} {fit:?}");
            assert!(pose_error(&part, &fit.transform, &Similarity::default()) < 1e-3);
            // It is not hidden either.
            assert!(fit.outlier_share > 0.5 * share && fit.outlier_share < 1.1 * share);
            assert!(fit.rms > 1. && fit.inlier_rms < 0.1);
            assert!(result.surface_to_reference.distances.maximum > 20.);
        }
    }
}

#[test]
fn the_side_is_right_at_a_sharp_edge_of_an_untidy_mesh() {
    // A wedge with an edge of about 11 degrees along z at the origin.
    let wedge = |kind: usize| {
        let mut positions = vec![
            [0., 0., 0.],
            [10., -1., 0.],
            [10., 1., 0.],
            [0., 0., 20.],
            [10., -1., 20.],
            [10., 1., 20.],
        ];
        let mut triangles = vec![[0, 2, 1], [3, 4, 5], [1, 2, 5], [1, 5, 4]];
        triangles.extend([[0, 3, 5], [0, 5, 2]]);
        if kind == 1 {
            // A vertex on the sharp edge that only one side knows.
            positions.push([0., 0., 10.]);
            triangles.extend([[0, 1, 6], [1, 4, 6], [6, 4, 3]]);
        } else {
            triangles.extend([[0, 1, 4], [0, 4, 3]]);
        }
        if kind == 2 {
            triangles.extend(triangles.clone());
        }
        if kind == 3 {
            // One side only, with its corners in another order.
            triangles.extend([[1, 4, 0], [3, 0, 4]]);
        }
        Body {
            positions,
            triangles,
        }
    };
    let mut noise = Noise(17);
    let mut probes = Body {
        positions: vec![],
        triangles: vec![],
    };
    for i in 0..200 {
        let p = [
            -0.5 - noise.flat(),
            2. * noise.flat() - 1.,
            1. + 18. * noise.flat(),
        ];
        (probes.positions).extend([p, add(p, [1e-3, 0., 0.]), add(p, [0., 1e-3, 0.])]);
        probes.triangles.push([3 * i, 3 * i + 1, 3 * i + 2]);
    }
    let options = CompareOptions {
        fit: FitMode::None,
        samples: 2000,
        ..Default::default()
    };
    for kind in 0..4 {
        for reference in [wedge(kind), wedge(kind).refined(0)] {
            let d = compare(&probes, &reference, &options).surface_to_reference;
            assert!(d.distances.mean > 1.);
            assert!((d.bias - d.distances.mean).abs() < 1e-9, "{kind} {d:?}");
        }
    }
}

#[test]
fn a_layout_without_shortcuts_still_reports_and_stops() {
    // From the centre of a ball all faces are equally far, so every query
    // visits the whole tree.
    let ball = Body::round(120, |_, _| 100.);
    let speck = Body::round(4, |_, _| 0.01);
    let options = CompareOptions {
        fit: FitMode::None,
        samples: 100,
        ..Default::default()
    };
    let run = |limit: usize| {
        let mut calls = 0;
        let result = compare_to_reference(speck.mesh(), ball.mesh(), &options, |stage, _, _| {
            calls += usize::from(stage == "metrology-distance");
            calls < limit
        });
        (calls, result)
    };
    let (calls, result) = run(usize::MAX);
    assert!((result.unwrap().surface_to_reference.distances.mean - 99.99).abs() < 0.1);
    eprintln!("{calls} progress calls");
    // 57120 triangles are visited by each of 145 queries.
    assert!(calls > 50, "{calls}");
    let (calls, result) = run(5);
    assert_eq!(
        (calls, result.unwrap_err().message.as_str()),
        (5, "Cancelled")
    );
}

#[test]
fn a_suspect_is_rarely_named_by_chance() {
    let mut noise = Noise(42);
    for (n, most) in [(4, 0.015), (5, 0.015), (6, 0.005), (12, 0.001)] {
        let mut set = |factor: f64| {
            let mut list: Vec<KnownDistance> = (0..n)
                .map(|_| {
                    let length = 1. + 3. * noise.flat();
                    KnownDistance {
                        from: [0.; 3],
                        to: [length, 0., 0.],
                        distance: 10. * length + 0.05 * noise.normal(),
                        deviation: 1.,
                    }
                })
                .collect();
            list[0].distance *= factor;
            scale_from_distances(&list).unwrap().suspect
        };
        let runs = 10_000;
        let chance = (0..runs).filter(|_| set(1.).is_some()).count() as f64 / runs as f64;
        let hits = (0..1000).filter(|_| set(1.1) == Some(0)).count();
        eprintln!("{n} distances: {chance} by chance, {hits} of 1000 mistakes found");
        assert!(chance < most && hits > 850, "{n}: {chance} {hits}");
    }
}

#[test]
fn the_unit_does_not_matter() {
    let (inner, outer) = (Body::cube(20.).refined(2), Body::cube(22.).refined(2));
    let truth = pose(1., [0.4, 1., -0.3], [5., 6., 7.]);
    let lump = Body::lump();
    for unit in [1e-9, 1e-3, 1., 1e8] {
        let in_unit = pose(unit, [0.; 3], [0.; 3]);
        let options = CompareOptions {
            fit: FitMode::None,
            ..Default::default()
        };
        let shifted = outer.moved(&pose(unit, [0.; 3], [-unit; 3]));
        let result = compare(&shifted, &inner.moved(&in_unit), &options);
        let bias = result.reference_to_surface.bias / unit;
        assert!((bias + 1.).abs() < 1e-6, "{unit}: {bias}");
        let result = compare(
            &lump.moved(&truth),
            &lump.moved(&in_unit),
            &CompareOptions::default(),
        );
        assert_eq!(result.fit.status, FitStatus::Reliable, "{unit}");
        assert!((result.fit.transform.scale / unit - 1.).abs() < 1e-9);
    }
}
