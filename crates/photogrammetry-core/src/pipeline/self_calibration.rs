//! Focal length and radial distortion found from the photos themselves.
//!
//! The first reconstruction treats every photo as a pinhole with an estimated
//! focal length. Its tracks then refine the lens of each group of photos taken
//! alike together with the poses and points. A value is used only where the
//! tracks determine the whole lens; the photos are rectified so that the later stages keep
//! their pinhole cameras.
use super::*;
use crate::bundle::{
    IntrinsicBundleOptions, IntrinsicBundleSetup, IntrinsicBundleState, IntrinsicPrior,
    IntrinsicsMask, Observation, Pose, intrinsic_uncertainty, optimize_intrinsics,
};
use crate::calibration::{Calibration, RectificationOptions, rectify};
use crate::camera::{PoseVerificationOptions, PoseVerificationReport, verify_poses};

#[derive(Clone, Debug)]
pub struct SelfCalibrationOptions {
    pub bundle: IntrinsicBundleOptions,
    pub rectification: RectificationOptions,
    /// Photos of one group that must be placed.
    pub min_cameras: usize,
    pub min_observations: usize,
    /// Largest accepted standard deviation of the focal length, relative to it.
    pub max_focal_deviation: f64,
    /// How far the estimated focal length may be off before the photos are used,
    /// as a standard deviation relative to it.
    pub expected_focal_error: f64,
    /// Usual size of k1 and k2 of a lens nothing is known about.
    pub expected_distortion: f64,
    /// A larger relative change of the focal length finds the cameras again:
    /// a wrong one also chooses the wrong points.
    pub max_focal_change: f64,
    /// Smaller corrections anywhere on the photo leave it as it is, pixels.
    pub min_correction: f64,
}

impl Default for SelfCalibrationOptions {
    fn default() -> Self {
        Self {
            bundle: IntrinsicBundleOptions {
                max_iterations: 120,
                relative_cost_tolerance: 1e-9,
                ..Default::default()
            },
            rectification: RectificationOptions::default(),
            min_cameras: 3,
            min_observations: 200,
            max_focal_deviation: 0.04,
            expected_focal_error: 0.4,
            expected_distortion: 0.15,
            max_focal_change: 0.05,
            min_correction: 0.25,
        }
    }
}

/// Lens of the photos taken alike: one size and one initial focal length.
#[derive(Clone, Debug)]
pub struct SelfCalibratedGroup {
    pub images: Vec<usize>,
    pub calibration: Calibration,
    pub initial_focal: f64,
    /// None where the tracks did not determine the lens and it was kept.
    pub focal_deviation: Option<f64>,
    pub distortion_deviation: Option<f64>,
    /// The photos of the group were rectified.
    pub applied: bool,
}

#[derive(Clone, Debug)]
pub struct SelfCalibration {
    pub groups: Vec<SelfCalibratedGroup>,
    pub initial_rmse: f64,
    pub rmse: f64,
}

fn pinhole(image: &Image, focal: f64) -> Calibration {
    Calibration {
        width: image.width,
        height: image.height,
        fx: focal,
        fy: focal,
        cx: image.width as f64 / 2.,
        cy: image.height as f64 / 2.,
        k1: 0.,
        k2: 0.,
        k3: 0.,
        p1: 0.,
        p2: 0.,
    }
}

/// Pixels between the corner of the photo and the same ray without distortion,
/// for unit k1 and k2.
fn corner_slopes(calibration: &Calibration) -> [f64; 2] {
    let r = calibration.cx.hypot(calibration.cy) / calibration.fx;
    [r.powi(3), r.powi(5)].map(|v| v * calibration.fx)
}

fn observations_of(points: &[Point], pixels: &[Vec<[f64; 2]>]) -> Vec<Observation> {
    points
        .iter()
        .enumerate()
        .flat_map(|(point, p)| {
            p.observations.iter().map(move |&(camera, f)| Observation {
                camera,
                point,
                xy: pixels[camera][f],
            })
        })
        .collect()
}

