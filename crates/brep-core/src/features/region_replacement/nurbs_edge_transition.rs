//! Rational spine transition proposals with authored neighbouring support jets.
//! Fixed cross-section directions, not a Frenet sweep or arbitrary face trimming.
use nurbs_core::{Error, Result, curve::Curve, surface::Surface};

pub struct NurbsEdgeTransition {
    pub blend: Surface,
    /// Support 0 meets blend U=0 at its U=1; support 1 meets U=1 at U=0.
    pub supports: [Surface; 2],
}
fn require(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::new("BREP_NURBS_EDGE_PROPOSAL", message))
    }
}
/// Preserve the original rational V clock/weights. Contact extents are scalar
/// poles in the spine basis (not interpolated physical curvature radii).
/// The two neighbouring supports are rebuilt with the transition. Endpoint
/// cross-section second jets vanish, allowing independent whole-seam G2 checks.
/// No curvature, injectivity, global embedding or solid admission is inherited.
pub fn propose_nurbs_edge_transition(
    spine: &Curve,
    contact_extents: &[f64],
    directions: [[f64; 3]; 2],
    handle_fraction: f64,
) -> Result<NurbsEdgeTransition> {
    spine.validate()?;
    let n = spine.control_points.len();
    require(
        !spine.periodic
            && spine.degree > 0
            && spine.degree <= 8
            && n <= 256
            && spine.control_points.iter().all(|p| p.len() == 3)
            && spine.weights.iter().all(|w| w.is_finite() && *w > 0.)
            && contact_extents.len() == n
            && contact_extents
                .iter()
                .all(|r| r.is_finite() && *r > 0. && *r <= 1e6)
            && directions
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 1e6)
            && handle_fraction.is_finite()
            && (0.1..=0.3).contains(&handle_fraction),
        "Invalid spine, positive extents, directions or handle",
    )?;
    let cross: [f64; 3] = std::array::from_fn(|k| {
        directions[0][(k + 1) % 3] * directions[1][(k + 2) % 3]
            - directions[0][(k + 2) % 3] * directions[1][(k + 1) % 3]
    });
    require(
        cross.iter().any(|v| v.abs() > 1e-12),
        "Dependent cross-section directions",
    )?;
    let domain = spine.domain();
    require(
        spine.knots[..=spine.degree].iter().all(|v| *v == domain[0])
            && spine.knots[n..].iter().all(|v| *v == domain[1]),
        "Clamped nonperiodic spine required",
    )?;
    // Interior C0/C1 knot lines cannot silently become a whole-length G2 claim.
    let mut i = spine.degree + 1;
    while i < n {
        let mut j = i + 1;
        while j < n && spine.knots[j] == spine.knots[i] {
            j += 1;
        }
        require(
            spine.degree >= 3 && j - i <= spine.degree - 2,
            "Spine must be C2 at every interior knot",
        )?;
        i = j;
    }
    let h = handle_fraction * 2f64.sqrt();
    let f = [0., 0., 0., 1. - 2. * h, 1. - h, 1.];
    let mut cp = vec![vec![vec![0.; 3]; n]; 6];
    for u in 0..6 {
        for v in 0..n {
            for k in 0..3 {
                cp[u][v][k] = spine.control_points[v][k]
                    + contact_extents[v] * (f[5 - u] * directions[0][k] + f[u] * directions[1][k]);
            }
        }
    }
    let surface = |points: Vec<Vec<Vec<f64>>>| -> Result<Surface> {
        let degree = points.len() - 1;
        let out = Surface {
            degree_u: degree,
            degree_v: spine.degree,
            knots_u: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
            knots_v: spine.knots.clone(),
            weights: vec![spine.weights.clone(); degree + 1],
            control_points: points,
            periodic_u: false,
            periodic_v: false,
        };
        out.validate()?;
        Ok(out)
    };
    // Derive support boundary poles literally from the blend; never re-evaluate
    // rational endpoints or choose neighbouring faces by spatial proximity.
    let mut left = cp[0].clone();
    let mut right = cp[5].clone();
    for v in 0..n {
        for k in 0..3 {
            left[v][k] += contact_extents[v] * directions[0][k];
            right[v][k] += contact_extents[v] * directions[1][k];
        }
    }
    let supports = [
        surface(vec![left, cp[0].clone()])?,
        surface(vec![cp[5].clone(), right])?,
    ];
    Ok(NurbsEdgeTransition {
        blend: surface(cp)?,
        supports,
    })
}

