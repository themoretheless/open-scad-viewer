//! Real size of a reconstruction, and its distance to a reference mesh.
//!
//! A reconstruction from photos has an unknown scale and pose. Known distances
//! between marked points give the scale, known coordinates give the full pose,
//! and [`compare_to_reference`] measures a surface against a mesh, if wanted
//! after a fit. All results are in the unit of the reference.
mod align;
mod index;

use crate::{
    Result, area_samples,
    evaluation::{DistanceSummary, summarize},
    math::*,
};
use align::Fit;
use index::MeshIndex;

pub const MAX_MARKS: usize = 10_000;
pub const MAX_MESH_TRIANGLES: usize = 2_000_000;
pub const MAX_MESH_VERTICES: usize = 6_000_000;
pub const MAX_SAMPLES: usize = 1_000_000;
/// Upper bound on visited tree nodes of one comparison. Ordinary jobs stay a
/// hundred times below it. It stops layouts in which no part of a mesh can be
/// skipped, such as points at the centre of a finely meshed ball.
pub const MAX_COMPARISON_VISITS: u64 = 10_000_000_000;
/// Visits between two progress calls, about a millisecond of work.
const REPORT_EVERY: u64 = 1 << 16;

/// Calls the progress function, turns a refusal into the crate error and
/// counts the work.
struct Watch<'a> {
    progress: &'a mut dyn FnMut(&str, usize, usize) -> bool,
    stage: &'static str,
    done: usize,
    total: usize,
    visits: u64,
    pending: u64,
}
impl Watch<'_> {
    fn report(&mut self) -> Result<()> {
        if (self.progress)(self.stage, self.done, self.total) {
            Ok(())
        } else {
            Err(crate::error("Cancelled"))
        }
    }
    fn stage(&mut self, stage: &'static str, total: usize) -> Result<()> {
        (self.stage, self.done, self.total) = (stage, 0, total);
        self.report()
    }
    fn at(&mut self, done: usize) -> Result<()> {
        self.done = done;
        self.report()
    }
    fn spend(&mut self, visits: u64) -> Result<()> {
        self.pending += visits;
        if self.pending < REPORT_EVERY {
            return Ok(());
        }
        self.visits += self.pending;
        self.pending = 0;
        if self.visits > MAX_COMPARISON_VISITS {
            return Err(crate::error(format!(
                "The comparison exceeds the limit of {MAX_COMPARISON_VISITS} tree visits; use fewer samples, a coarser mesh or a better start pose"
            )));
        }
        self.report()
    }
}

/// `scale * rotation * p + translation`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Similarity {
    pub scale: f64,
    pub rotation: M3,
    pub translation: V3,
}
impl Default for Similarity {
    fn default() -> Self {
        Self {
            scale: 1.,
            rotation: ID,
            translation: [0.; 3],
        }
    }
}
impl Similarity {
    pub fn apply(&self, p: V3) -> V3 {
        add(scale(mv(self.rotation, p), self.scale), self.translation)
    }
    pub fn inverse(&self) -> Self {
        let rotation = tr(self.rotation);
        let scaled = 1. / self.scale;
        Self {
            scale: scaled,
            rotation,
            translation: scale(mv(rotation, self.translation), -scaled),
        }
    }
    /// This motion, then `next`.
    fn then(&self, next: &Self) -> Self {
        Self {
            scale: self.scale * next.scale,
            rotation: mm(next.rotation, self.rotation),
            translation: next.apply(self.translation),
        }
    }
    fn validate(&self) -> Result<()> {
        let r = self.rotation;
        let square = mm(r, tr(r));
        let turned = (0..3).all(|i| norm(sub(square[i], ID[i])) < 1e-6) && det(r) > 0.;
        if !self.scale.is_finite()
            || self.scale <= 0.
            || !self.translation.iter().all(|v| v.is_finite())
            || !turned
        {
            return Err(crate::error(
                "A start pose needs a positive scale and a proper rotation",
            ));
        }
        Ok(())
    }
}

