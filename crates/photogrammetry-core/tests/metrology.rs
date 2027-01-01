//! Scale, pose and distances are checked against transforms and offsets that
//! are known beforehand, including the cases in which a fit must not claim success.
use math_core::*;
use photogrammetry_core::metrology::*;
use std::f64::consts::TAU;
#[allow(dead_code)]
#[path = "support/bodies.rs"]
mod bodies;
use bodies::*;

fn known(from: V3, to: V3, distance: f64) -> KnownDistance {
    KnownDistance {
        from,
        to,
        distance,
        deviation: 1.,
    }
}

#[test]
fn scale_comes_from_several_distances_with_an_honest_error() {
    let one = scale_from_distances(&[known([0.; 3], [0., 0.5, 0.], 25.)]).unwrap();
    assert!((one.scale - 50.).abs() < 1e-12 && one.standard_error.is_none());

    // The reported error must match the real scatter over many repetitions.
    let mut noise = Noise(7);
    let (mut real, mut told) = (0., 0.);
    let runs = 400;
    for _ in 0..runs {
        let list: Vec<KnownDistance> = (0..6)
            .map(|i| {
                let to = [0.3 + 0.2 * i as f64, 0.1 * i as f64, 0.4];
                known([0.; 3], to, 80. * norm(to) + 0.2 * noise.normal())
            })
            .collect();
        let estimate = scale_from_distances(&list).unwrap();
        real += (estimate.scale - 80.).powi(2);
        told += estimate.standard_error.unwrap().powi(2);
    }
    let ratio = (told / real).sqrt();
    eprintln!(
        "scale scatter {:.4}, reported {:.4}",
        (real / runs as f64).sqrt(),
        (told / runs as f64).sqrt()
    );
    assert!((0.85..1.15).contains(&ratio), "{ratio}");
}

#[test]
fn a_wrong_distance_is_pointed_out() {
    let mut list: Vec<KnownDistance> = (1..7)
        .map(|i| {
            known(
                [1.; 3],
                [1. + i as f64, 1., 1.],
                10. * i as f64 + 0.01 * (i % 3) as f64,
            )
        })
        .collect();
    assert_eq!(scale_from_distances(&list).unwrap().suspect, None);
    list[2].distance = 33.;
    let estimate = scale_from_distances(&list).unwrap();
    assert_eq!(estimate.suspect, Some(2));
    assert!(estimate.residuals[2] < -2.);
    list[2].deviation = 1000.;
    let estimate = scale_from_distances(&list).unwrap();
    assert!((estimate.scale - 10.).abs() < 0.01);

    for bad in [
        known([0.; 3], [0.; 3], 1.),
        known([0.; 3], [1.; 3], 0.),
        known([0.; 3], [f64::NAN; 3], 1.),
        KnownDistance {
            deviation: 0.,
            ..list[0]
        },
    ] {
        assert!(scale_from_distances(&[list[0], bad]).is_err());
    }
    assert!(scale_from_distances(&[]).is_err());
    assert!(scale_from_distances(&vec![list[0]; MAX_MARKS + 1]).is_err());
}

#[test]
fn marked_points_give_the_pose_in_any_unit() {
    let mut noise = Noise(11);
    for unit in [1e-6, 1., 1e6] {
        let truth = pose(
            37. * unit,
            [0.4, -1.9, 0.7],
            [5. * unit, -80. * unit, 12. * unit],
        );
        let points: Vec<V3> = (0..8).map(|_| noise.vector(0.8)).collect();
        let exact: Vec<V3> = points.iter().map(|&p| truth.apply(p)).collect();
        let fit = fit_points(&points, &exact, true).unwrap();
        assert!(fit.rms_residual < 1e-10 * unit * 37.);
        assert!((fit.transform.scale / truth.scale - 1.).abs() < 1e-12);
        let back = truth.inverse();
        assert!(norm(sub(back.apply(exact[3]), points[3])) < 1e-9);
        let noisy: Vec<V3> = exact
            .iter()
            .map(|&p| add(p, noise.vector(0.05 * unit)))
            .collect();
        let fit = fit_points(&points, &noisy, true).unwrap();
        let error = (fit.transform.scale - truth.scale).abs();
        assert!(error < 4. * fit.scale_error.unwrap());
        assert!(fit.rms_residual < 0.15 * unit);
    }
    let line: Vec<V3> = (0..5).map(|i| [i as f64, 2. * i as f64, 0.]).collect();
    assert!(fit_points(&line, &line, true).is_err());
    assert!(fit_points(&line[..2], &line[..2], true).is_err());
    let flat = [[0., 0., 0.], [3., 0., 0.], [0., 2., 0.]];
    let fit = fit_points(&flat, &flat, false).unwrap();
    assert!(fit.rms_residual < 1e-12 && fit.scale_error.is_none());
}

