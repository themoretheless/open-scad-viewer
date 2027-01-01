//! Bounded alignment of a surface to a reference mesh, and an honest account
//! of how far the result can be trusted.
//!
//! The reference has size one here, so every length is a share of its diagonal.
use super::{CompareOptions, FitMode, FitReport, FitStatus, Similarity, Watch, index::MeshIndex};
use crate::{Result, area_samples, math::*};

/// Points and steps of the search over start poses.
const COARSE_POINTS: usize = 400;
const COARSE_STEPS: usize = 40;
const HALVINGS: usize = 8;
/// Least damping of the normal equations; raised in steps up to one.
const DAMPING: f64 = 1e-8;
/// A motion counts as unconstrained when the distances follow it by less than
/// the square root of this share.
const WEAK: f64 = 3e-3;
/// Poses are the same when points move by less than this.
const SAME_POSE: f64 = 0.03;
/// Residuals below this do not tell two poses apart.
const INDISTINCT: f64 = 2e-4;
/// Points closer than this are never outliers.
const LEAST_KNEE: f64 = 0.01;
/// Shifts and sizes of the best pose that are tried again. A thin or partial
/// shape often settles one wall thickness away from the right place.
const SHIFTS: [f64; 4] = [0.035, -0.035, 0.1, -0.1];
const SIZES: [f64; 4] = [0.9, 1.1, 0.75, 1.3];
const NUDGE_ROUNDS: usize = 3;
/// A given start confirms a pose at most this far away.
const NEAR_START: f64 = 0.1;
/// Parts of the reference farther from the surface than this, or than three
/// times the fitted distances, are missing in the surface.
const LEAST_REACH: f64 = 2e-3;
/// Larger missing parts make a pose without a start doubtful.
const MISSING: f64 = 0.02;

struct Pose {
    transform: Similarity,
    /// Unsigned distances of all points.
    distances: Vec<f64>,
    steps: usize,
    converged: bool,
    weak: usize,
    at_limit: bool,
}

/// Distances of all points under a pose.
struct State {
    moved: Vec<V3>,
    signed: Vec<f64>,
    gradient: Vec<V3>,
}
impl State {
    fn new(points: &[V3], pose: &Similarity, index: &MeshIndex, watch: &mut Watch) -> Result<Self> {
        let n = points.len();
        let mut state = Self {
            moved: Vec::with_capacity(n),
            signed: Vec::with_capacity(n),
            gradient: Vec::with_capacity(n),
        };
        for &p in points {
            let p = pose.apply(p);
            let hit = index.closest(p, watch)?;
            state.moved.push(p);
            state.signed.push(hit.signed);
            state.gradient.push(hit.gradient);
        }
        Ok(state)
    }
    fn distances(&self) -> Vec<f64> {
        self.signed.iter().map(|d| d.abs()).collect()
    }
    /// Larger distances count linearly, not squared.
    fn knee(&self) -> f64 {
        typical(self.distances()).max(1e-300)
    }
    fn cost(&self, knee: f64) -> f64 {
        self.signed
            .iter()
            .map(|d| {
                let d = d.abs();
                if d <= knee {
                    d * d
                } else {
                    2. * knee * d - knee * knee
                }
            })
            .sum::<f64>()
            / self.signed.len() as f64
    }
}

/// Three standard deviations as the median tells them, blind to outliers.
fn typical(mut distances: Vec<f64>) -> f64 {
    let middle = distances.len() / 2;
    4.5 * *distances.select_nth_unstable_by(middle, f64::total_cmp).1
}

fn rms(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = values.fold((0., 0.), |(s, n), v| (s + v * v, n + 1.));
    (sum / f64::max(n, 1.)).sqrt()
}

struct Problem<'a> {
    points: &'a [V3],
    index: &'a MeshIndex,
    with_scale: bool,
    /// Lowest and highest allowed scale.
    limits: [f64; 2],
}

