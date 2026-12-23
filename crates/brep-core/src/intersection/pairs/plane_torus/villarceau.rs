//! The Villarceau pair: the plane through the torus center with `R s = r`.
//!
//! With `m` along `axis x n` and `q` the rising direction of the plane, both
//! circles have radius `R` and centers `+-r m`. The point at angle `t` from
//! `+-m` towards `q` lies at profile angle `t`, and its revolution angle `f`,
//! measured from the same `+-m`, satisfies
//! `tan(f / 2) = sqrt((R - r) / (R + r)) tan(t / 2)`.
//! The arc parameters of a torus patch are Moebius functions of these half
//! tangents, so `u` is a Moebius function of `v` on every patch and the lift
//! is an exact rational quadratic.
//!
//! The circles cross at `+-sqrt(R^2 - r^2) q`, where the plane touches the
//! torus. These points are listed with each component: near them the section
//! is not a regular curve.
use super::oblique::Section;
use super::torus_patch_curve::{TorusCircleSection, circle_components, plane_uv_metric, snap_unit};
use super::*;

/// Denominator of the canonical 90-degree arc at its parameter `x`; the arc
/// angle grows at a rate proportional to its inverse.
fn arc_weight(x: f64) -> f64 {
    let y = 1. - x;
    y * y + std::f64::consts::SQRT_2 * x * y + x * x
}

/// Lift one circle. `start` is the revolution angle at `t = 0` and `turn` the
/// sign of the revolution as `t` grows.
fn lift(
    torus: &CanonicalTorus,
    start: f64,
    turn: f64,
    arcs: &[(f64, f64)],
) -> Vec<TorusPatchCurve> {
    let (major, minor) = (torus.major, torus.minor);
    let k = ((major - minor) / (major + minor)).sqrt();
    let revolution = |t: f64| {
        let (s, c) = (0.5 * t).sin_cos();
        start + turn * 2. * (k * s).atan2(c)
    };
    // Profile and revolution seams, as angles `t` in one turn.
    let mut seams = Vec::with_capacity(8);
    for i in 0..4 {
        let seam = f64::from(i) * QUARTER;
        let (s, c) = (0.5 * (turn * (seam - start)).rem_euclid(TAU)).sin_cos();
        seams.extend([seam, (2. * s.atan2(k * c)).rem_euclid(TAU)]);
    }
    let mut out: Vec<TorusPatchCurve> = Vec::new();
    for &(a, b) in arcs {
        let mut cuts = vec![a, b];
        for seam in &seams {
            let first = a + (seam - a).rem_euclid(TAU);
            cuts.extend([first, first + TAU].into_iter().filter(|t| *t < b));
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() <= 1e-12);
        for pair in cuts.windows(2) {
            let middle = 0.5 * (pair[0] + pair[1]);
            let cell = |angle: f64| (angle / QUARTER).floor();
            let (j, i) = (cell(middle), cell(revolution(middle)));
            // Whole turns of `revolution` may differ between `t` values.
            let local = |angle: f64, cell: f64| {
                let x = (angle - cell * QUARTER + 0.5 * TAU).rem_euclid(TAU) - 0.5 * TAU;
                snap_unit(arc_parameter(x.clamp(0., QUARTER)))
            };
            let [p0, p1] = [pair[0], pair[1]].map(|t| [local(revolution(t), i), local(t, j)]);
            if p1[1] - p0[1] <= 1e-14 {
                continue;
            }
            // For a Moebius `u(v)` with denominators d0, d1 at the ends,
            // (d1 / d0)^2 = u'(0) / u'(1).
            let rate = |t: f64, p: [f64; 2]| {
                arc_weight(p[0]) / (arc_weight(p[1]) * (major + minor * t.cos()))
            };
            let ratio = (rate(pair[0], p0) / rate(pair[1], p1)).sqrt();
            let total = 1. + ratio;
            let arc = Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![
                    p0.to_vec(),
                    vec![
                        (p0[0] + ratio * p1[0]) / total,
                        (ratio * p0[1] + p1[1]) / total,
                    ],
                    p1.to_vec(),
                ],
                weights: vec![1., 0.5 * total, ratio],
                periodic: false,
            };
            let patch = torus.patches[j.rem_euclid(4.) as usize][i.rem_euclid(4.) as usize];
            match out.iter_mut().find(|c| c.patch == patch) {
                Some(share) => share.arcs.push(arc),
                None => out.push(TorusPatchCurve {
                    patch,
                    arcs: vec![arc],
                }),
            }
        }
    }
    out
}

/// Whether the plane is the Villarceau plane at pure rounding scale.
pub(super) fn recognized(s: &Section<'_>, height: f64, angular_snap: f64) -> bool {
    height <= s.band
        && (s.torus.major * s.tilt - s.torus.minor).abs() <= s.band + angular_snap * s.torus.major
}

pub(super) fn section(
    s: &Section<'_>,
    mut report: Report<PlaneTorusComponent>,
    domain: Vec<f64>,
) -> Result<Report<PlaneTorusComponent>> {
    let (plane, torus) = (s.plane, s.torus);
    let (major, minor) = (torus.major, torus.minor);
    let rect = rect_halfplanes(plane, s.band);
    let m = cross(torus.axis, plane.normal);
    let m = m.map(|x| x / norm(m));
    let q = cross(plane.normal, m);
    let rise = dot(q, torus.axis).signum();
    let q = q.map(|x| rise * x);
    let offset = dot(plane.normal, sub(torus.center, plane.origin));
    let middle: [f64; 3] = std::array::from_fn(|k| torus.center[k] - offset * plane.normal[k]);
    let reach = ((major - minor) * (major + minor)).sqrt();
    // The crossings on either circle: `cos t = -r / R`.
    let node = (-minor / major).acos();
    let nodes = [(node, reach), (TAU - node, -reach)];
    for side in [1., -1.] {
        let outward = m.map(|x| side * x);
        let start = dot(outward, torus.frame[1]).atan2(dot(outward, torus.frame[0]));
        let turn = dot(cross(torus.axis, outward), q).signum();
        let center = std::array::from_fn(|k| middle[k] + minor * outward[k]);
        let [w1, w2] = [outward, q].map(|d| d.map(|x| major * x));
        let (uv_center, uv_w1, uv_w2) = plane_uv_metric(plane, center, w1, w2);
        let (mut clip, tangent) = clip_ellipse(uv_center, uv_w1, uv_w2, &rect);
        if tangent {
            report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
            if matches!(clip, EllipseClip::Full) {
                clip = EllipseClip::Empty;
            }
        }
        let intervals = match &clip {
            EllipseClip::Empty => Vec::new(),
            EllipseClip::Full => vec![(0., TAU)],
            EllipseClip::Arcs(arcs) => arcs.clone(),
        };
        let circle = TorusCircleSection {
            center,
            radius: major,
            w1,
            w2,
            clip,
            uv_center,
            uv_w1,
            uv_w2,
        };
        let mut parts =
            circle_components(torus, plane, circle, &|t, arcs| lift(t, start, turn, arcs))?;
        for (part, (a, b)) in parts.iter_mut().zip(intervals) {
            if let PlaneTorusComponent::Circle {
                singular_points, ..
            } = part
            {
                singular_points.extend(
                    nodes
                        .iter()
                        .filter(|(t, _)| {
                            let after = (t - a + 1e-12).rem_euclid(TAU);
                            after <= b - a + 2e-12
                        })
                        .map(|(_, h)| -> [f64; 3] {
                            std::array::from_fn(|k| middle[k] + h * q[k])
                        }),
                );
            }
        }
        report.components.extend(parts);
    }
    Ok(report)
}
