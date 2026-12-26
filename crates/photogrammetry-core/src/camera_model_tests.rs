//! Synthetic multi-view checks for intrinsics bundle adjustment and pose verification.
use crate::bundle::{
    IntrinsicBundleOptions, IntrinsicBundleSetup, IntrinsicBundleState, IntrinsicsMask,
    Observation, Pose, intrinsic_uncertainty, optimize_intrinsics, project_calibrated,
};
use crate::calibration::Calibration;
use crate::camera::{Camera, PoseStatus, PoseVerificationOptions, verify_poses};
use crate::math::{V3, add, cross, mm, mv, norm, rotation, scale, sub, unit};
use crate::{
    Image, Point, Reconstruction, SelfCalibrationOptions, self_calibrate, verify_reconstruction,
};

struct Rng(u64);
impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        let (a, b) = (self.uniform(), self.uniform());
        (-2. * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }
}

fn truth() -> Calibration {
    Calibration {
        width: 640,
        height: 480,
        fx: 720.,
        fy: 705.,
        cx: 326.,
        cy: 236.,
        k1: -0.15,
        k2: 0.04,
        k3: 0.,
        p1: 0.0008,
        p2: -0.0006,
    }
}

fn look_at(center: V3) -> Pose {
    let z = unit(scale(center, -1.));
    let x = unit(cross([0., 1., 0.], z));
    let y = cross(z, x);
    let rotation = [x, y, z];
    Pose {
        rotation,
        translation: scale(mv(rotation, center), -1.),
    }
}

fn with_center(mut pose: Pose, center: V3) -> Pose {
    pose.translation = scale(mv(pose.rotation, center), -1.);
    pose
}

struct Scene {
    poses: Vec<Pose>,
    points: Vec<V3>,
    observations: Vec<Observation>,
}

/// Cameras on an arc looking at a cube of points, projected through `truth()` plus noise.
fn scene(cameras: usize, points: usize, noise: f64, seed: u64) -> Scene {
    scene_through(&truth(), 0.6, cameras, points, noise, seed)
}

fn scene_through(
    calibration: &Calibration,
    half: f64,
    cameras: usize,
    points: usize,
    noise: f64,
    seed: u64,
) -> Scene {
    let mut rng = Rng(seed);
    let poses: Vec<Pose> = (0..cameras)
        .map(|i| {
            let a = -0.9 + 1.8 * i as f64 / (cameras - 1) as f64;
            let pose = look_at([3.6 * a.sin(), 0.9 * (i % 3) as f64 - 0.9, -3.6 * a.cos()]);
            // Varied roll decorrelates the principal point from the orientations.
            let roll = Pose {
                rotation: mm(rotation([0., 0., 0.5 * i as f64 - 1.]), pose.rotation),
                ..pose
            };
            with_center(roll, pose.center())
        })
        .collect();
    let points: Vec<V3> = (0..points)
        .map(|_| [0, 1, 2].map(|_| half * (2. * rng.uniform() - 1.)))
        .collect();
    let mut observations = Vec::new();
    for (point, &p) in points.iter().enumerate() {
        for (camera, pose) in poses.iter().enumerate() {
            let q = project_calibrated(calibration, pose, p).unwrap();
            if !(q[0] > 0. && q[0] < 640. && q[1] > 0. && q[1] < 480.) {
                continue;
            }
            observations.push(Observation {
                camera,
                point,
                xy: [q[0] + noise * rng.gauss(), q[1] + noise * rng.gauss()],
            });
        }
    }
    Scene {
        poses,
        points,
        observations,
    }
}