/// Two marked points of the reconstruction and their true distance.
#[derive(Clone, Copy, Debug)]
pub struct KnownDistance {
    pub from: V3,
    pub to: V3,
    pub distance: f64,
    /// Expected error of this distance relative to the others; 1 when all are
    /// equally good. Only the ratios matter.
    pub deviation: f64,
}

#[derive(Clone, Debug)]
pub struct ScaleEstimate {
    /// True length per length in the reconstruction.
    pub scale: f64,
    /// One standard deviation of the scale, from how well the distances agree.
    /// None for a single distance: nothing checks it then.
    pub standard_error: Option<f64>,
    /// Scaled length minus true length, in the true unit, in input order.
    pub residuals: Vec<f64>,
    pub rms_residual: f64,
    /// Entry that disagrees with all others, which agree at least five times
    /// better among themselves (eleven times for four distances): likely a
    /// wrong mark or a typing mistake. Needs four distances or more. About one
    /// clean set in a hundred is named by chance for four or five distances,
    /// and fewer for more.
    pub suspect: Option<usize>,
}

fn check_points(points: impl IntoIterator<Item = V3>) -> Result<()> {
    if points
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 1e12)
    {
        return Err(crate::error(
            "Coordinates must be finite and at most 1e12 in magnitude",
        ));
    }
    Ok(())
}

/// Scale from one or more known distances, weighted least squares.
pub fn scale_from_distances(known: &[KnownDistance]) -> Result<ScaleEstimate> {
    if known.is_empty() || known.len() > MAX_MARKS {
        return Err(crate::error(format!(
            "Scale needs 1 to {MAX_MARKS} known distances"
        )));
    }
    check_points(known.iter().flat_map(|k| [k.from, k.to]))?;
    if known.iter().any(|k| {
        !(k.distance.is_finite() && k.distance > 0. && k.deviation.is_finite() && k.deviation > 0.)
            || norm(sub(k.to, k.from)) <= 0.
    }) {
        return Err(crate::error(
            "Known distances and their deviations must be positive, between different points",
        ));
    }
    let rows: Vec<[f64; 3]> = known
        .iter()
        .map(|k| [norm(sub(k.to, k.from)), k.distance, k.deviation])
        .collect();
    let solve = |skip: usize| {
        let (mut top, mut bottom) = (0., 0.);
        let kept = || rows.iter().enumerate().filter(move |r| r.0 != skip);
        for (_, [length, distance, deviation]) in kept() {
            let w = 1. / (deviation * deviation);
            top += w * length * distance;
            bottom += w * length * length;
        }
        let scale = top / bottom;
        let sum: f64 = kept()
            .map(|(_, [l, d, s])| ((scale * l - d) / s).powi(2))
            .sum();
        (scale, sum, bottom)
    };
    let n = rows.len();
    let (scale, sum, bottom) = solve(usize::MAX);
    let residuals: Vec<f64> = rows.iter().map(|[l, d, _]| scale * l - d).collect();
    let typical = rows.iter().map(|r| r[1] / r[2]).sum::<f64>() / n as f64;
    // Variance per degree of freedom with and without each entry. Three or
    // four distances often agree by luck, so few entries need a larger ratio:
    // these values keep false alarms at one in a hundred for normal noise.
    let ratio = match n {
        4 => 133.,
        5 => 27.,
        _ => 25.,
    };
    let suspect = (4..=1000)
        .contains(&n)
        .then(|| {
            let all = sum / (n - 1) as f64;
            (0..n)
                .map(|i| (solve(i).1 / (n - 2) as f64, i))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|&(rest, _)| all > ratio * rest && all.sqrt() > 1e-9 * typical)
                .map(|(_, i)| i)
        })
        .flatten();
    Ok(ScaleEstimate {
        scale,
        standard_error: (n > 1).then(|| (sum / (n - 1) as f64 / bottom).sqrt()),
        rms_residual: (residuals.iter().map(|r| r * r).sum::<f64>() / n as f64).sqrt(),
        residuals,
        suspect,
    })
}