impl Problem<'_> {
    /// Gauss-Newton on the point-to-surface distances with step halving.
    fn refine(&self, start: Similarity, steps: usize, watch: &mut Watch) -> Result<Pose> {
        let mut transform = start;
        let mut state = State::new(self.points, &transform, self.index, watch)?;
        let mut pose = Pose {
            transform,
            distances: Vec::new(),
            steps: 0,
            converged: false,
            weak: 0,
            at_limit: false,
        };
        let mut damping = DAMPING;
        while pose.steps < steps {
            pose.steps += 1;
            let knee = state.knee();
            let center = scale(
                state.moved.iter().fold([0.; 3], |s, &p| add(s, p)),
                1. / state.moved.len() as f64,
            );
            let radius = (state
                .moved
                .iter()
                .map(|&p| dot(sub(p, center), sub(p, center)))
                .sum::<f64>()
                / state.moved.len() as f64)
                .sqrt();
            if radius.is_nan() || radius <= 0. {
                break;
            }
            let (mut step, weak) =
                self.step(&state, center, radius, knee, damping, self.with_scale);
            pose.weak = weak;
            // A scale held at its bound must not spoil the other motions.
            let held = (step[6] > 0. && transform.scale >= self.limits[1])
                || (step[6] < 0. && transform.scale <= self.limits[0]);
            if held {
                (step, _) = self.step(&state, center, radius, knee, damping, false);
            }
            let length = step.iter().map(|v| v * v).sum::<f64>().sqrt();
            if length < 1e-10 {
                pose.converged = true;
                break;
            }
            let mut share = (0.5 / length).min(1.);
            let before = state.cost(knee);
            let mut accepted = None;
            for _ in 0..HALVINGS {
                let next = self.moved(&transform, &step, share, center, radius);
                let candidate = State::new(self.points, &next, self.index, watch)?;
                if candidate.cost(knee) < before {
                    accepted = Some((next, candidate));
                    break;
                }
                share *= 0.5;
            }
            // No shorter step helps. First hold back the motions the distances
            // hardly constrain; when even that fails, this is a minimum.
            let Some((next, candidate)) = accepted else {
                if damping >= 1. {
                    pose.converged = true;
                    break;
                }
                damping *= 100.;
                continue;
            };
            damping = DAMPING;
            let gain = before - candidate.cost(knee);
            transform = next;
            state = candidate;
            if gain <= 1e-6 * before || length * share < 1e-9 {
                pose.converged = true;
                break;
            }
        }
        pose.transform = transform;
        pose.distances = state.distances();
        pose.at_limit = self.with_scale
            && self.limits[0] < self.limits[1]
            && (transform.scale <= self.limits[0] || transform.scale >= self.limits[1]);
        Ok(pose)
    }

    /// Damped Gauss-Newton step over three turns, three shifts and the scale,
    /// all in units of the radius, and the number of unconstrained motions.
    fn step(
        &self,
        state: &State,
        center: V3,
        radius: f64,
        knee: f64,
        damping: f64,
        with_scale: bool,
    ) -> ([f64; 7], usize) {
        let mut a = [[0.; 7]; 7];
        let mut b = [0.; 7];
        let mut total = 0.;
        for ((&p, &d), &n) in state.moved.iter().zip(&state.signed).zip(&state.gradient) {
            let w = if d.abs() > knee { knee / d.abs() } else { 1. };
            let arm = scale(sub(p, center), 1. / radius);
            let turn = cross(arm, n);
            let swell = if with_scale { dot(arm, n) } else { 0. };
            let row = [turn[0], turn[1], turn[2], n[0], n[1], n[2], swell];
            for i in 0..7 {
                b[i] += w * row[i] * d / radius;
                for j in 0..7 {
                    a[i][j] += w * row[i] * row[j];
                }
            }
            total += w;
        }
        for i in 0..7 {
            b[i] /= total;
            for v in &mut a[i] {
                *v /= total;
            }
        }
        if !with_scale {
            a[6][6] = 1.;
        }
        let (values, vectors) = eigen(a);
        let mut step = [0.; 7];
        for k in 0..7 {
            let along: f64 = (0..7).map(|i| vectors[i][k] * b[i]).sum();
            for i in 0..7 {
                step[i] -= vectors[i][k] * along / (values[k].max(0.) + damping);
            }
        }
        (step, values.iter().filter(|&&v| v < WEAK).count())
    }

    fn moved(
        &self,
        from: &Similarity,
        step: &[f64; 7],
        share: f64,
        center: V3,
        radius: f64,
    ) -> Similarity {
        let s = step.map(|v| v * share);
        let turn = rotation([s[0], s[1], s[2]]);
        let wanted = from.scale * s[6].exp();
        let scale_to = wanted.clamp(self.limits[0], self.limits[1]);
        let grow = scale_to / from.scale;
        let shift = scale([s[3], s[4], s[5]], radius);
        // y -> center + shift + grow * turn * (y - center)
        Similarity {
            scale: scale_to,
            rotation: orthonormal(mm(turn, from.rotation)),
            translation: add(
                add(center, shift),
                scale(mv(turn, sub(from.translation, center)), grow),
            ),
        }
    }
    fn distance(&self, a: &Similarity, b: &Similarity) -> f64 {
        (self
            .points
            .iter()
            .map(|&p| {
                let d = sub(a.apply(p), b.apply(p));
                dot(d, d)
            })
            .sum::<f64>()
            / self.points.len() as f64)
            .sqrt()
    }
}