#[test]
fn intrinsic_bundle_recovers_perturbed_intrinsics_and_poses() {
    let truth = truth();
    let scene = scene(10, 250, 0.1, 11);
    let mut rng = Rng(5);
    let mut poses = scene.poses.clone();
    for (i, pose) in poses.iter_mut().enumerate().skip(1) {
        let center = pose.center();
        pose.rotation = mm(
            rotation([0, 1, 2].map(|_| 0.01 * rng.gauss())),
            pose.rotation,
        );
        // Camera 1 sets the scale gauge, so only its orientation is perturbed.
        let center = if i == 1 {
            center
        } else {
            add(center, [0, 1, 2].map(|_| 0.05 * rng.gauss()))
        };
        *pose = with_center(*pose, center);
    }
    let points = scene
        .points
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k] + 0.02 * rng.gauss()))
        .collect();
    let start = Calibration {
        fx: truth.fx * 1.04,
        fy: truth.fy * 0.97,
        cx: truth.cx + 8.,
        cy: truth.cy - 6.,
        k1: 0.,
        k2: 0.,
        p1: 0.,
        p2: 0.,
        ..truth.clone()
    };
    let mut state = IntrinsicBundleState {
        intrinsics: vec![start.clone()],
        poses,
        points,
    };
    let mut fixed_poses = vec![false; 10];
    fixed_poses[0] = true;
    let setup = IntrinsicBundleSetup {
        masks: vec![IntrinsicsMask::STANDARD],
        camera_intrinsics: vec![0; 10],
        fixed_poses,
        fixed_points: false,
        scale_gauge: Some([0, 1]),
        priors: Vec::new(),
    };
    let options = IntrinsicBundleOptions::default();

    // With intrinsics frozen the wrong focal/distortion keeps the residual high.
    let mut frozen_state = state.clone();
    let frozen_setup = IntrinsicBundleSetup {
        masks: vec![IntrinsicsMask::FIXED],
        ..setup.clone()
    };
    let frozen = optimize_intrinsics(
        &mut frozen_state,
        &frozen_setup,
        &scene.observations,
        &options,
    )
    .unwrap();
    assert_eq!(frozen_state.intrinsics[0], start);

    let report = optimize_intrinsics(&mut state, &setup, &scene.observations, &options).unwrap();
    let c = &state.intrinsics[0];
    assert!(report.initial_rms > 20. * report.final_rms, "{report:?}");
    assert!(report.final_rms < 0.15, "{report:?}");
    assert!(
        frozen.final_rms > 1.5 * report.final_rms,
        "frozen {} free {}",
        frozen.final_rms,
        report.final_rms
    );
    assert!((c.fx - truth.fx).abs() / truth.fx < 0.005, "fx {}", c.fx);
    assert!((c.fy - truth.fy).abs() / truth.fy < 0.005, "fy {}", c.fy);
    assert!((c.cx - truth.cx).abs() < 2., "cx {}", c.cx);
    assert!((c.cy - truth.cy).abs() < 2., "cy {}", c.cy);
    assert!((c.k1 - truth.k1).abs() < 0.02, "k1 {}", c.k1);
    assert!((c.p1 - truth.p1).abs() < 0.001 && (c.p2 - truth.p2).abs() < 0.001);
    for (estimate, expected) in state.poses.iter().zip(&scene.poses) {
        let error = norm(sub(estimate.center(), expected.center()));
        assert!(error < 0.02, "pose centre error {error}");
    }
}

#[test]
fn intrinsic_bundle_supports_per_camera_blocks_and_rejects_free_gauge() {
    let scene = scene(4, 60, 0., 3);
    let mut perturbed = truth();
    perturbed.fx *= 1.02;
    let state = IntrinsicBundleState {
        intrinsics: vec![truth(), perturbed],
        poses: scene.poses.clone(),
        points: scene.points.clone(),
    };
    let setup = IntrinsicBundleSetup {
        masks: vec![IntrinsicsMask::FIXED, IntrinsicsMask::STANDARD],
        camera_intrinsics: vec![0, 0, 1, 1],
        fixed_poses: vec![false; 4],
        fixed_points: false,
        scale_gauge: None,
        priors: Vec::new(),
    };
    let options = IntrinsicBundleOptions::default();
    assert!(
        optimize_intrinsics(&mut state.clone(), &setup, &scene.observations, &options).is_err()
    );
    let setup = IntrinsicBundleSetup {
        fixed_poses: vec![true, true, false, false],
        ..setup
    };
    let mut solved = state.clone();
    let report = optimize_intrinsics(&mut solved, &setup, &scene.observations, &options).unwrap();
    assert!(report.final_rms < 1e-4, "{report:?}");
    assert_eq!(solved.intrinsics[0], truth());
    assert!(
        (solved.intrinsics[1].fx - truth().fx).abs() < 0.05,
        "{}",
        solved.intrinsics[1].fx
    );
}

