//! Extension of a clamped curve beyond one end (checklist item 351).
//! The appended arc is the analytic continuation of the terminal Bézier span:
//! the homogeneous control net of that span is re-blossomed (de Casteljau
//! extrapolation) onto the widened interval, so point, tangent and curvature
//! jets match in exact arithmetic. Binary64 construction is numerical, not a
//! certified G2 proof. The terminal span is first isolated by knot insertion
//! when necessary; then the terminal knot value moves outward.
//!
//! Stability diagnostics compare pole *motion* with the requested continuation,
//! not the width of the original span. They also track denominator amplification
//! and oscillation of the terminal control polygon. These are numerical warnings,
//! not bounds on the error or on the physical length of a repaired seam.
use crate::{Result, check, curve::Curve, numeric, numeric_err};

/// Which end of the curve to extend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Start,
    Stop,
}

/// Continuity class requested at the joint. The analytic-continuation
/// construction targets these classes in exact arithmetic; no binary64
/// continuity certificate is returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Continuity {
    /// Shared end point and tangent direction.
    G1,
    /// Shared end point, tangent direction and signed curvature.
    G2,
    /// Shared end point and matching first/second parametric derivatives.
    C2,
}

/// Documented stability bound: growth above this factor flags the extension
/// as unstable (the extrapolated coefficients are blowing up).
pub const STABILITY_GROWTH_LIMIT: f64 = 16.;

#[derive(Clone, Debug)]
pub struct ExtensionReport {
    /// The extended curve; its active domain reaches past the requested end.
    pub curve: Curve,
    /// Compatibility field echoing the requested level, not a certified
    /// measurement of the achieved binary64 continuity.
    pub achieved_continuity: Continuity,
    /// Maximum of normalized pole motion, weight ratio in either direction,
    /// and total variation of control differences divided by their peak norm.
    pub extrapolation_growth: f64,
    /// False when `extrapolation_growth` exceeds `STABILITY_GROWTH_LIMIT`.
    pub stable: bool,
}

/// Extends a clamped, non-periodic curve beyond `end` by an arc-length
/// estimate of `length` (anchored at the end speed, refined once within a
/// factor of two by chord sampling). Terminal-span extraction may add up to
/// degree-1 controls and refuses requests exceeding the existing 256-control
/// limit. The original parameter interval is retained for either end.
/// Floating-point knot insertion and extrapolation introduce roundoff.
pub fn extend_curve(
    curve: &Curve,
    end: End,
    length: f64,
    continuity: Continuity,
) -> Result<ExtensionReport> {
    check(
        length.is_finite() && length > 0.,
        "Extension length must be finite and positive",
    )?;
    let joint = validate_end(curve, end)?;
    let jet = curve.evaluate_validated(joint)?;
    let d1 = jet
        .d1
        .ok_or_else(|| numeric_err("End tangent unavailable for extension"))?;
    let speed = d1.into_iter().fold(0., f64::hypot);
    numeric(
        speed.is_finite() && speed > 0.,
        "Extension requires a nonzero end speed",
    )?;
    let step = if end == End::Stop {
        length / speed
    } else {
        -length / speed
    };
    let target = joint + step;
    let rough = build(curve, end, target, Some(length), continuity)?;
    let measured = chord_length(&rough.curve, joint.min(target), joint.max(target))?;
    let factor = if measured.is_finite() && measured > 0. {
        (length / measured).clamp(0.5, 2.)
    } else {
        1.
    };
    let corrected = joint + factor * step;
    if corrected == target {
        return Ok(rough);
    }
    build(curve, end, corrected, Some(length), continuity)
}

/// Continue a clamped rational spline to a specified knot value. In contrast
/// to a length estimate, this operation also accepts stationary end controls.
pub fn extend_curve_to_parameter(
    curve: &Curve,
    end: End,
    target: f64,
    continuity: Continuity,
) -> Result<ExtensionReport> {
    validate_end(curve, end)?;
    build(curve, end, target, None, continuity)
}

fn validate_end(curve: &Curve, end: End) -> Result<f64> {
    curve.validate()?;
    check(
        !curve.periodic && curve.degree > 0,
        "Extension needs a nonperiodic, positive-degree curve",
    )?;
    let [a, b] = curve.domain();
    check(
        curve.knots[..=curve.degree].iter().all(|&k| k == a)
            && curve.knots[curve.control_points.len()..]
                .iter()
                .all(|&k| k == b),
        "Extension requires clamped ends",
    )?;
    Ok(if end == End::Start { a } else { b })
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x - y).fold(0., f64::hypot)
}