/// Remove the drift of many multiplied rotations.
fn orthonormal(r: M3) -> M3 {
    let x = unit(r[0]);
    let z = unit(cross(x, r[1]));
    [x, cross(z, x), z]
}

/// The 60 rotations of an icosahedron, identity first: an even cover of all
/// directions that includes the half and third turns of common shapes.
fn rotations() -> Vec<M3> {
    let golden = (1. + 5f64.sqrt()) / 2.;
    let mut all: Vec<[f64; 4]> = Vec::new();
    let mut put = |q: [f64; 4]| {
        // A rotation and its negative quaternion are the same turn.
        let same = |p: &[f64; 4]| (0..4).map(|k| p[k] * q[k]).sum::<f64>().abs() > 1. - 1e-9;
        if !all.iter().any(same) {
            all.push(q);
        }
    };
    for k in 0..4 {
        put(std::array::from_fn(|i| f64::from(u8::from(i == k))));
    }
    let signs = |i: usize, k: usize| if i >> k & 1 == 1 { -0.5 } else { 0.5 };
    for i in 0..16 {
        put(std::array::from_fn(|k| signs(i, k)));
    }
    let base = [golden, 1., 1. / golden, 0.];
    for (a, b, c, d) in [
        (0, 1, 2, 3),
        (0, 2, 3, 1),
        (0, 3, 1, 2),
        (1, 0, 3, 2),
        (1, 2, 0, 3),
        (1, 3, 2, 0),
        (2, 0, 1, 3),
        (2, 1, 3, 0),
        (2, 3, 0, 1),
        (3, 0, 2, 1),
        (3, 1, 0, 2),
        (3, 2, 1, 0),
    ] {
        for i in 0..8 {
            let mut q = [0.; 4];
            for (k, slot) in [a, b, c, d].into_iter().enumerate() {
                q[slot] = base[k] * signs(i, k);
            }
            put(q);
        }
    }
    all.into_iter()
        .map(|[w, x, y, z]| {
            [
                [
                    1. - 2. * (y * y + z * z),
                    2. * (x * y - w * z),
                    2. * (x * z + w * y),
                ],
                [
                    2. * (x * y + w * z),
                    1. - 2. * (x * x + z * z),
                    2. * (y * z - w * x),
                ],
                [
                    2. * (x * z - w * y),
                    2. * (y * z + w * x),
                    1. - 2. * (x * x + y * y),
                ],
            ]
        })
        .collect()
}

/// Centre, mean radius and principal axes (as rows) of points on a surface,
/// without the few that float far away.
fn frame(points: &[V3]) -> (V3, f64, M3) {
    let (center, limit) = area_samples::core(points, 3.);
    let kept = || points.iter().filter(|&&p| norm(sub(p, center)) <= limit);
    let n = kept().count().max(1) as f64;
    let mut a = [[0.; 3]; 3];
    for &p in kept() {
        let d = sub(p, center);
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += d[i] * d[j] / n;
            }
        }
    }
    let radius = (a[0][0] + a[1][1] + a[2][2]).sqrt();
    let (values, vectors) = eigen(a);
    let mut order = [0, 1, 2];
    order.sort_by(|&i, &j| values[j].total_cmp(&values[i]).then(i.cmp(&j)));
    let axes = tr(vectors);
    let (x, y) = (unit(axes[order[0]]), unit(axes[order[1]]));
    (center, radius, [x, y, cross(x, y)])
}