#[test]
fn pose_verification_flags_corrupted_pose() {
    let calibration = truth();
    let scene = scene(6, 120, 0.2, 21);
    let mut poses: Vec<Option<Pose>> = scene.poses.iter().copied().map(Some).collect();
    let options = PoseVerificationOptions::default();
    let clean = verify_poses(
        std::slice::from_ref(&calibration),
        &[0; 6],
        &poses,
        &scene.observations,
        &options,
    )
    .unwrap();
    assert!(
        clean
            .cameras
            .iter()
            .all(|c| c.status == PoseStatus::Consistent),
        "{clean:?}"
    );
    assert!(
        clean
            .cameras
            .iter()
            .all(|c| c.median_residual < 0.5 && c.checks >= 100)
    );

    // Rotate camera 3 by two degrees about its optical axis and shift it sideways.
    let pose = poses[3].unwrap();
    let center = add(pose.center(), [0.15, 0., 0.]);
    let rotated = Pose {
        rotation: mm(rotation([0., 0., 2f64.to_radians()]), pose.rotation),
        ..pose
    };
    poses[3] = Some(with_center(rotated, center));
    poses[5] = None;
    let report = verify_poses(
        std::slice::from_ref(&calibration),
        &[0; 6],
        &poses,
        &scene.observations,
        &options,
    )
    .unwrap();
    assert_eq!(report.inconsistent(), vec![3], "{report:?}");
    assert!(report.cameras[3].median_residual > 5.);
    assert_eq!(report.cameras[5].status, PoseStatus::Missing);
    for camera in [0, 1, 2, 4] {
        assert_eq!(
            report.cameras[camera].status,
            PoseStatus::Consistent,
            "{:?}",
            report.cameras[camera]
        );
    }

    // A pose turned to face away from the scene fails cheirality.
    let mut flipped: Vec<Option<Pose>> = scene.poses.iter().copied().map(Some).collect();
    let pose = scene.poses[2];
    let turned = Pose {
        rotation: mm(rotation([0., std::f64::consts::PI, 0.]), pose.rotation),
        ..pose
    };
    flipped[2] = Some(with_center(turned, pose.center()));
    let report = verify_poses(
        &[calibration],
        &[0; 6],
        &flipped,
        &scene.observations,
        &options,
    )
    .unwrap();
    assert_eq!(report.inconsistent(), vec![2], "{report:?}");
    assert!(report.cameras[2].cheirality_failures > 0);
}

#[test]
fn pose_verification_reports_insufficient_evidence() {
    let scene = scene(2, 40, 0., 4);
    let poses: Vec<Option<Pose>> = scene.poses.iter().copied().map(Some).collect();
    let report = verify_poses(
        &[truth()],
        &[0; 2],
        &poses,
        &scene.observations,
        &PoseVerificationOptions::default(),
    )
    .unwrap();
    assert!(
        report
            .cameras
            .iter()
            .all(|c| c.status == PoseStatus::Insufficient)
    );
}