#[derive(Clone, Debug)]
pub struct PointFit {
    pub transform: Similarity,
    /// Distance left at each point, in the unit of the targets.
    pub residuals: Vec<f64>,
    pub rms_residual: f64,
    /// One standard deviation of the scale; None without a scale fit or
    /// without spare points.
    pub scale_error: Option<f64>,
}

/// Pose (and scale) that moves marked points onto known coordinates.
pub fn fit_points(source: &[V3], target: &[V3], with_scale: bool) -> Result<PointFit> {
    let n = source.len();
    if n != target.len() || !(3..=MAX_MARKS).contains(&n) {
        return Err(crate::error(format!(
            "A pose needs 3 to {MAX_MARKS} points with as many targets"
        )));
    }
    check_points(source.iter().chain(target).copied())?;
    // Centred points of unit size keep the solver away from its absolute
    // thresholds whatever the unit is.
    let normalized = |points: &[V3]| -> Result<(V3, f64, Vec<V3>)> {
        let center = scale(
            points.iter().fold([0.; 3], |s, &p| add(s, p)),
            1. / n as f64,
        );
        let centred: Vec<V3> = points.iter().map(|&p| sub(p, center)).collect();
        let size = (centred.iter().map(|&p| dot(p, p)).sum::<f64>() / n as f64).sqrt();
        let unit: Vec<V3> = centred.iter().map(|&p| scale(p, 1. / size)).collect();
        // Points on one line leave the turn around it open.
        let mut a = [[0.; 3]; 3];
        for p in &unit {
            for i in 0..3 {
                for j in 0..3 {
                    a[i][j] += p[i] * p[j] / n as f64;
                }
            }
        }
        let (mut values, _) = eigen(a);
        values.sort_by(f64::total_cmp);
        if size.is_nan() || size <= 0. || values[1].is_nan() || values[1] < 1e-6 {
            return Err(crate::error(
                "Points of a pose must not coincide or lie on one line",
            ));
        }
        Ok((center, size, unit))
    };
    let (from, a, p) = normalized(source)?;
    let (to, b, q) = normalized(target)?;
    let rotation = rigid_transform(&p, &q)?.rotation;
    let grow = if with_scale {
        let along: f64 = p
            .iter()
            .zip(&q)
            .map(|(&p, &q)| dot(mv(rotation, p), q))
            .sum();
        along / n as f64 * b / a
    } else {
        1.
    };
    if grow.is_nan() || grow <= 0. {
        return Err(crate::error(
            "The points do not correspond to their targets",
        ));
    }
    let transform = Similarity {
        scale: grow,
        rotation,
        translation: sub(to, scale(mv(rotation, from), grow)),
    };
    let residuals: Vec<f64> = source
        .iter()
        .zip(target)
        .map(|(&p, &q)| norm(sub(transform.apply(p), q)))
        .collect();
    let sum: f64 = residuals.iter().map(|r| r * r).sum();
    Ok(PointFit {
        transform,
        rms_residual: (sum / n as f64).sqrt(),
        residuals,
        scale_error: with_scale.then(|| (sum / (3 * n - 7) as f64 / n as f64).sqrt() / a),
    })
}

/// What [`compare_to_reference`] may change before it measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitMode {
    /// Only the given start pose; identity when there is none.
    None,
    Rigid,
    Similarity,
}