/// Pose guessed from size and principal axes alone.
pub(super) fn guess(surface: &[V3], reference: &[V3]) -> Similarity {
    let (from, r, a) = frame(surface);
    let (to, s, b) = frame(reference);
    let grow = if r > 0. { s / r } else { 1. };
    let rotation = mm(tr(b), a);
    Similarity {
        scale: grow,
        rotation,
        translation: sub(to, scale(mv(rotation, from), grow)),
    }
}

/// The same pose with another scale; the middle of the points stays in place.
pub(super) fn rescaled(points: &[V3], pose: &Similarity, to: f64) -> Similarity {
    let (middle, _) = area_samples::core(points, 3.);
    let turned = mv(pose.rotation, middle);
    Similarity {
        scale: to,
        rotation: pose.rotation,
        translation: add(pose.translation, scale(turned, pose.scale - to)),
    }
}

/// Result of [`align`], in the common frame.
pub(super) struct Fit {
    pub pose: Similarity,
    status: FitStatus,
    /// The given start already stood close to the pose.
    confirmed: bool,
    steps: usize,
    rms: f64,
    inlier_rms: f64,
    outlier_share: f64,
    free_motions: usize,
    other_poses: usize,
    kept_start: bool,
}
impl Fit {
    /// Distance at which a part of the reference counts as missing.
    pub fn reach(&self) -> f64 {
        (3. * self.inlier_rms).max(LEAST_REACH)
    }
    /// `missing` is the share of the reference beyond [`Fit::reach`]. Small
    /// distances of an incomplete surface do not prove the pose: the pose that
    /// is right may simply not have been among the tried ones.
    pub fn report(self, transform: Similarity, unit: f64, missing: f64) -> FitReport {
        let doubtful = missing > MISSING && !self.confirmed;
        FitReport {
            status: if doubtful && self.status == FitStatus::Reliable {
                FitStatus::Unchecked
            } else {
                self.status
            },
            transform,
            iterations: self.steps,
            rms: self.rms / unit,
            inlier_rms: self.inlier_rms / unit,
            outlier_share: self.outlier_share,
            missing_share: missing,
            free_motions: self.free_motions,
            other_poses: self.other_poses,
            kept_start: self.kept_start,
        }
    }
}

/// Compares poses by distances cut at one common knee. Outliers then cost the
/// same everywhere, and floating pieces cannot drown the real differences.
struct Judge {
    knee: f64,
    scale: f64,
}
impl Judge {
    /// A shrunken pose has small distances for free, so compare per scale.
    fn even(&self, pose: &Pose) -> f64 {
        self.scale / pose.transform.scale
    }
    fn new(found: &[Pose], scale: f64) -> Self {
        let mut judge = Self { knee: 0., scale };
        let least = found
            .iter()
            .map(|p| typical(p.distances.clone()) * judge.even(p))
            .fold(f64::INFINITY, f64::min);
        judge.knee = least.max(LEAST_KNEE);
        judge
    }
    fn quality(&self, pose: &Pose) -> f64 {
        let even = self.even(pose);
        rms(pose.distances.iter().map(|d| (d * even).min(self.knee)))
    }
    fn best(&self, found: &[Pose]) -> usize {
        (0..found.len()).fold(0, |b, i| {
            if self.quality(&found[i]) < self.quality(&found[b]) {
                i
            } else {
                b
            }
        })
    }
}

/// Shifted and resized copies of a pose.
fn nudges(points: &[V3], pose: &Similarity, with_scale: bool) -> Vec<Similarity> {
    let (_, _, axes) = frame(points);
    let mut result = Vec::new();
    for axis in axes {
        let along = mv(pose.rotation, axis);
        for shift in SHIFTS {
            result.push(Similarity {
                translation: add(pose.translation, scale(along, shift)),
                ..*pose
            });
        }
    }
    if with_scale {
        result.extend(SIZES.map(|s| rescaled(points, pose, pose.scale * s)));
    }
    result
}