#[test]
fn uncertainty_matches_the_spread_of_repeated_estimates() {
    let runs = 24;
    let mut focals = Vec::new();
    let mut stated = 0.;
    for seed in 0..runs {
        let scene = scene(8, 120, 0.3, 100 + seed);
        let setup = IntrinsicBundleSetup {
            masks: vec![IntrinsicsMask {
                focal: true,
                radial: true,
                square_pixels: true,
                ..IntrinsicsMask::FIXED
            }],
            camera_intrinsics: vec![0; scene.poses.len()],
            fixed_poses: (0..scene.poses.len()).map(|i| i == 0).collect(),
            fixed_points: false,
            scale_gauge: Some([0, 7]),
            priors: Vec::new(),
        };
        let mut state = IntrinsicBundleState {
            intrinsics: vec![truth()],
            poses: scene.poses.clone(),
            points: scene.points.clone(),
        };
        let options = IntrinsicBundleOptions {
            huber_delta: None,
            ..Default::default()
        };
        optimize_intrinsics(&mut state, &setup, &scene.observations, &options).unwrap();
        // The tie keeps the difference between the two focal lengths.
        assert!((state.intrinsics[0].fx - state.intrinsics[0].fy - 15.).abs() < 1e-9);
        let uncertainty =
            intrinsic_uncertainty(&state, &setup, &scene.observations, &options).unwrap();
        assert!((uncertainty.pixel_sigma - 0.3).abs() < 0.03);
        assert!(uncertainty.poses[0].is_none() && uncertainty.intrinsics[0][2].is_none());
        // The two radial terms alone are loose, their sum at the corner is not.
        let c = &uncertainty.covariance[0];
        assert!((c[4][4].sqrt() - uncertainty.intrinsics[0][4].unwrap()).abs() < 1e-12);
        assert!(c[4][5] < 0. && c[0][1] == c[0][0]);
        focals.push(state.intrinsics[0].fx);
        stated += uncertainty.intrinsics[0][0].unwrap() / runs as f64;
    }
    let mean = focals.iter().sum::<f64>() / runs as f64;
    let spread =
        (focals.iter().map(|f| (f - mean).powi(2)).sum::<f64>() / (runs - 1) as f64).sqrt();
    assert!((mean - truth().fx).abs() < 3. * spread / (runs as f64).sqrt() + 0.05);
    assert!((0.6..1.6).contains(&(spread / stated)), "{spread} {stated}");
}

#[test]
fn an_undetermined_focal_length_is_an_error() {
    // Parallel cameras looking at a plane: focal length and distance trade freely.
    let calibration = Calibration {
        fx: 700.,
        fy: 700.,
        k1: 0.,
        k2: 0.,
        p1: 0.,
        p2: 0.,
        ..truth()
    };
    let poses: Vec<_> = (0..4)
        .map(|i| Pose {
            rotation: crate::math::ID,
            translation: [-0.2 * i as f64, 0.1 * (i % 2) as f64, 4.],
        })
        .collect();
    let points: Vec<V3> = (0..64)
        .map(|i| [(i % 8) as f64 * 0.2 - 0.7, (i / 8) as f64 * 0.2 - 0.7, 0.])
        .collect();
    let observations: Vec<_> = (0..points.len())
        .flat_map(|point| (0..poses.len()).map(move |camera| (point, camera)))
        .map(|(point, camera)| Observation {
            camera,
            point,
            xy: project_calibrated(&calibration, &poses[camera], points[point]).unwrap(),
        })
        .collect();
    let setup = IntrinsicBundleSetup {
        masks: vec![IntrinsicsMask {
            focal: true,
            square_pixels: true,
            ..IntrinsicsMask::FIXED
        }],
        camera_intrinsics: vec![0; 4],
        fixed_poses: vec![true, false, false, false],
        fixed_points: false,
        scale_gauge: Some([0, 3]),
        priors: Vec::new(),
    };
    let state = IntrinsicBundleState {
        intrinsics: vec![calibration],
        poses,
        points,
    };
    assert!(intrinsic_uncertainty(&state, &setup, &observations, &Default::default()).is_err());
}

/// Placed photos of one lens, reconstructed as pinholes of a wrong focal length.
fn wrong_lens(cameras: usize) -> (Vec<Image>, Reconstruction, Vec<Vec<[f64; 2]>>, Scene) {
    let scene = scene_through(&round(), 1.1, cameras, 220, 0.15, 21);
    let images = vec![
        Image {
            width: 640,
            height: 480,
            rgb: vec![90; 640 * 480 * 3],
            focal: 690.,
        };
        cameras
    ];
    let mut pixels = vec![Vec::new(); cameras];
    let mut points: Vec<Point> = scene
        .points
        .iter()
        .map(|&position| Point {
            position,
            color: [0; 3],
            observations: Vec::new(),
        })
        .collect();
    for o in &scene.observations {
        points[o.point]
            .observations
            .push((o.camera, pixels[o.camera].len()));
        pixels[o.camera].push(o.xy);
    }
    let placed = scene
        .poses
        .iter()
        .map(|pose| {
            Some(Camera {
                rotation: pose.rotation,
                translation: pose.translation,
                ..images[0].camera()
            })
        })
        .collect();
    let reconstruction = Reconstruction {
        cameras: placed,
        points,
        input_images: cameras,
        reprojection_rmse: 3.,
    };
    (images, reconstruction, pixels, scene)
}