#[derive(Clone, Debug)]
pub struct CompareOptions {
    pub fit: FitMode,
    /// Known or estimated pose, for instance from [`fit_points`]. Without it a
    /// fit starts from size and principal axes; a surface that covers only a
    /// part of the reference then never counts as [`FitStatus::Reliable`].
    pub start: Option<Similarity>,
    /// Steps of the final fit, at most 1000.
    pub max_iterations: usize,
    /// Turned starts, 0 to 59, tried besides the given one, to find a better
    /// pose and to notice shapes that fit in several ways. Unless it is zero,
    /// shifted and resized copies of the best pose are tried as well.
    pub search_starts: usize,
    /// The scale stays within this factor of the start, 1 to 10.
    pub scale_range: f64,
    /// Largest [`FitReport::inlier_rms`] of a good fit, relative to the diagonal
    /// of the reference. Choose it well below the thinnest wall of the part.
    pub acceptable_rms: f64,
    /// Largest [`FitReport::outlier_share`] of a good fit, 0 to 0.5.
    pub acceptable_outliers: f64,
    /// Points spread over each surface for the measurement, and for the fit.
    pub samples: usize,
    pub fit_samples: usize,
    /// For the counts within tolerance; infinity counts everything.
    pub tolerance: f64,
}
impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            fit: FitMode::Similarity,
            start: None,
            max_iterations: 100,
            search_starts: 59,
            scale_range: 2.,
            acceptable_rms: 0.01,
            acceptable_outliers: 0.05,
            samples: 20_000,
            fit_samples: 4_000,
            tolerance: f64::INFINITY,
        }
    }
}

/// How far a fitted pose can be trusted. Only `Reliable` is a success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitStatus {
    /// No fit was asked for.
    NotFitted,
    /// Converged, and no other tried pose fits about as well. Besides, the
    /// surface covers the whole reference or the pose stayed close to the given
    /// start.
    Reliable,
    /// Converged to small distances, but the pose may still be wrong: either
    /// not all turned starts were tried, or parts of the reference have no
    /// surface near them ([`FitReport::missing_share`]) and no given start
    /// confirms the pose. A partial scan can lie well on a wrong side of the
    /// part, so give a start from [`fit_points`] for it.
    Unchecked,
    /// The shape fits in several ways or can slide along itself. The distances
    /// are right, the pose is one of many.
    Ambiguous,
    /// Converged to a pose that leaves large distances or many outliers.
    Poor,
    /// The scale ran into [`CompareOptions::scale_range`].
    ScaleAtLimit,
    /// The iteration limit ended the fit.
    NotConverged,
}

#[derive(Clone, Debug)]
pub struct FitReport {
    pub status: FitStatus,
    pub transform: Similarity,
    pub iterations: usize,
    /// RMS distance of the fitted points.
    pub rms: f64,
    /// The same without outliers, and the share of the points that are
    /// outliers: farther away than 4.5 typical distances and than 1 % of the
    /// diagonal of the reference. Floating pieces and a scanned table show
    /// here. NaN without a fit.
    pub inlier_rms: f64,
    pub outlier_share: f64,
    /// Share of the reference area with no surface near it, measured against
    /// the quality of the fit. NaN without a fit.
    pub missing_share: f64,
    /// Turns, shifts or scale changes that hardly change any distance, such as
    /// the turn of a cylinder around its axis.
    pub free_motions: usize,
    /// Clearly different poses found that fit about as well.
    pub other_poses: usize,
    /// False when a turned start led to a clearly better pose than the given one.
    pub kept_start: bool,
}

#[derive(Clone, Debug)]
pub struct Deviation {
    /// Unsigned point-to-triangle distances of evenly spread points. The
    /// maximum also covers every vertex.
    pub distances: DistanceSummary,
    pub rms: f64,
    /// Mean signed distance, positive on the side the target's triangles face.
    pub bias: f64,
}

#[derive(Clone, Debug)]
pub struct SurfaceComparison {
    pub fit: FitReport,
    /// Accuracy; positive bias means the surface lies outside the reference.
    pub surface_to_reference: Deviation,
    /// Completeness: reference parts the surface lacks have large distances.
    pub reference_to_surface: Deviation,
}