/// All poses the coarse search settles in; the first belongs to the start.
fn search(
    coarse: &Problem,
    start: &Similarity,
    tries: usize,
    watch: &mut Watch,
) -> Result<Vec<Pose>> {
    let middle = start.apply(frame(coarse.points).0);
    let mut found = Vec::with_capacity(tries);
    for &turn in rotations().iter().take(tries) {
        watch.at(found.len())?;
        let turned = Similarity {
            scale: start.scale,
            rotation: mm(turn, start.rotation),
            translation: add(middle, mv(turn, sub(start.translation, middle))),
        };
        found.push(coarse.refine(turned, COARSE_STEPS, watch)?);
    }
    for _ in 0..if tries > 1 { NUDGE_ROUNDS } else { 0 } {
        let judge = Judge::new(&found, start.scale);
        let best = &found[judge.best(&found)];
        let before = judge.quality(best);
        let more = nudges(coarse.points, &best.transform, coarse.with_scale);
        for pose in more {
            watch.at(found.len())?;
            found.push(coarse.refine(pose, COARSE_STEPS, watch)?);
        }
        let judge = Judge::new(&found, start.scale);
        if judge.quality(&found[judge.best(&found)]) > 0.9 * before - INDISTINCT {
            break;
        }
    }
    Ok(found)
}

pub(super) fn align(
    points: &[V3],
    index: &MeshIndex,
    start: Similarity,
    options: &CompareOptions,
    watch: &mut Watch,
) -> Result<Fit> {
    let limits = [
        start.scale / options.scale_range,
        start.scale * options.scale_range,
    ];
    let full = Problem {
        points,
        index,
        with_scale: options.fit == FitMode::Similarity,
        limits,
    };
    // Every k-th point of the even pattern is itself an even pattern.
    let stride = points.len().div_ceil(COARSE_POINTS).max(1);
    let few: Vec<V3> = points.iter().copied().step_by(stride).collect();
    let coarse = Problem {
        points: &few,
        ..full
    };
    let tries = options.search_starts + 1;
    let most = tries + NUDGE_ROUNDS * (3 * SHIFTS.len() + SIZES.len()) + 1;
    watch.stage("metrology-align", most)?;
    let found = search(&coarse, &start, tries, watch)?;
    watch.at(most - 1)?;
    let judge = Judge::new(&found, start.scale);
    let best = judge.best(&found);
    let own = judge.quality(&found[0]) <= 1.1 * judge.quality(&found[best]) + INDISTINCT;
    let chosen = &found[if own { 0 } else { best }];
    let pose = full.refine(chosen.transform, options.max_iterations, watch)?;
    let bound = 1.2 * judge.quality(chosen).max(judge.quality(&pose)) + INDISTINCT;
    let mut others: Vec<&Pose> = Vec::new();
    for other in &found {
        let apart = |p: &Similarity| coarse.distance(p, &other.transform) > SAME_POSE;
        if judge.quality(other) <= bound
            && apart(&pose.transform)
            && others.iter().all(|p| apart(&p.transform))
        {
            others.push(other);
        }
    }
    let knee = typical(pose.distances.clone()).max(LEAST_KNEE);
    let inliers = || pose.distances.iter().copied().filter(|&d| d <= knee);
    let inlier_rms = rms(inliers());
    let all = pose.distances.len();
    let outlier_share = (all - inliers().count()) as f64 / all as f64;
    let status = if !pose.converged {
        FitStatus::NotConverged
    } else if pose.at_limit {
        FitStatus::ScaleAtLimit
    } else if inlier_rms > options.acceptable_rms || outlier_share > options.acceptable_outliers {
        FitStatus::Poor
    } else if pose.weak > 0 || !others.is_empty() {
        FitStatus::Ambiguous
    } else if options.search_starts < 59 {
        FitStatus::Unchecked
    } else {
        FitStatus::Reliable
    };
    Ok(Fit {
        status,
        confirmed: options.start.is_some()
            && own
            && coarse.distance(&start, &pose.transform) <= NEAR_START,
        steps: chosen.steps + pose.steps,
        rms: rms(pose.distances.iter().copied()),
        inlier_rms,
        outlier_share,
        free_motions: pose.weak,
        other_poses: others.len(),
        kept_start: own,
        pose: pose.transform,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_start_rotations_form_the_icosahedral_group() {
        let all = rotations();
        assert_eq!(all.len(), 60);
        assert_eq!(all[0], ID);
        let close = |a: &M3, b: &M3| (0..3).all(|i| norm(sub(a[i], b[i])) < 1e-9);
        for a in &all {
            assert!(close(&mm(*a, tr(*a)), &ID) && (det(*a) - 1.).abs() < 1e-9);
            for b in all.iter().step_by(7) {
                assert!(all.iter().any(|c| close(c, &mm(*a, *b))));
            }
        }
    }
}