/// Square pixels and a centred axis, as self-calibration assumes.
fn round() -> Calibration {
    Calibration {
        fy: 720.,
        cx: 320.,
        cy: 240.,
        p1: 0.,
        p2: 0.,
        ..truth()
    }
}

#[test]
fn photos_calibrate_themselves_and_become_pinholes() {
    let (mut images, mut reconstruction, mut pixels, scene) = wrong_lens(9);
    let result = self_calibrate(
        &mut images,
        &mut reconstruction,
        &mut pixels,
        &[false; 9],
        &SelfCalibrationOptions::default(),
    )
    .unwrap()
    .unwrap();
    let group = &result.groups[0];
    assert!(group.applied && group.images.len() == 9);
    assert!(
        (group.calibration.fx - 720.).abs() < 2.,
        "{:?}",
        group.calibration
    );
    // Distortion at the photo corner.
    let corner = |c: &Calibration| {
        let r2 = 0.5f64.powi(2);
        r2 * (c.k1 + r2 * c.k2) * 0.5 * 720.
    };
    assert!((corner(&group.calibration) - corner(&round())).abs() < 0.6);
    assert!(result.rmse < 0.3 && result.rmse < 0.3 * result.initial_rmse);
    assert!(group.focal_deviation.unwrap() < 0.003);
    // The rectified photos are pinholes, and the shape keeps its angles.
    assert!(images.iter().all(|image| image.focal == images[0].focal));
    let report =
        verify_reconstruction(&images, &reconstruction, &pixels, &Default::default()).unwrap();
    assert!(
        report
            .cameras
            .iter()
            .all(|c| c.status == PoseStatus::Consistent)
    );
    let side = |points: &dyn Fn(usize) -> V3, a: usize, b: usize| norm(sub(points(a), points(b)));
    let found = |i: usize| reconstruction.points[i].position;
    let exact = |i: usize| scene.points[i];
    let size = side(&found, 0, 1) / side(&exact, 0, 1);
    for i in 2..40 {
        let ratio = side(&found, 0, i) / side(&exact, 0, i) / size;
        assert!((ratio - 1.).abs() < 0.01, "{ratio}");
    }
}

#[test]
fn measured_or_few_photos_are_left_alone() {
    for (cameras, measured) in [(9, true), (2, false)] {
        let (mut images, mut reconstruction, mut pixels, _) = wrong_lens(cameras);
        let before = pixels.clone();
        let result = self_calibrate(
            &mut images,
            &mut reconstruction,
            &mut pixels,
            &vec![measured; cameras],
            &SelfCalibrationOptions::default(),
        );
        assert!(result.unwrap().is_none());
        assert!(pixels == before && images[0].focal == 690.);
    }
}