#[test]
fn a_known_similarity_is_found_again_under_noise() {
    // The reconstruction is small, turned and noisy; the reference is a part
    // in millimetres.
    let mut noise = Noise(3);
    for (name, reference) in [
        ("bracket", Body::bracket().refined(4)),
        ("lump", Body::lump()),
    ] {
        let truth = pose(52., [0.5, 2.2, -0.8], [110., -40., 300.]);
        let clean = reference.moved(&truth.inverse());
        for sigma in [0., 0.15] {
            let mut body = clean.clone();
            // Shared corners move together, separate ones must as well.
            let mut moved = std::collections::BTreeMap::new();
            for p in &mut body.positions {
                let key = p.map(|v| (v * 1e7).round() as i64);
                let d = *moved
                    .entry(key)
                    .or_insert_with(|| noise.vector(sigma / 52.));
                *p = add(*p, d);
            }
            let result = compare(&body, &reference, &CompareOptions::default());
            let error = pose_error(&clean, &result.fit.transform, &truth);
            eprintln!(
                "{name} noise {sigma}: pose error {error:.2e} mm, {:?}",
                result.fit
            );
            eprintln!("   {:?}", result.surface_to_reference);
            assert_eq!(result.fit.status, FitStatus::Reliable);
            let limit = if sigma == 0. { 1e-4 } else { 0.08 };
            assert!(error < limit, "{name}: {error}");
            let d = &result.surface_to_reference;
            assert!(d.rms < 1e-4 + sigma && d.bias.abs() < 1e-4 + 0.3 * sigma);
            assert!(d.distances.mean <= d.rms && d.distances.p95 <= d.distances.maximum);
        }
    }
}

#[test]
fn size_errors_show_as_signed_bias_in_the_reference_unit() {
    let ball = |r: f64| Body::round(60, |_, _| r);
    let (small, large) = (ball(10.), ball(10.2));
    let options = CompareOptions {
        fit: FitMode::None,
        tolerance: 0.1,
        ..Default::default()
    };
    let result = compare(&large, &small, &options);
    assert_eq!(result.fit.status, FitStatus::NotFitted);
    let (to, from) = (&result.surface_to_reference, &result.reference_to_surface);
    for (d, sign) in [(to, 1.), (from, -1.)] {
        assert!((d.bias - sign * 0.2).abs() < 2e-3, "{d:?}");
        assert!((d.rms - 0.2).abs() < 2e-3 && (d.distances.p95 - 0.2).abs() < 3e-3);
        assert!((d.distances.maximum - 0.2).abs() < 3e-3);
        assert_eq!(d.distances.within_tolerance, 0);
    }
    // A given scale is applied as it is.
    let start = Some(pose(10. / 10.2, [0.; 3], [0.; 3]));
    let result = compare(
        &large,
        &small,
        &CompareOptions {
            start,
            ..options.clone()
        },
    );
    assert!(result.surface_to_reference.distances.maximum < 1e-9);
    // A rigid fit must not hide the wrong size.
    let rigid = CompareOptions {
        fit: FitMode::Rigid,
        ..options
    };
    let result = compare(&large, &small, &rigid);
    assert!((result.surface_to_reference.bias - 0.2).abs() < 2e-3);
}

#[test]
fn the_side_is_right_at_sharp_edges_and_distances_match_an_exhaustive_search() {
    let options = CompareOptions {
        fit: FitMode::None,
        samples: 300,
        ..Default::default()
    };
    // A small probe body around each place; its distances are checked one by one.
    let part = Body::bracket();
    let mut noise = Noise(5);
    for _ in 0..40 {
        let at = [
            -40. + 130. * noise.flat(),
            -25. + 85. * noise.flat(),
            -15. + 55. * noise.flat(),
        ];
        let probe = Body::cube(1e-3).moved(&pose(1., [0.; 3], at));
        let result = compare(&probe, &part, &options);
        let brute = part
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| part.positions[i as usize]);
                norm(sub(at, spatial::closest_point_on_triangle_3d(at, a, b, c)))
            })
            .fold(f64::INFINITY, f64::min);
        let d = &result.surface_to_reference;
        assert!(
            (d.distances.mean - brute).abs() < 2e-3,
            "{at:?} {d:?} {brute}"
        );
        let [x, y, z] = at;
        let inside = (0. ..25.).contains(&z)
            && (((-20. ..70.).contains(&x) && (-8. ..0.).contains(&y))
                || ((0. ..70.).contains(&x) && (-8. ..5.).contains(&y))
                || ((0. ..12.).contains(&x) && (-8. ..45.).contains(&y)));
        if brute > 2e-3 {
            assert_eq!(d.bias < 0., inside, "{at:?} {}", d.bias);
        }
    }
}