/// Check every placed photo against points that only the other photos fix.
pub fn verify_reconstruction(
    images: &[Image],
    reconstruction: &Reconstruction,
    pixels: &[Vec<[f64; 2]>],
    options: &PoseVerificationOptions,
) -> Result<PoseVerificationReport> {
    let cameras = &reconstruction.cameras;
    let intrinsics: Vec<_> = images
        .iter()
        .zip(cameras)
        .map(|(image, camera)| pinhole(image, camera.as_ref().map_or(image.focal, |c| c.focal)))
        .collect();
    let blocks: Vec<_> = (0..images.len()).collect();
    let poses: Vec<_> = cameras
        .iter()
        .map(|camera| camera.as_ref().map(Pose::from_camera))
        .collect();
    let observations = observations_of(&reconstruction.points, pixels);
    verify_poses(&intrinsics, &blocks, &poses, &observations, options)
}

/// Lenses found from the tracks, before any photo changes.
struct Lenses {
    groups: Vec<SelfCalibratedGroup>,
    placed: Vec<usize>,
    /// Position of every photo among the placed ones.
    slots: Vec<usize>,
    /// Group of every placed photo.
    blocks: Vec<usize>,
    state: IntrinsicBundleState,
    initial_rmse: f64,
}

fn find_lenses(
    images: &[Image],
    reconstruction: &Reconstruction,
    pixels: &[Vec<[f64; 2]>],
    measured: &[bool],
    options: &SelfCalibrationOptions,
) -> Result<Option<Lenses>> {
    if images.len() != reconstruction.cameras.len()
        || images.len() != pixels.len()
        || images.len() != measured.len()
    {
        return Err(crate::error("Self-calibration inputs do not match"));
    }
    let placed: Vec<usize> = (0..images.len())
        .filter(|&i| reconstruction.cameras[i].is_some())
        .collect();
    let mut slots = vec![usize::MAX; images.len()];
    for (slot, &i) in placed.iter().enumerate() {
        slots[i] = slot;
    }
    let mut groups: Vec<SelfCalibratedGroup> = Vec::new();
    let mut blocks = Vec::with_capacity(placed.len());
    let mut free = Vec::new();
    for &i in &placed {
        let image = &images[i];
        let block = groups.iter().enumerate().position(|(g, group)| {
            let c = &group.calibration;
            free[g] != measured[i]
                && [c.width, c.height] == [image.width, image.height]
                && group.initial_focal == image.focal
        });
        let block = block.unwrap_or_else(|| {
            groups.push(SelfCalibratedGroup {
                images: Vec::new(),
                calibration: pinhole(image, image.focal),
                initial_focal: image.focal,
                focal_deviation: None,
                distortion_deviation: None,
                applied: false,
            });
            free.push(!measured[i]);
            groups.len() - 1
        });
        groups[block].images.push(i);
        blocks.push(block);
    }
    let mut observations = observations_of(&reconstruction.points, pixels);
    let mut counts = vec![0; groups.len()];
    for o in &mut observations {
        o.camera = slots[o.camera];
        counts[blocks[o.camera]] += 1;
    }
    let mut masks: Vec<IntrinsicsMask> = groups
        .iter()
        .enumerate()
        .map(|(g, group)| {
            let enough = free[g]
                && group.images.len() >= options.min_cameras
                && counts[g] >= options.min_observations;
            IntrinsicsMask {
                focal: enough,
                radial: enough,
                square_pixels: true,
                ..IntrinsicsMask::FIXED
            }
        })
        .collect();
    if masks.iter().all(|mask| !mask.focal) {
        return Ok(None);
    }
    let poses: Vec<Pose> = placed
        .iter()
        .filter_map(|&i| reconstruction.cameras[i].as_ref().map(Pose::from_camera))
        .collect();
    // The widest baseline from the first camera carries the scale.
    let away = |i: usize| norm(sub(poses[i].center(), poses[0].center()));
    let far = (1..poses.len())
        .max_by(|&a, &b| away(a).total_cmp(&away(b)))
        .ok_or_else(|| crate::error("Self-calibration needs placed photos"))?;
    let start = IntrinsicBundleState {
        intrinsics: groups.iter().map(|g| g.calibration.clone()).collect(),
        poses,
        points: reconstruction.points.iter().map(|p| p.position).collect(),
    };
    // The estimate and the usual size of distortion count as observations, so that
    // the stated deviation covers what the photos leave open.
    let pixel = reconstruction.reprojection_rmse.clamp(0.1, 2.);
    let priors: Vec<_> = groups
        .iter()
        .enumerate()
        .flat_map(|(block, group)| {
            let focal = options.expected_focal_error * group.initial_focal;
            [
                (0, group.initial_focal, focal),
                (4, 0., options.expected_distortion),
                (5, 0., options.expected_distortion),
            ]
            .map(|(parameter, value, deviation)| IntrinsicPrior {
                block,
                parameter,
                value,
                precision: (pixel / deviation).powi(2),
            })
        })
        .collect();
    // A lens that stays open is kept, and the rest solved again.
    let (state, report) = loop {
        let setup = IntrinsicBundleSetup {
            masks: masks.clone(),
            camera_intrinsics: blocks.clone(),
            fixed_poses: (0..placed.len()).map(|i| i == 0).collect(),
            fixed_points: false,
            scale_gauge: Some([0, far]),
            priors: priors.clone(),
        };
        let mut state = start.clone();
        let report = optimize_intrinsics(&mut state, &setup, &observations, &options.bundle)?;
        let uncertainty =
            intrinsic_uncertainty(&state, &setup, &observations, &options.bundle).ok();
        let mut settled = true;
        for (g, mask) in masks.iter_mut().enumerate() {
            if !mask.focal {
                continue;
            }
            let calibration = &state.intrinsics[g];
            // The terms trade against each other; what counts is their sum at the corner.
            let slopes = corner_slopes(calibration);
            let [focal, distortion] = uncertainty.as_ref().map_or([f64::INFINITY; 2], |u| {
                let c = &u.covariance[g];
                let sum: f64 = (0..2)
                    .flat_map(|i| (0..2).map(move |j| (i, j)))
                    .map(|(i, j)| slopes[i] * slopes[j] * c[4 + i][4 + j])
                    .sum();
                [c[0][0].sqrt() / calibration.fx, sum.max(0.).sqrt()]
            });
            let group = &mut groups[g];
            (group.focal_deviation, group.distortion_deviation) = (Some(focal), Some(distortion));
            if focal > options.max_focal_deviation {
                (group.focal_deviation, group.distortion_deviation) = (None, None);
                (mask.focal, mask.radial, settled) = (false, false, false);
            }
        }
        if settled {
            break (state, report);
        }
        if masks.iter().all(|mask| !mask.focal) {
            return Ok(None);
        }
    };
    Ok(Some(Lenses {
        groups,
        placed,
        slots,
        blocks,
        state,
        initial_rmse: report.initial_rms,
    }))
}