#[derive(Clone, Copy, Debug)]
pub struct Mesh<'a> {
    pub positions: &'a [V3],
    pub triangles: &'a [[u32; 3]],
}
impl Mesh<'_> {
    fn validate(&self, name: &str) -> Result<()> {
        if self.triangles.is_empty() || self.positions.is_empty() {
            return Err(crate::error(format!("The {name} mesh is empty")));
        }
        if self.triangles.len() > MAX_MESH_TRIANGLES || self.positions.len() > MAX_MESH_VERTICES {
            return Err(crate::error(format!(
                "The {name} mesh exceeds the limit of {MAX_MESH_TRIANGLES} triangles or {MAX_MESH_VERTICES} vertices"
            )));
        }
        let n = self.positions.len();
        if self.triangles.iter().flatten().any(|&i| i as usize >= n) {
            return Err(crate::error(format!("The {name} mesh has a wrong index")));
        }
        check_points(self.positions.iter().copied())
    }
}

fn validate(options: &CompareOptions) -> Result<()> {
    let within = |v: f64, low: f64, high: f64| v.is_finite() && (low..=high).contains(&v);
    if !(1..=1000).contains(&options.max_iterations)
        || options.search_starts > 59
        || !within(options.scale_range, 1., 10.)
        || !within(options.acceptable_rms, 1e-9, 1.)
        || !within(options.acceptable_outliers, 0., 0.5)
        || !(100..=MAX_SAMPLES).contains(&options.samples)
        || !(100..=100_000).contains(&options.fit_samples)
        || options.tolerance.is_nan()
        || options.tolerance <= 0.
    {
        return Err(crate::error("Invalid comparison options"));
    }
    options.start.map_or(Ok(()), |s| s.validate())
}

/// A mesh as seen after a motion. Corners are computed when needed, which
/// saves a second copy of a large mesh.
struct Placed<'a> {
    mesh: Mesh<'a>,
    place: Similarity,
}
impl Placed<'_> {
    fn len(&self) -> usize {
        self.mesh.triangles.len()
    }
    fn corners(&self, t: usize) -> [V3; 3] {
        self.mesh.triangles[t].map(|i| self.place.apply(self.mesh.positions[i as usize]))
    }
    fn spread(&self, count: usize) -> Vec<V3> {
        let all = area_samples::spread(self.len(), |t| self.corners(t), count);
        all.into_iter().map(|p| p.0).collect()
    }
}

/// Motion that gives a mesh size one around the origin. Tolerances then hold
/// in any unit, and an unused or stray vertex does not change them.
fn unit_frame(mesh: &Mesh) -> Result<Similarity> {
    let corners = |t: usize| mesh.triangles[t].map(|i| mesh.positions[i as usize]);
    let (center, size) = area_samples::extent(mesh.triangles.len(), corners)
        .ok_or_else(|| crate::error("The mesh has no triangle with an area"))?;
    Ok(Similarity {
        scale: 1. / size,
        rotation: ID,
        translation: scale(center, -1. / size),
    })
}

/// Distances of `mesh` to the index, in the unit that is `unit` long in the
/// common frame, and the share of the area farther away than `reach`.
fn deviation(
    mesh: &Placed,
    index: &MeshIndex,
    unit: f64,
    reach: f64,
    options: &CompareOptions,
    watch: &mut Watch,
) -> Result<(Deviation, f64)> {
    let points = mesh.spread(options.samples);
    let positions = mesh.mesh.positions;
    watch.stage("metrology-distance", points.len() + positions.len())?;
    let mut values = Vec::with_capacity(points.len());
    let (mut squares, mut signed, mut far) = (0., 0., 0usize);
    for (i, &p) in points.iter().enumerate() {
        watch.done = i;
        let hit = index.closest(p, watch)?;
        far += usize::from(hit.distance > reach);
        let distance = hit.distance / unit;
        squares += distance * distance;
        signed += hit.signed / unit;
        values.push(distance);
    }
    let mut used = vec![false; positions.len()];
    for &i in mesh.mesh.triangles.iter().flatten() {
        used[i as usize] = true;
    }
    let mut highest = 0f64;
    for (i, &p) in positions.iter().enumerate().filter(|&(i, _)| used[i]) {
        watch.done = points.len() + i;
        highest = highest.max(index.closest(mesh.place.apply(p), watch)?.distance);
    }
    let n = values.len() as f64;
    let mut distances = summarize(values, options.tolerance);
    distances.maximum = distances.maximum.max(highest / unit);
    let result = Deviation {
        distances,
        rms: (squares / n).sqrt(),
        bias: signed / n,
    };
    Ok((result, far as f64 / n))
}