#[test]
fn symmetric_shapes_are_reported_as_ambiguous() {
    let place = pose(0.02, [0.2, 0.3, 0.1], [1., 2., 3.]);
    let drum: Vec<[f64; 2]> = (0..90)
        .map(|i| TAU * i as f64 / 90.)
        .map(|a| [20. * a.cos(), 20. * a.sin()])
        .collect();
    for (name, body, free) in [
        ("cube", Body::cube(30.), 0),
        ("ball", Body::round(40, |_, _| 25.), 3),
        ("drum", Body::prism(&drum, 70.), 1),
        (
            "slab",
            Body::prism(&[[0., 0.], [60., 0.], [60., 40.], [0., 40.]], 5.),
            0,
        ),
    ] {
        let moved = body.moved(&place.inverse());
        let options = CompareOptions {
            start: Some(place),
            ..Default::default()
        };
        let result = compare(&moved, &body, &options);
        let fit = &result.fit;
        eprintln!("{name}: {fit:?}");
        assert_eq!(fit.status, FitStatus::Ambiguous, "{name}");
        assert_eq!(fit.free_motions, free, "{name}");
        assert!(free > 0 || fit.other_poses >= 1, "{name}");
        // The given pose is as good as the others, so it is kept.
        assert!(fit.kept_start && pose_error(&moved, &fit.transform, &place) < 1e-3);
        assert!(result.surface_to_reference.rms < 1e-4);
    }
    // A flat patch can slide over a larger plate.
    let plate = Body::prism(&[[0., 0.], [90., 0.], [90., 50.], [0., 50.]], 4.);
    let patch = Body {
        positions: vec![
            [30., 20., 4.1],
            [60., 20., 4.1],
            [60., 30., 4.1],
            [30., 30., 4.1],
        ],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let options = CompareOptions {
        start: Some(Similarity::default()),
        ..Default::default()
    };
    let result = compare(&patch, &plate, &options);
    eprintln!("patch: {:?}", result.fit);
    assert!(result.fit.free_motions >= 4);
    assert_ne!(result.fit.status, FitStatus::Reliable);
}

#[test]
fn a_bad_start_is_corrected_or_reported() {
    let reference = Body::lump();
    let truth = pose(4., [0.3, 0.2, 0.1], [7., 8., 9.]);
    let body = reference.moved(&truth.inverse());
    // Two radians off around a skew axis.
    let wrong = Similarity {
        rotation: mm(rotation([1.2, -1.1, 1.3]), truth.rotation),
        ..truth
    };
    let searching = CompareOptions {
        start: Some(wrong),
        ..Default::default()
    };
    let result = compare(&body, &reference, &searching);
    eprintln!("searched {:?}", result.fit);
    assert_eq!(result.fit.status, FitStatus::Reliable);
    assert!(!result.fit.kept_start);
    assert!(pose_error(&body, &result.fit.transform, &truth) < 1e-3);
    let blind = CompareOptions {
        search_starts: 0,
        ..searching.clone()
    };
    let result = compare(&body, &reference, &blind);
    eprintln!("blind {:?}", result.fit);
    assert!(pose_error(&body, &result.fit.transform, &truth) > 1.);
    assert!(matches!(
        result.fit.status,
        FitStatus::Poor | FitStatus::Unchecked | FitStatus::NotConverged
    ));
    // Five times the size is out of reach.
    let far = CompareOptions {
        start: Some(Similarity {
            scale: 20.,
            ..truth
        }),
        ..Default::default()
    };
    let status = compare(&body, &reference, &far).fit.status;
    eprintln!("five times too large: {status:?}");
    assert_ne!(status, FitStatus::Reliable);
    let other = Body::bracket();
    let wide = CompareOptions {
        scale_range: 10.,
        ..Default::default()
    };
    let rigid = CompareOptions {
        fit: FitMode::Rigid,
        ..Default::default()
    };
    for options in [CompareOptions::default(), wide, rigid] {
        let result = compare(&other, &reference, &options);
        eprintln!("another shape {:?}", result.fit);
        assert!(matches!(
            result.fit.status,
            FitStatus::Poor | FitStatus::ScaleAtLimit
        ));
    }
    // One step of the final fit cannot settle two shapes that do not match.
    let short = CompareOptions {
        max_iterations: 1,
        ..Default::default()
    };
    let result = compare(&other, &reference, &short);
    assert_eq!(result.fit.status, FitStatus::NotConverged);
}

#[test]
fn a_missing_part_shows_in_the_completeness_direction_only() {
    let reference = Body::lump();
    let mut body = reference.clone();
    body.triangles
        .retain(|t| t.iter().all(|&i| reference.positions[i as usize][2] > -20.));
    let options = CompareOptions {
        start: Some(pose(1.01, [0.02, 0.01, -0.03], [0.5, -0.4, 0.3])),
        ..Default::default()
    };
    let result = compare(&body, &reference, &options);
    eprintln!("{:?}", result.fit);
    assert_eq!(result.fit.status, FitStatus::Reliable);
    assert!(result.surface_to_reference.distances.maximum < 1e-3);
    assert!(result.reference_to_surface.distances.maximum > 10.);
}

#[test]
fn comparison_repeats_cancels_and_refuses_wrong_input() {
    let (a, b) = (Body::lump(), Body::bracket());
    let options = CompareOptions {
        samples: 2000,
        fit_samples: 500,
        ..Default::default()
    };
    let text = |r: SurfaceComparison| format!("{r:?}");
    assert_eq!(
        text(compare(&a, &b, &options)),
        text(compare(&a, &b, &options))
    );
    let mut stages: Vec<String> = Vec::new();
    compare_to_reference(a.mesh(), b.mesh(), &options, |s, done, total| {
        assert!(done <= total);
        if stages.last().is_none_or(|l| l != s) {
            stages.push(s.into());
        }
        true
    })
    .unwrap();
    for stop in &stages {
        let result = compare_to_reference(a.mesh(), b.mesh(), &options, |s, _, _| s != stop);
        assert_eq!(result.unwrap_err().message, "Cancelled");
    }
    let fails = |a: &Body, b: &Body, o: &CompareOptions| {
        compare_to_reference(a.mesh(), b.mesh(), o, |_, _, _| true).unwrap_err()
    };
    let empty = Body {
        positions: vec![],
        triangles: vec![],
    };
    fails(&empty, &b, &options);
    fails(&a, &empty, &options);
    let mut bad = a.clone();
    bad.triangles[5][1] = 1 << 30;
    fails(&a, &bad, &options);
    bad = a.clone();
    bad.positions[5][1] = f64::INFINITY;
    fails(&bad, &b, &options);
    let point = Body {
        positions: vec![[1.; 3]; 3],
        triangles: vec![[0, 1, 2]],
    };
    fails(&a, &point, &options);
    fails(&point, &b, &options);
    let many = Body {
        positions: a.positions.clone(),
        triangles: vec![[0, 1, 2]; MAX_MESH_TRIANGLES + 1],
    };
    assert!(fails(&many, &b, &options).message.contains("limit"));
    for o in [
        CompareOptions {
            acceptable_outliers: 0.6,
            ..options.clone()
        },
        CompareOptions {
            max_iterations: 0,
            ..options.clone()
        },
        CompareOptions {
            search_starts: 60,
            ..options.clone()
        },
        CompareOptions {
            scale_range: 0.5,
            ..options.clone()
        },
        CompareOptions {
            samples: 0,
            ..options.clone()
        },
        CompareOptions {
            tolerance: f64::NAN,
            ..options.clone()
        },
        CompareOptions {
            start: Some(pose(-1., [0.; 3], [0.; 3])),
            ..options.clone()
        },
        CompareOptions {
            start: Some(Similarity {
                rotation: [[1., 0., 0.]; 3],
                ..Default::default()
            }),
            ..options.clone()
        },
    ] {
        fails(&a, &b, &o);
    }
}

/// Cost with a large reference. Run by hand with `--ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn large_reference_timing() {
    let shape = |rings: usize| {
        Body::round(rings, |a, b| {
            40. + 8. * (a.sin() * b.cos())
                + 5. * a.cos().powi(3)
                + 3. * a.sin().powi(3) * (3. * b).cos()
        })
    };
    let (body, reference) = (shape(300), shape(500));
    let start = std::time::Instant::now();
    let result = compare(&body, &reference, &CompareOptions::default());
    eprintln!(
        "{} against {} triangles: {:.2} s, {:?}, rms {:.2e}",
        body.triangles.len(),
        reference.triangles.len(),
        start.elapsed().as_secs_f64(),
        result.fit.status,
        result.surface_to_reference.rms
    );
}