/// Focal lengths to find the cameras again with, when the photos show that the
/// estimates were far off.
pub(super) fn corrected_focals(
    images: &[Image],
    reconstruction: &Reconstruction,
    pixels: &[Vec<[f64; 2]>],
    measured: &[bool],
    options: &SelfCalibrationOptions,
) -> Option<Vec<f64>> {
    let lenses = find_lenses(images, reconstruction, pixels, measured, options).ok()??;
    let mut focals: Vec<f64> = images.iter().map(|image| image.focal).collect();
    let mut changed = false;
    for (group, lens) in lenses.groups.iter().zip(&lenses.state.intrinsics) {
        if group.focal_deviation.is_none()
            || (lens.fx / group.initial_focal - 1.).abs() <= options.max_focal_change
            || !(20. ..=20000.).contains(&lens.fx)
        {
            continue;
        }
        changed = true;
        // Photos of the group without a place take it too.
        for (i, image) in images.iter().enumerate() {
            if !measured[i]
                && [image.width, image.height] == [lens.width, lens.height]
                && image.focal == group.initial_focal
            {
                focals[i] = lens.fx;
            }
        }
    }
    changed.then_some(focals)
}

/// Refine the lens of every group of photos without a measured calibration,
/// rectify those photos and correct the cameras, points and `pixels` to match.
/// Nothing changes on an error; None where nothing needed a correction.
pub fn self_calibrate(
    images: &mut [Image],
    reconstruction: &mut Reconstruction,
    pixels: &mut [Vec<[f64; 2]>],
    measured: &[bool],
    options: &SelfCalibrationOptions,
) -> Result<Option<SelfCalibration>> {
    let Some(lenses) = find_lenses(images, reconstruction, pixels, measured, options)? else {
        return Ok(None);
    };
    let Lenses {
        mut groups,
        placed,
        slots,
        blocks,
        state,
        initial_rmse,
    } = lenses;
    let mut focals = vec![0.; groups.len()];
    let mut rectified: Vec<(usize, Image)> = Vec::new();
    for (g, group) in groups.iter_mut().enumerate() {
        let calibration = &state.intrinsics[g];
        let [a, b] = corner_slopes(calibration);
        let radius = group.calibration.cx.hypot(group.calibration.cy);
        let correction = (calibration.fx / group.initial_focal - 1.).abs() * radius
            + (a * calibration.k1).abs()
            + (b * calibration.k2).abs();
        focals[g] = group.initial_focal;
        if correction < options.min_correction {
            continue;
        }
        group.calibration = calibration.clone();
        group.applied = true;
        for &i in &group.images {
            let size = [images[i].width, images[i].height];
            let output = rectify(
                &images[i],
                calibration,
                size,
                &options.rectification,
                |_, _| true,
            )?;
            focals[g] = output.image.focal;
            rectified.push((i, output.image));
        }
    }
    if rectified.is_empty() {
        return Ok(None);
    }
    // Every pixel follows its ray into the rectified photo.
    let mut moved = Vec::with_capacity(rectified.len());
    for (i, image) in &rectified {
        let calibration = &groups[blocks[slots[*i]]].calibration;
        let straight = pinhole(image, image.focal);
        moved.push(
            pixels[*i]
                .iter()
                .map(|&pixel| {
                    calibration
                        .unproject_pixel(pixel)
                        .and_then(|ray| straight.project_ray(ray))
                        .unwrap_or([f64::NAN; 2])
                })
                .collect::<Vec<_>>(),
        );
    }
    let mut cameras = reconstruction.cameras.clone();
    for (slot, &i) in placed.iter().enumerate() {
        cameras[i] = Some(Camera {
            focal: focals[blocks[slot]],
            rotation: state.poses[slot].rotation,
            translation: state.poses[slot].translation,
            ..images[i].camera()
        });
    }
    let mut points = reconstruction.points.clone();
    let mut positions = pixels.to_vec();
    for ((i, _), new) in rectified.iter().zip(moved) {
        positions[*i] = new;
    }
    let (mut squared, mut count) = (0., 0);
    for (point, &position) in points.iter_mut().zip(&state.points) {
        point.position = position;
        point.observations.retain(|&(i, f)| {
            let Some(uv) = cameras[i].as_ref().and_then(|c| c.project(position)) else {
                return false;
            };
            let q = positions[i][f];
            let s = (uv[0] - q[0]).powi(2) + (uv[1] - q[1]).powi(2);
            // The reach the first reconstruction allows its observations.
            let kept = s <= 25.;
            if kept {
                squared += s;
                count += 1;
            }
            kept
        });
    }
    points.retain(|p| p.observations.len() >= 2);
    if count == 0 {
        return Err(crate::error("Self-calibration left no observations"));
    }
    for (i, image) in rectified {
        images[i] = image;
    }
    pixels.clone_from_slice(&positions);
    reconstruction.cameras = cameras;
    reconstruction.points = points;
    reconstruction.reprojection_rmse = (squared / count as f64).sqrt();
    Ok(Some(SelfCalibration {
        groups,
        initial_rmse,
        rmse: reconstruction.reprojection_rmse,
    }))
}