/// Blocky texture of several sizes on the walls of a corner.
fn wall(face: usize, u: f64, v: f64) -> f64 {
    let cell = |size: f64| {
        let mut h = (face as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for c in [(u / size).floor() as i64, (v / size).floor() as i64] {
            h = (h ^ c as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h ^= h >> 29;
        }
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    0.5 * cell(0.31) + 0.3 * cell(0.13) + 0.2 * cell(0.053)
}

/// Photo of the corner of three walls at -1, taken through a real lens.
fn photo(lens: &Calibration, pose: &Pose, guess: f64) -> Image {
    let to_world = crate::math::tr(pose.rotation);
    let center = pose.center();
    let shade = |x: f64, y: f64| {
        let ray = lens.unproject_pixel([x, y]).unwrap();
        let ray = mv(to_world, [ray[0], ray[1], 1.]);
        let (face, t) = (0..3)
            .filter(|&k| ray[k] < 0.)
            .map(|k| (k, (-1. - center[k]) / ray[k]))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        let p = add(center, scale(ray, t));
        wall(face, p[(face + 1) % 3], p[(face + 2) % 3])
    };
    let mut rgb = Vec::with_capacity(lens.width * lens.height * 3);
    for y in 0..lens.height {
        for x in 0..lens.width {
            // Four rays for every pixel.
            let mean: f64 = [-0.25, 0.25]
                .iter()
                .flat_map(|dy| [-0.25, 0.25].map(|dx| (dx, *dy)))
                .map(|(dx, dy)| shade(x as f64 + dx, y as f64 + dy) / 4.)
                .sum();
            rgb.extend([(30. + 200. * mean) as u8; 3]);
        }
    }
    Image {
        width: lens.width,
        height: lens.height,
        rgb,
        focal: guess,
    }
}

#[test]
fn rendered_photos_find_their_lens_from_a_wrong_focal_length() {
    let lens = Calibration {
        width: 480,
        height: 360,
        fx: 430.,
        fy: 430.,
        cx: 240.,
        cy: 180.,
        k1: -0.12,
        k2: 0.03,
        ..round()
    };
    for guess in [400., 663.] {
        rendered_photos_find(&lens, guess);
    }
}

fn rendered_photos_find(lens: &Calibration, guess: f64) {
    let mut images: Vec<_> = (0..8)
        .map(|i| {
            let a = 0.35 + 0.12 * i as f64;
            let height = 1.3 + 0.35 * (i % 3) as f64;
            let center = [2.4 * a.cos(), 2.4 * a.sin(), height];
            let z = unit(sub([-0.45, -0.45, -0.45], center));
            let x = unit(cross(z, [0., 0., 1.]));
            let pose = Pose {
                rotation: [x, cross(z, x), z],
                translation: [0.; 3],
            };
            photo(lens, &with_center(pose, center), guess)
        })
        .collect();
    let options = crate::ReconstructionOptions {
        refocus: Some(Default::default()),
        ..Default::default()
    };
    let outcome = crate::reconstruct_detailed(&images, &options, |_, _, _| true);
    let mut reconstruction = outcome.reconstruction.unwrap();
    for (image, &focal) in images.iter_mut().zip(&outcome.focals) {
        image.focal = focal;
    }
    let mut pixels = outcome.pixels;
    let result = self_calibrate(
        &mut images,
        &mut reconstruction,
        &mut pixels,
        &[false; 8],
        &SelfCalibrationOptions::default(),
    )
    .unwrap()
    .unwrap();
    let group = &result.groups[0];
    let found = &group.calibration;
    assert!(group.images.len() == 8 && group.applied);
    assert!((found.fx - lens.fx).abs() < 0.008 * lens.fx, "{found:?}");
    assert!((found.k1 - lens.k1).abs() < 0.02, "{found:?}");
    assert!(result.rmse < result.initial_rmse);
}

/// Photo of a printed board on a grey textured table.
fn board_photo(lens: &Calibration, pose: &Pose, columns: usize, rows: usize, seed: u64) -> Image {
    let mut rng = Rng(seed);
    let to_world = crate::math::tr(pose.rotation);
    let center = pose.center();
    let shade = |x: f64, y: f64| {
        let ray = lens.unproject_pixel([x, y]).unwrap();
        let ray = mv(to_world, [ray[0], ray[1], 1.]);
        let t = -center[2] / ray[2];
        let (u, v) = (center[0] + t * ray[0], center[1] + t * ray[1]);
        let (i, j) = (u.floor() as i64, v.floor() as i64);
        let inside = i >= -1 && j >= -1 && i < columns as i64 && j < rows as i64;
        // Light falls off across the board.
        let light = 1. - 0.03 * u;
        if inside {
            light * if (i + j) % 2 == 0 { 0.12 } else { 0.9 }
        } else if u > -1.6 && v > -1.6 && u < columns as f64 + 0.6 && v < rows as f64 + 0.6 {
            light * 0.9
        } else {
            0.35 + 0.2 * wall(1, u / 3., v / 3.)
        }
    };
    let mut rgb = Vec::with_capacity(lens.width * lens.height * 3);
    for y in 0..lens.height {
        for x in 0..lens.width {
            let mean: f64 = (0..9)
                .map(|k| {
                    let (dx, dy) = ((k % 3) as f64 / 3. - 1. / 3., (k / 3) as f64 / 3. - 1. / 3.);
                    shade(x as f64 + dx, y as f64 + dy) / 9.
                })
                .sum();
            let value = 255. * mean + 2. * rng.gauss();
            rgb.extend([value.clamp(0., 255.) as u8; 3]);
        }
    }
    Image {
        width: lens.width,
        height: lens.height,
        rgb,
        focal: 500.,
    }
}

#[test]
fn photos_of_a_chessboard_calibrate_the_lens() {
    use crate::calibration::{ChessboardPattern, calibrate_chessboard, detect_chessboard};
    let lens = truth();
    let pattern = ChessboardPattern {
        columns: 8,
        rows: 6,
        square: 1.,
    };
    let views: Vec<_> = (0..8)
        .map(|i| {
            let a = i as f64 * 0.9;
            let tilt = 4.5 + 0.5 * (i % 2) as f64;
            let center = [3.5 + tilt * a.cos(), 2.5 + tilt * a.sin(), -11.5];
            let z = unit(sub([3.5, 2.5, 0.], center));
            let x = unit(cross([0.2 * a.sin(), 1., 0.], z));
            let pose = Pose {
                rotation: [x, cross(z, x), z],
                translation: [0.; 3],
            };
            let pose = with_center(pose, center);
            let image = board_photo(&lens, &pose, 8, 6, 40 + i);
            let corners = detect_chessboard(&image, &pattern)
                .unwrap_or_else(|| panic!("view {i} has no board"));
            // Every corner of the board is found once, to a small part of a pixel.
            let mut squared = 0.;
            for p in pattern.points() {
                let q = project_calibrated(&lens, &pose, p).unwrap();
                let near = corners
                    .iter()
                    .map(|c| (c[0] - q[0]).hypot(c[1] - q[1]))
                    .fold(f64::INFINITY, f64::min);
                squared += near * near;
            }
            let rms = (squared / corners.len() as f64).sqrt();
            assert!(rms < 0.2, "view {i}: {rms}");
            corners
        })
        .collect();
    let result = calibrate_chessboard(&pattern, &views, 640, 480, &Default::default()).unwrap();
    let c = &result.calibration;
    assert!(result.rms < 0.2, "{}", result.rms);
    assert!(
        (c.fx - lens.fx).abs() < 3. && (c.fy - lens.fy).abs() < 3.,
        "{c:?}"
    );
    assert!(
        (c.cx - lens.cx).abs() < 3. && (c.cy - lens.cy).abs() < 3.,
        "{c:?}"
    );
    assert!((c.k1 - lens.k1).abs() < 0.02, "{c:?}");
}

#[test]
fn a_photo_without_the_whole_board_has_no_corners() {
    use crate::calibration::{ChessboardPattern, detect_chessboard};
    let lens = round();
    let pose = with_center(
        Pose {
            rotation: crate::math::ID,
            translation: [0.; 3],
        },
        [3.5, 2.5, -11.],
    );
    let image = board_photo(&lens, &pose, 8, 6, 3);
    let find = |columns, rows| {
        detect_chessboard(
            &image,
            &ChessboardPattern {
                columns,
                rows,
                square: 1.,
            },
        )
    };
    assert_eq!(find(8, 6).unwrap().len(), 48);
    // The board turned on its side is the same board.
    assert_eq!(find(6, 8).unwrap().len(), 48);
    assert!(find(7, 6).is_none() && find(9, 6).is_none());
    let blank = Image {
        rgb: vec![128; image.rgb.len()],
        ..image
    };
    assert!(
        detect_chessboard(
            &blank,
            &ChessboardPattern {
                columns: 8,
                rows: 6,
                square: 1.
            }
        )
        .is_none()
    );
}