fn oscillation(poles: &[Vec<f64>]) -> f64 {
    let peak = poles
        .windows(2)
        .map(|p| distance(&p[0], &p[1]))
        .fold(0., f64::max);
    if peak == 0. {
        return 0.;
    }
    poles
        .windows(3)
        .map(|p| {
            (0..p[0].len())
                .map(|k| (p[2][k] - p[1][k]) - (p[1][k] - p[0][k]))
                .fold(0., f64::hypot)
                / peak
        })
        .sum()
}

/// Isolate only the terminal span and work from the interior toward the free
/// end. Reversing the traversal indices instead of reflecting knots preserves
/// the bits of every untouched knot, including a translated, nonuniform clock.
fn build(
    curve: &Curve,
    end: End,
    target: f64,
    length: Option<f64>,
    continuity: Continuity,
) -> Result<ExtensionReport> {
    let p = curve.degree;
    let count = curve.control_points.len();
    let start = end == End::Start;
    let (joint, inner) = if start {
        (curve.knots[p], curve.knots[p + 1])
    } else {
        (curve.knots[count], curve.knots[count - 1])
    };
    check(
        target.is_finite()
            && if start {
                target < joint
            } else {
                target > joint
            },
        "Extension target must lie beyond the requested end",
    )?;
    let step = (target - joint) / (joint - inner);
    numeric(
        step.is_finite() && step > 0.,
        "Unrepresentable extension parameter step",
    )?;
    let multiplicity = curve.knots.iter().filter(|&&k| k == inner).count();
    let mut out = if multiplicity < p {
        curve.insert(inner, p - multiplicity)?
    } else {
        curve.clone()
    };
    let n = out.control_points.len();
    let index = |j: usize| if start { p - j } else { n - p - 1 + j };
    let poles = (0..=p)
        .map(|j| out.control_points[index(j)].clone())
        .collect::<Vec<_>>();
    let weights = (0..=p).map(|j| out.weights[index(j)]).collect::<Vec<_>>();
    let origin = &poles[p];
    let dimension = origin.len();
    // Translate before homogenization to avoid multiplying a large common
    // origin by a tiny weight change. The unchanged anchor is never rewritten.
    let mut row = poles
        .iter()
        .zip(&weights)
        .map(|(point, &weight)| {
            point
                .iter()
                .zip(origin)
                .map(|(x, y)| (x - y) * weight)
                .chain(std::iter::once(weight))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let nominal = length.unwrap_or_else(|| {
        let tangent = p as f64 * distance(origin, &poles[p - 1]) * weights[p - 1] / weights[p];
        let span = if tangent > 0. {
            tangent
        } else {
            poles.iter().map(|q| distance(q, origin)).fold(0., f64::max)
        };
        span * step
    });
    let mut growth = oscillation(&poles).max(1.);
    // The first point after j steps is blossom(inner^(p-j),target^j).
    for j in 1..=p {
        for i in 0..=p - j {
            for k in 0..=dimension {
                let (x, y) = (row[i][k], row[i + 1][k]);
                row[i][k] = (y - x).mul_add(step, y);
            }
        }
        let w = row[0][dimension];
        numeric(
            (1e-12..=1e12).contains(&w),
            "Extrapolated weight outside admissible range",
        )?;
        let point = row[0][..dimension]
            .iter()
            .zip(origin)
            .map(|(x, o)| x / w + o)
            .collect::<Vec<_>>();
        numeric(
            point.iter().all(|x| x.is_finite()),
            "Extrapolation exhausted finite precision",
        )?;
        let motion = distance(&point, &poles[j]);
        if motion > 0. {
            growth = growth.max(motion / nominal);
        }
        growth = growth.max(w / weights[j]).max(weights[j] / w);
        out.control_points[index(j)] = point;
        out.weights[index(j)] = w;
    }
    if start {
        out.knots[..=p].fill(target);
    } else {
        out.knots[n..].fill(target);
    }
    out.validate()?;
    Ok(ExtensionReport {
        curve: out,
        achieved_continuity: continuity,
        extrapolation_growth: growth,
        stable: growth.is_finite() && growth <= STABILITY_GROWTH_LIMIT,
    })
}

fn chord_length(curve: &Curve, a: f64, b: f64) -> Result<f64> {
    let mut total = 0.;
    let mut previous = curve.evaluate(a)?.point;
    for i in 1..=8 {
        let t = if i == 8 {
            b
        } else {
            a + (b - a) * i as f64 / 8.
        };
        let point = curve.evaluate(t)?.point;
        total += point
            .iter()
            .zip(&previous)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f64>()
            .sqrt();
        previous = point;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{circle_arc, line};

    #[test]
    fn straight_line_extension_stays_straight_with_unit_growth() {
        let c = line([0., 0., 0.], [2., 0., 0.]).unwrap();
        for end in [End::Start, End::Stop] {
            let r = extend_curve(&c, end, 2., Continuity::C2).unwrap();
            assert!(r.stable);
            assert!((r.extrapolation_growth - 1.).abs() < 1e-9);
            let [a, b] = r.curve.domain();
            for i in 0..=20 {
                let p = r
                    .curve
                    .evaluate(a + (b - a) * i as f64 / 20.)
                    .unwrap()
                    .point;
                assert!(p[1].abs() < 1e-12 && p[2].abs() < 1e-12);
            }
            let far = match end {
                End::Stop => r.curve.evaluate(b).unwrap().point,
                End::Start => r.curve.evaluate(a).unwrap().point,
            };
            let expected = match end {
                End::Stop => 4.,
                End::Start => -2.,
            };
            assert!((far[0] - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn circle_extension_g2_stays_on_circle_and_is_c2_at_joint() {
        let c = circle_arc([0., 0., 0.], [0., 0., 1.], 2., 0., 60.).unwrap();
        let b = c.domain()[1];
        let r = extend_curve(&c, End::Stop, 1., Continuity::G2).unwrap();
        assert_eq!(r.achieved_continuity, Continuity::G2);
        assert!(r.stable);
        let b1 = r.curve.domain()[1];
        assert!(b1 > b);
        for i in 0..=32 {
            let p = r
                .curve
                .evaluate(b + (b1 - b) * i as f64 / 32.)
                .unwrap()
                .point;
            assert!((p[0].hypot(p[1]) - 2.).abs() < 1e-9);
            assert_eq!(p[2], 0.);
        }
        // One-sided jets agree across the joint: the extension is C2 there.
        let before = c.evaluate(b).unwrap();
        let after = r.curve.evaluate(b).unwrap();
        let (d1_before, d1_after) = (before.d1.as_ref().unwrap(), after.d1.as_ref().unwrap());
        let (d2_before, d2_after) = (before.d2.as_ref().unwrap(), after.d2.as_ref().unwrap());
        for axis in 0..3 {
            assert!((before.point[axis] - after.point[axis]).abs() < 1e-12);
            assert!((d1_before[axis] - d1_after[axis]).abs() < 1e-9);
            assert!((d2_before[axis] - d2_after[axis]).abs() < 1e-8);
        }
    }

    #[test]
    fn far_high_degree_extrapolation_is_flagged_unstable() {
        // Oscillating degree-5 Bézier: far extrapolation explodes combinatorially.
        let c = Curve {
            degree: 5,
            knots: [vec![0.; 6], vec![1.; 6]].concat(),
            control_points: (0..=5)
                .map(|i| vec![i as f64 / 5., if i % 2 == 0 { 0.5 } else { -0.5 }, 0.])
                .collect(),
            weights: vec![1.; 6],
            periodic: false,
        };
        c.validate().unwrap();
        let r = extend_curve(&c, End::Stop, 20., Continuity::C2).unwrap();
        assert!(!r.stable);
        assert!(r.extrapolation_growth > STABILITY_GROWTH_LIMIT);
        // A modest extension of the same curve stays stable.
        let modest = extend_curve(&c, End::Stop, 0.5, Continuity::G1).unwrap();
        assert!(modest.stable);
        assert_eq!(modest.achieved_continuity, Continuity::G1);
    }

    #[test]
    fn invalid_extension_requests_are_rejected() {
        let c = line([0., 0., 0.], [1., 0., 0.]).unwrap();
        assert!(extend_curve(&c, End::Stop, 0., Continuity::G1).is_err());
        assert!(extend_curve(&c, End::Stop, -1., Continuity::G1).is_err());
        assert!(extend_curve(&c, End::Stop, f64::NAN, Continuity::G1).is_err());
        assert!(extend_curve(&c, End::Stop, 1e300, Continuity::G1).is_err());
        // Zero-speed end: coincident controls collapse the tangent.
        let flat = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![0., 0., 0.]],
            weights: vec![1.; 2],
            periodic: false,
        };
        flat.validate().unwrap();
        assert!(extend_curve(&flat, End::Stop, 1., Continuity::G1).is_err());
    }
}