/// Build a quintic G2 transition inset from a coaxial circular rim.
/// The caller supplies the outer radius and unit axis pointing
/// into the retained cylinder. The original arc's rational clock is preserved.
/// The setback is the extent along each support. For a circular rim the
/// principal curvature bounds are sqrt(8)/setback and 1/(radius-setback).
pub fn circular_rim_g2_patch(
    rim: &Curve,
    center: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    setback: f64,
) -> Result<Surface> {
    rim.validate()?;
    require(
        rim.degree == 2
            && !rim.periodic
            && rim.control_points.len() == 3
            && rim.control_points.iter().all(|point| point.len() == 3)
            && center.iter().chain(&axis).all(|x| x.is_finite())
            && (axis.iter().map(|x| x * x).sum::<f64>() - 1.).abs() <= 1e-12
            && radius.is_finite()
            && setback.is_finite()
            && setback > 0.
            && setback < radius,
        "A quadratic rim, unit axis and positive setback within the rim are required",
    )?;
    require(
        setback > 8_f64.sqrt() / 10. && radius - setback > 0.1,
        "The conservative circular transition curvature bound must be below 10/mm",
    )?;
    let radial_tolerance = radius * 1e-11;
    require(
        rim.control_points.iter().all(|point| {
            let offset = (0..3)
                .map(|i| (point[i] - center[i]) * axis[i])
                .sum::<f64>();
            offset.abs() <= radial_tolerance
        }),
        "Rim does not lie in the plane normal to the transition axis",
    )?;
    let radial = nurbs_core::radial_bounds::curve_radius_error(rim, center, [radius; 2])?;
    require(
        radial
            .is_some_and(|proof| proof.rounding_included && proof.error_upper <= radial_tolerance),
        "The entire rim must agree with the requested circle",
    )?;
    let profile = [
        [0., 0.],
        [0.4, 0.],
        [0.8, 0.],
        [1., 0.2],
        [1., 0.6],
        [1., 1.],
    ];
    let control_points = rim
        .control_points
        .iter()
        .map(|pole| {
            profile
                .iter()
                .map(|[radial, height]| {
                    let scale = 1. - (1. - radial) * setback / radius;
                    (0..3)
                        .map(|i| {
                            center[i] + scale * (pole[i] - center[i]) + axis[i] * height * setback
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let surface = Surface {
        degree_u: rim.degree,
        degree_v: 5,
        knots_u: rim.knots.clone(),
        knots_v: [vec![0.; 6], vec![1.; 6]].concat(),
        weights: rim.weights.iter().map(|weight| vec![*weight; 6]).collect(),
        control_points,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

#[cfg(test)]
mod circular_rim_tests {
    use super::*;

    #[test]
    fn oblique_retained_line_has_one_bracketed_rim_root() {
        let curve = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![2., 0., 0.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let line = [[0., -1., 0.], [2., 1., 0.]];
        let normal = [0., 0., 1.];
        let [lo, hi] = isolate_monotone_rim_root(&curve, line, normal).unwrap().unwrap().interval;
        use num_rational::BigRational as Q;
        let residual = |t: f64| {
            let t = Q::from_float(t).unwrap();
            &t + &t * &t - Q::from_integer(1.into())
        };
        assert!(residual(lo) < Q::from_integer(0.into()));
        assert!(residual(hi) > Q::from_integer(0.into()));
        let root = rim_contact_line_root(&curve, line, normal, 1e-9).unwrap().unwrap();
        assert_eq!(root.parameter_interval, [lo, hi]);
        assert!((root.point[0] - 1.).abs() < 1e-12);

        let mut authored = rim_line_contact(&curve, line, normal, 1e-9).unwrap().unwrap();
        assert!(authored.reverify().unwrap());
        authored.point.parameter_interval = [lo.next_down(), hi];
        assert!(!authored.reverify().unwrap());
        authored.point.parameter_interval = [lo, hi];
        authored.point.point[0] = authored.point.point[0].next_up();
        assert!(!authored.reverify().unwrap());

        let mut wrong_equation = rim_line_contact(&curve, line, normal, 1e-9).unwrap().unwrap();
        wrong_equation.source.as_mut().unwrap().isolation.coefficients[1] += Q::from_integer(1.into());
        assert!(!wrong_equation.reverify().unwrap());

        let outside_segment = [[0.25, -0.75, 0.], [0.75, -0.25, 0.]];
        assert!(isolate_monotone_rim_root(&curve, outside_segment, normal).unwrap().is_none());
    }

    #[test]
    fn closed_rim_rejects_open_repeated_and_disconnected_selections() {
        let rim = [[1, 2], [2, 3], [3, 1]];
        assert_eq!(closed_rim_vertex_cycle(rim).unwrap(), [1, 2, 3]);
        assert!(closed_rim_vertex_cycle(rim[..2].iter().copied()).is_err());
        assert!(closed_rim_vertex_cycle(rim.into_iter().chain([[2, 1]])).is_err());
        assert!(closed_rim_vertex_cycle(rim.into_iter().chain([[4, 5], [5, 6], [6, 4]])).is_err());
    }

    #[test]
    fn circular_rim_patch_preserves_rational_clock_and_endpoint_jets() {
        let rim = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![20., 0., 0.], vec![20., 20., 0.], vec![0., 20., 0.]],
            weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
            periodic: false,
        };
        let s = circular_rim_g2_patch(&rim, [0.; 3], [0., 0., 1.], 20., 1.).unwrap();
        assert_eq!(s.knots_u, rim.knots);
        for ((row, weights), (pole, weight)) in s
            .control_points
            .iter()
            .zip(&s.weights)
            .zip(rim.control_points.iter().zip(&rim.weights))
        {
            assert_eq!(weights, &vec![*weight; 6]);
            for k in 0..3 {
                let axis_component = if k == 2 { 1. } else { 0. };
                assert!((row[0][k] - 0.95 * pole[k]).abs() < 1e-12);
                assert!((row[5][k] - pole[k] - axis_component).abs() < 1e-12);
                assert!((row[2][k] - 2. * row[1][k] + row[0][k]).abs() < 1e-12);
                assert!((row[5][k] - 2. * row[4][k] + row[3][k]).abs() < 1e-12);
            }
        }
        assert!(circular_rim_g2_patch(&rim, [0.; 3], [0., 0., 1.], 20., 20.).is_err());
        assert!(circular_rim_g2_patch(&rim, [0.; 3], [0., 0., 1.], 20., 0.1).is_err());
        let mut distorted = rim.clone();
        distorted.control_points[1][0] -= 1.;
        assert!(circular_rim_g2_patch(&distorted, [0.; 3], [0., 0., 1.], 20., 1.).is_err());
    }
}

/// Map an owned 3D contact into a unit affine plane chart with the original
/// rational knot domain. The control-pole residual bounds the entire lift
/// because the rational basis functions are nonnegative and sum to one.
pub fn rim_contact_on_affine_plane(
    contact: &Curve,
    plane: &Surface,
    tolerance: f64,
) -> Result<Curve> {
    contact.validate()?;
    plane.validate()?;
    require(
        tolerance.is_finite()
            && tolerance > 0.
            && plane.degree_u == 1
            && plane.degree_v == 1
            && plane.knots_u == [0., 0., 1., 1.]
            && plane.knots_v == [0., 0., 1., 1.]
            && !plane.periodic_u
            && !plane.periodic_v
            && plane.control_points.iter().flatten().all(|p| p.len() == 3)
            && plane.weights.iter().flatten().all(|&w| w == 1.)
            && contact.control_points.iter().all(|p| p.len() == 3),
        "Expected a 3D contact and a unit affine planar chart",
    )?;
    let points = &plane.control_points;
    let p = &points[0][0];
    let u: [f64; 3] = std::array::from_fn(|k| points[1][0][k] - p[k]);
    let v: [f64; 3] = std::array::from_fn(|k| points[0][1][k] - p[k]);
    let dot = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let norm = |x: [f64; 3]| x[0].hypot(x[1]).hypot(x[2]);
    let uu = dot(&u, &u);
    let uv = dot(&u, &v);
    let vv = dot(&v, &v);
    let determinant = uu * vv - uv * uv;
    let chart_error = norm(std::array::from_fn(|k| {
        points[1][1][k] - p[k] - u[k] - v[k]
    }));
    require(
        determinant.is_finite() && determinant > 1e-12 * uu * vv && chart_error < tolerance / 2.,
        "Degenerate or nonaffine planar chart",
    )?;
    let mut mapped = contact.clone();
    let mut bounds = [0_f64; 3];
    for pole in &mut mapped.control_points {
        let q = std::array::from_fn(|k| pole[k] - p[k]);
        let qu = dot(&q, &u);
        let qv = dot(&q, &v);
        let s = (qu * vv - qv * uv) / determinant;
        let t = (qv * uu - qu * uv) / determinant;
        let lift_error = norm(std::array::from_fn(|k| q[k] - s * u[k] - t * v[k]));
        bounds[0] = bounds[0].max(lift_error);
        bounds[1] = bounds[1].max(s.abs());
        bounds[2] = bounds[2].max(t.abs());
        *pole = vec![s, t];
    }
    require(
        bounds[0] + chart_error * bounds[1] * bounds[2] < tolerance,
        "Contact does not lie on the planar chart within tolerance",
    )?;
    mapped.validate()?;
    Ok(mapped)
}

/// Isolate a single interior root between a planar contact curve and a
/// retained line segment. The transverse plane is defined by the actual
/// segment and the source face normal. Ambiguity and overlaps are refused.
pub fn rim_contact_line_root(
    contact: &Curve,
    segment: [[f64; 3]; 2],
    normal: [f64; 3],
    tolerance: f64,
) -> Result<Option<nurbs_intersect::CurvePoint>> {
    Ok(rim_line_contact(contact, segment, normal, tolerance)?.map(|root| root.point))
}

pub(super) struct RimLineContact {
    pub point: nurbs_intersect::CurvePoint,
    source: Option<RimRootSource>,
}

struct RimRootSource {
    curve: Curve,
    segment: [[f64; 3]; 2],
    normal: [f64; 3],
    isolation: RimRootIsolation,
}

/// A unique root of a rational quadratic in the source span's normalized
/// clock. The bracket endpoints are exact binary rationals.
#[derive(PartialEq)]
struct RimRootIsolation {
    interval: [f64; 2],
    line_interval: [f64; 2],
    coefficients: [num_rational::BigRational; 3],
}

impl RimLineContact {
    pub(super) fn authored_segment(&self) -> Option<[[f64; 3]; 2]> {
        self.source.as_ref().map(|source| source.segment)
    }

    pub(super) fn line_interval(&self) -> Option<[f64; 2]> {
        self.source.as_ref().map(|source| source.isolation.line_interval)
    }

    pub(super) fn matches_carrier(&self, curve: &Curve) -> bool {
        self.source.as_ref().is_some_and(|source| source.curve == *curve)
    }

    /// Replay the original equation before using a root as exact evidence.
    pub(super) fn reverify(&self) -> Result<bool> {
        let Some(source) = &self.source else {
            return Ok(false);
        };
        let Some(replayed) = isolate_monotone_rim_root(&source.curve, source.segment, source.normal)? else {
            return Ok(false);
        };
        if replayed != source.isolation {
            return Ok(false);
        }
        let [lo, hi] = replayed.interval;
        let parameter = lo + (hi - lo) / 2.;
        let point = nurbs_intersect::point3(&source.curve.evaluate(parameter)?.point);
        Ok(self.point.parameter_interval == [lo, hi]
            && self.point.parameter == parameter
            && self.point.point == point)
    }
}

pub(super) fn rim_line_contact(
    contact: &Curve,
    segment: [[f64; 3]; 2],
    normal: [f64; 3],
    tolerance: f64,
) -> Result<Option<RimLineContact>> {
    use nurbs_intersect::{CurvePlaneComponent, Options, Plane, cross, curve_plane, dot, sub};
    let delta = sub(segment[1], segment[0]);
    let transverse = cross(delta, normal);
    let length2 = dot(delta, delta);
    require(
        tolerance.is_finite()
            && tolerance > 0.
            && length2.is_finite()
            && length2 > tolerance * tolerance
            && transverse.iter().all(|v| v.is_finite())
            && transverse.iter().any(|&v| v != 0.),
        "Expected a nondegenerate transverse plane and positive tolerance",
    )?;
    if let Some(isolation) = isolate_monotone_rim_root(contact, segment, normal)? {
        let interval = isolation.interval;
        let [a, b] = interval;
        let parameter = a + (b - a) / 2.;
        let point = nurbs_intersect::point3(&contact.evaluate(parameter)?.point);
        let rel = sub(point, segment[0]);
        let t = dot(rel, delta) / length2;
        let residual = std::array::from_fn(|k| rel[k] - t * delta[k]);
        return Ok((0. < t && t < 1. && dot(residual, residual) <= tolerance * tolerance)
            .then(|| RimLineContact {
                point: nurbs_intersect::CurvePoint {
                    parameter,
                    parameter_interval: interval,
                    point,
                    plane_residual: dot(rel, transverse).abs() / transverse[0].hypot(transverse[1]).hypot(transverse[2]),
                    contact: nurbs_intersect::Contact::Transverse,
                },
                source: Some(RimRootSource { curve: contact.clone(), segment, normal, isolation }),
            }));
    }
    let report = curve_plane(
        contact,
        Plane {
            normal: transverse,
            offset: dot(transverse, segment[0]),
        },
        Options {
            distance_tolerance: tolerance,
            ..Options::default()
        },
    )?;
    require(
        report.unresolved.is_empty(),
        "Contact root search is incomplete",
    )?;
    let mut retained = None;
    for component in report.components {
        let CurvePlaneComponent::Point(point) = component else {
            return Err(Error::new(
                "BREP_NURBS_EDGE_PROPOSAL",
                "Contact overlap with a retained line",
            ));
        };
        let rel = sub(point.point, segment[0]);
        let t = dot(rel, delta) / length2;
        if 0. < t && t < 1. {
            let residual = std::array::from_fn(|k| rel[k] - t * delta[k]);
            if dot(residual, residual) <= tolerance * tolerance {
                require(retained.is_none(), "Multiple roots on the retained line")?;
                retained = Some(RimLineContact { point, source: None });
            }
        }
    }
    Ok(retained)
}

// Opposite end signs and strictly ordered homogeneous residual coefficients
// prove a unique transverse root on the original quadratic carrier.
fn isolate_monotone_rim_root(
    curve: &Curve,
    segment: [[f64; 3]; 2],
    normal: [f64; 3],
) -> Result<Option<RimRootIsolation>> {
    use num_rational::BigRational;
    use num_traits::{ToPrimitive, Zero};

    curve.validate()?;
    let [lo, hi] = curve.domain();
    if curve.periodic || curve.degree != 2 || curve.control_points.len() != 3
        || curve.knots != [lo, lo, lo, hi, hi, hi]
        || curve.control_points.iter().any(|pole| pole.len() != 3)
    {
        return Ok(None);
    }
    let rational = |value| BigRational::from_float(value).unwrap();
    let origin = segment[0].map(rational);
    let delta = std::array::from_fn::<_, 3, _>(|k| rational(segment[1][k]) - &origin[k]);
    let normal = normal.map(rational);
    let plane = std::array::from_fn::<_, 3, _>(|k| {
        let i = (k + 1) % 3;
        let j = (k + 2) % 3;
        &delta[i] * &normal[j] - &delta[j] * &normal[i]
    });
    let offsets: Vec<[BigRational; 3]> = curve.control_points.iter()
        .map(|pole| std::array::from_fn(|k| rational(pole[k]) - &origin[k]))
        .collect();
    let dot_exact = |a: &[BigRational; 3], b: &[BigRational; 3]| {
        a.iter().zip(b).map(|(x, y)| x * y).sum::<BigRational>()
    };
    if !dot_exact(&delta, &normal).is_zero()
        || offsets.iter().any(|p| !dot_exact(p, &normal).is_zero())
    {
        return Ok(None);
    }
    let weights = curve.weights.iter().copied().map(rational).collect::<Vec<_>>();
    let coefficients = std::array::from_fn(|i| dot_exact(&offsets[i], &plane) * &weights[i]);
    let [a, b, c] = &coefficients;
    let zero = BigRational::zero();
    let increasing = a < b && b < c && a < &zero && c > &zero;
    let decreasing = a > b && b > c && a > &zero && c < &zero;
    if !increasing && !decreasing {
        return Ok(None);
    }
    let from = rational(lo);
    let width = rational(hi) - &from;
    let one = rational(1.);
    let two = rational(2.);
    let (mut low, mut high) = (lo, hi);
    for _ in 0..64 {
        let middle = low + (high - low) / 2.;
        if middle == low || middle == high {
            break;
        }
        let t = (rational(middle) - &from) / &width;
        let u = &one - &t;
        let residual = a * &u * &u + b * &two * &t * &u + c * &t * &t;
        if residual.is_zero() {
            low = middle;
            high = middle;
            break;
        }
        if (residual < zero) == increasing {
            low = middle;
        } else {
            high = middle;
        }
    }
    // The two degree-two Bernstein polynomials below bound the projection
    // between the line endpoints. Restrict them to the exact root bracket.
    let projection: Vec<_> = offsets.iter().map(|p| dot_exact(p, &delta)).collect();
    let length_squared = dot_exact(&delta, &delta);
    let low_t = (rational(low) - &from) / &width;
    let high_t = (rational(high) - &from) / &width;
    let restriction = |values: [BigRational; 3]| {
        let blossom = |a: &BigRational, b: &BigRational| {
            let ua = &one - a;
            let ub = &one - b;
            &values[0] * &ua * &ub
                + &values[1] * (&ua * b + a * &ub)
                + &values[2] * a * b
        };
        [blossom(&low_t, &low_t), blossom(&low_t, &high_t), blossom(&high_t, &high_t)]
    };
    let numerator = restriction(std::array::from_fn(|i| &projection[i] * &weights[i]));
    let denominator = restriction(std::array::from_fn(|i| &length_squared * &weights[i]));
    if numerator.iter().zip(&denominator).any(|(a, b)| a <= &zero || a >= b) {
        return Ok(None);
    }
    // Ratios of restricted homogeneous poles enclose the rational projection
    // along the authored segment for the entire isolated root bracket.
    let ratios = numerator.into_iter().zip(denominator).map(|(a, b)| a / b).collect::<Vec<_>>();
    let lo = ratios.iter().min().unwrap();
    let hi = ratios.iter().max().unwrap();
    let (Some(mut lower), Some(mut upper)) = (lo.to_f64(), hi.to_f64()) else { return Ok(None) };
    while rational(lower) > *lo { lower = lower.next_down(); }
    while rational(upper) < *hi { upper = upper.next_up(); }
    Ok(Some(RimRootIsolation { interval: [low, high], line_interval: [lower, upper], coefficients }))
}

/// Validate the selected edge incidence and return one ordered rim vertex cycle.
/// Vertex indices are topology keys, so coincident disconnected edges stay separate.
pub fn closed_rim_vertex_cycle(edges: impl IntoIterator<Item = [usize; 2]>) -> Result<Vec<usize>> {
    use std::collections::{BTreeMap, BTreeSet};

    let mut neighbors = BTreeMap::<usize, Vec<usize>>::new();
    let mut unique = BTreeSet::new();
    for [a, b] in edges {
        require(a != b, "A collapsed edge cannot belong to a circular rim")?;
        require(
            unique.insert([a.min(b), a.max(b)]),
            "The circular rim contains duplicate or overlapping incidences",
        )?;
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
    }
    require(
        unique.len() >= 3 && neighbors.values().all(|adjacent| adjacent.len() == 2),
        "Select all edges of one closed circular rim",
    )?;
    let Some((&start, adjacent)) = neighbors.first_key_value() else {
        return Err(Error::new(
            "BREP_NURBS_EDGE_PROPOSAL",
            "Select a circular rim",
        ));
    };
    let mut vertices = vec![start];
    let mut previous = start;
    let mut current = adjacent[0].min(adjacent[1]);
    while current != start && vertices.len() < neighbors.len() {
        vertices.push(current);
        let adjacent = &neighbors[&current];
        let next = if adjacent[0] == previous {
            adjacent[1]
        } else {
            adjacent[0]
        };
        previous = current;
        current = next;
    }
    require(
        current == start && vertices.len() == neighbors.len(),
        "Selected rim edges must form one connected closed loop",
    )?;
    Ok(vertices)
}

/// A transition and its contact on a cylinder chart, with the original
/// circumferential clock. The chart retains material above `contact_v`.
pub struct CircularRimPatch {
    pub edge: usize,
    pub cylinder_face: usize,
    pub contact_v: f64,
    pub transition: Surface,
}

/// Prepare a closed z=0 outer rim on positive-Z cylindrical charts for
/// trimming. The original solid is borrowed and no topology is changed.
pub fn prepare_circular_rim_g2(
    model: &crate::Model,
    selected: &[usize],
    setback: f64,
) -> Result<Vec<CircularRimPatch>> {
    use nurbs_core::surface::Axis;
    model.validate()?;
    let edges = selected
        .iter()
        .map(|&i| {
            model.edges.get(i).map(|edge| edge.vertices).ok_or_else(|| {
                Error::new(
                    "BREP_NURBS_EDGE_PROPOSAL",
                    "Selected rim edge is out of range",
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let cycle = closed_rim_vertex_cycle(edges)?;
    let [x, y, _] = model.vertices[cycle[0]].point;
    let radius = x.hypot(y);
    require(
        cycle.iter().all(|&v| {
            let [x, y, z] = model.vertices[v].point;
            z == 0. && (x.hypot(y) - radius).abs() <= radius * 1e-11
        }),
        "Expected a coaxial circular rim in the z=0 plane",
    )?;
    let selected: std::collections::BTreeSet<_> = selected.iter().copied().collect();
    let mut by_edge = std::collections::BTreeMap::new();
    for (i, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        if s.degree_u != 2
            || s.degree_v != 1
            || s.control_points.len() != 3
            || s.control_points[0].len() != 2
        {
            continue;
        }
        let height = s.control_points[0][1][2];
        if height <= setback
            || !s
                .control_points
                .iter()
                .all(|row| row[0][2] == 0. && row[1][2] == height && row[0][..2] == row[1][..2])
            || !s.weights.iter().all(|row| row[0] == row[1])
            || s.knots_v != [0., 0., 1., 1.]
        {
            continue;
        }
        let boundary = s.iso(Axis::V, 0.)?;
        for c in &model.loops[face.outer].coedges {
            if !selected.contains(&c.edge) || boundary != model.edges[c.edge].curve {
                continue;
            }
            let transition =
                circular_rim_g2_patch(&boundary, [0.; 3], [0., 0., 1.], radius, setback)?;
            require(
                by_edge
                    .insert(
                        c.edge,
                        CircularRimPatch {
                            edge: c.edge,
                            cylinder_face: i,
                            contact_v: setback / height,
                            transition,
                        },
                    )
                    .is_none(),
                "Selected rim has ambiguous cylindrical support",
            )?;
        }
    }
    require(
        by_edge.len() == selected.len(),
        "Each selected edge must own a compatible cylindrical chart",
    )?;
    Ok(by_edge.into_values().collect())
}