/// Distances between a surface and a reference mesh, both ways, after the fit
/// asked for. Look at [`FitReport::status`] before using the numbers.
pub fn compare_to_reference(
    surface: Mesh,
    reference: Mesh,
    options: &CompareOptions,
    mut progress: impl FnMut(&str, usize, usize) -> bool,
) -> Result<SurfaceComparison> {
    validate(options)?;
    surface.validate("surface")?;
    reference.validate("reference")?;
    let watch = &mut Watch {
        progress: &mut progress,
        stage: "metrology",
        done: 0,
        total: 1,
        visits: 0,
        pending: 0,
    };
    watch.report()?;
    // The common frame: the reference with size one. The surface has its own
    // frame for the fit, because its unit may be anything.
    let common = unit_frame(&reference)?;
    let own = unit_frame(&surface)?;
    let reference = Placed {
        mesh: reference,
        place: common,
    };
    let target = MeshIndex::new(&reference, watch)?;
    // From a pose between the given units to one between the frames, and back.
    let inward = |pose: &Similarity| own.inverse().then(pose).then(&common);
    let outward = |pose: &Similarity| own.then(pose).then(&common.inverse());
    let fit: Option<Fit> = if options.fit == FitMode::None {
        None
    } else {
        let placed = Placed {
            mesh: surface,
            place: own,
        };
        let points = placed.spread(options.fit_samples);
        let start = options.start.as_ref().map_or_else(
            || {
                let other = reference.spread(points.len());
                let mut pose = align::guess(&points, &other);
                if options.fit == FitMode::Rigid {
                    pose = align::rescaled(&points, &pose, common.scale / own.scale);
                }
                pose
            },
            inward,
        );
        Some(align::align(&points, &target, start, options, watch)?)
    };
    let transform = match &fit {
        Some(fit) => outward(&fit.pose),
        None => options.start.unwrap_or_default(),
    };
    for &p in surface.positions {
        check_points([transform.apply(p)])?;
    }
    let placed = Placed {
        mesh: surface,
        place: transform.then(&common),
    };
    let unit = common.scale;
    let reach = fit.as_ref().map_or(f64::INFINITY, Fit::reach);
    let (surface_to_reference, _) =
        deviation(&placed, &target, unit, f64::INFINITY, options, watch)?;
    drop(target);
    let own_index = MeshIndex::new(&placed, watch)?;
    let (reference_to_surface, missing) =
        deviation(&reference, &own_index, unit, reach, options, watch)?;
    let fit = match fit {
        Some(fit) => fit.report(transform, unit, missing),
        None => FitReport {
            status: FitStatus::NotFitted,
            transform,
            iterations: 0,
            rms: surface_to_reference.rms,
            inlier_rms: f64::NAN,
            outlier_share: f64::NAN,
            missing_share: f64::NAN,
            free_motions: 0,
            other_poses: 0,
            kept_start: true,
        },
    };
    Ok(SurfaceComparison {
        fit,
        surface_to_reference,
        reference_to_surface,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_work_limit_is_named() {
        let mut calls = 0;
        let mut progress = |_: &str, _: usize, _: usize| {
            calls += 1;
            true
        };
        let mut watch = Watch {
            progress: &mut progress,
            stage: "test",
            done: 0,
            total: 1,
            visits: 0,
            pending: 0,
        };
        for _ in 0..10 {
            watch.spend(REPORT_EVERY / 4).unwrap();
        }
        let error = watch.spend(MAX_COMPARISON_VISITS).unwrap_err();
        let limit = MAX_COMPARISON_VISITS.to_string();
        assert!(error.message.contains(&limit), "{}", error.message);
        assert_eq!(calls, 2);
    }
}
