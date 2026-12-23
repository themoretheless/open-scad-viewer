use super::*;

/// One torus face's share of an intersection circle in that face's UV.
#[derive(Clone, Debug)]
pub struct TorusPatchCurve {
    /// Face index in the source torus model.
    pub patch: usize,
    /// Degree-1 iso-parameter segments: iso-v lines for parallels, iso-u
    /// lines for meridians, clipped per patch quadrant. Rational quadratics
    /// for Villarceau circles.
    pub arcs: Vec<Curve>,
}

#[derive(Clone, Debug)]
pub enum PlaneTorusComponent {
    /// Isolated supporting point with the full retained parameter preimage.
    Point {
        point: [f64; 3],
        plane_uv: [f64; 2],
        torus_uv: Vec<PatchPointLift>,
        multiplicity: u32,
        max_sample_residual: f64,
    },
    /// Axial or Villarceau section: the exact circle (full, or clipped to the
    /// finite plane domain with exact eccentric-angle trims) plus both UV
    /// lifts. Perpendicular planes yield the parallel pair
    /// R +- sqrt(r^2 - h^2); through-axis planes yield the meridian pair of
    /// radius r at +-R; the Villarceau plane yields the pair of radius R
    /// at +-r.
    Circle {
        /// Exact rational quadratic sweep: the full circle (four 90-degree
        /// arcs, weights cos(pi/4), knots 0..=4) when `full`, else the
        /// clipped arc pieces over the swept interval.
        curve: Curve,
        center: [f64; 3],
        radius: f64,
        /// Unit plane normal (the circle plane normal).
        normal: [f64; 3],
        /// True when the circle lies fully inside the plane patch domain.
        full: bool,
        plane_uv: Vec<PlanePatchCurve>,
        torus_uv: Vec<TorusPatchCurve>,
        contact: Contact,
        /// Points of this arc where the plane is tangent to the torus and
        /// another circle crosses. Empty except for Villarceau circles.
        singular_points: Vec<[f64; 3]>,
        /// Worst residual over curve samples against the torus implicit
        /// equation (scaled by 4(R+r)^3 to a length) and the plane equation.
        max_sample_residual: f64,
    },
    /// Oblique or offset section: one quartic loop, or its open arc between
    /// two edges of the rectangle when not `closed`, as cubic pieces within `distance_bound` of both surfaces. `complete` says whether the
    /// listed loops are all the contacts of the finite operands. The torus
    /// lift is cut at the patch seams.
    Traced {
        pieces: Vec<Curve>,
        closed: bool,
        distance_bound: f64,
        spans: usize,
        complete: bool,
        plane_uv: Vec<PlanePatchCurve>,
        torus_uv: Vec<TorusPatchCurve>,
        lift_deviation: f64,
    },
}

/// UV line segment with unit knots/weights.
pub(super) fn uv_line(from: [f64; 2], to: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![from.to_vec(), to.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    }
}

/// Snap a quadrant-local parameter to a patch boundary at pure rounding
/// scale (64 binary64 epsilons of the unit parameter interval).
pub(super) fn snap_unit(x: f64) -> f64 {
    let snap = 64. * f64::EPSILON;
    if x.abs() <= snap {
        0.
    } else if (x - 1.).abs() <= snap {
        1.
    } else {
        x
    }
}

/// Length-scaled torus implicit residual at a point:
/// |(p^2 + R^2 - r^2)^2 - 4 R^2 rho^2| / (4 (R + r)^3), computed in the
/// torus frame so placements do not change the value.
pub(crate) fn torus_residual(torus: &CanonicalTorus, point: [f64; 3]) -> f64 {
    let d = sub(point, torus.center);
    let axial = dot(d, torus.axis);
    let perp = sub(d, torus.axis.map(|x| x * axial));
    let rho2 = dot(perp, perp);
    let total = rho2 + axial * axial;
    let (r, m) = (torus.major, torus.minor);
    let base = total + r * r - m * m;
    let f = base * base - 4. * r * r * rho2;
    f.abs() / (4. * (r + m).powi(3))
}

/// Worst scaled torus/plane residual over `count` curve samples.
pub(super) fn circle_residuals(
    curve: &Curve,
    torus: &CanonicalTorus,
    plane: &CanonicalPlane,
    count: usize,
) -> Result<f64> {
    let [lo, hi] = curve.domain();
    let mut worst = 0_f64;
    for i in 0..count {
        let t = lo + (hi - lo) * i as f64 / (count - 1) as f64;
        let p = curve.evaluate(t)?.point;
        let p = [p[0], p[1], p[2]];
        worst = worst
            .max(torus_residual(torus, p))
            .max(dot(plane.normal, sub(p, plane.origin)).abs());
    }
    Ok(worst)
}

/// Plane-UV ellipse parameterization of the circle
/// `p(phi) = center + cos(phi) w1 + sin(phi) w2`.
pub(super) fn plane_uv_metric(
    plane: &CanonicalPlane,
    center: [f64; 3],
    w1: [f64; 3],
    w2: [f64; 3],
) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let rel = sub(center, plane.origin);
    let project = |w: [f64; 3]| {
        [
            dot(w, plane.u) / (plane.u_len * plane.u_len),
            dot(w, plane.v) / (plane.v_len * plane.v_len),
        ]
    };
    (
        [
            dot(rel, plane.u) / (plane.u_len * plane.u_len),
            dot(rel, plane.v) / (plane.v_len * plane.v_len),
        ],
        project(w1),
        project(w2),
    )
}

/// Exact parameter of a canonical 90-degree rational arc (weights cos(pi/4))
/// at swept angle `local` in [0, pi/2]. Substituting s = t/(1-t) into the
/// homogeneous arc gives tan(phi/2) = (s^2 + 2ws)/(s^2 + 4ws + 2) with
/// w = cos(pi/4), whose discriminant is exactly 2; the nonnegative root is
/// s = sqrt(2) tan(phi/2) / (1 - tan(phi/2)) and t = s/(1+s).
pub(crate) fn arc_parameter(local: f64) -> f64 {
    if (local - QUARTER).abs() <= 64. * f64::EPSILON * 4. {
        return 1.;
    }
    let t = (local / 2.).tan();
    let s = std::f64::consts::SQRT_2 * t / (1. - t);
    s / (1. + s)
}

/// Quadrant-local exact arc parameter of an angle, snapped to the patch
/// seam at pure rounding scale: returns (quadrant, local parameter in [0,1]).
pub(super) fn quadrant_local(angle: f64) -> (usize, f64) {
    let qv = angle / QUARTER;
    let nearest = qv.round();
    if (qv - nearest).abs() <= 64. * f64::EPSILON * 4. {
        (nearest.rem_euclid(4.) as usize, 0.)
    } else {
        let j = qv.floor().clamp(0., 3.) as usize;
        (j, snap_unit(arc_parameter(angle - j as f64 * QUARTER)))
    }
}

/// Torus lift of a parallel circle at profile angle `profile`: an iso-v
/// line on the profile-quadrant patch row, clipped per revolution quadrant
/// to the swept eccentric intervals (the circle parameter is the revolution
/// angle).
pub(crate) fn lift_parallel(
    torus: &CanonicalTorus,
    profile: f64,
    arcs: &[(f64, f64)],
) -> Vec<TorusPatchCurve> {
    let (j, v0) = quadrant_local(profile);
    let mut out = Vec::new();
    for (i, &patch) in torus.patches[j].iter().enumerate() {
        let mut lines = Vec::new();
        for &(a, b) in arcs {
            for (s0, sweep) in ccw_intersect((i as f64 * QUARTER, QUARTER), (a, b - a)) {
                let u0 = snap_unit(arc_parameter(s0 - i as f64 * QUARTER));
                let u1 = snap_unit(arc_parameter(s0 + sweep - i as f64 * QUARTER));
                if u1 - u0 > 1e-14 {
                    lines.push(uv_line([u0, v0], [u1, v0]));
                }
            }
        }
        if !lines.is_empty() {
            out.push(TorusPatchCurve { patch, arcs: lines });
        }
    }
    out
}

/// Torus lift of a meridian circle at revolution angle `revolution`: an
/// iso-u line on the revolution-quadrant patch column, clipped per profile
/// quadrant to the swept eccentric intervals (the circle parameter is the
/// profile angle).
pub(super) fn lift_meridian(
    torus: &CanonicalTorus,
    revolution: f64,
    arcs: &[(f64, f64)],
) -> Vec<TorusPatchCurve> {
    let (i, u0) = quadrant_local(revolution);
    let mut out = Vec::new();
    for (j, row) in torus.patches.iter().enumerate() {
        let mut lines = Vec::new();
        for &(a, b) in arcs {
            for (s0, sweep) in ccw_intersect((j as f64 * QUARTER, QUARTER), (a, b - a)) {
                let v0 = snap_unit(arc_parameter(s0 - j as f64 * QUARTER));
                let v1 = snap_unit(arc_parameter(s0 + sweep - j as f64 * QUARTER));
                if v1 - v0 > 1e-14 {
                    lines.push(uv_line([u0, v0], [u0, v1]));
                }
            }
        }
        if !lines.is_empty() {
            out.push(TorusPatchCurve {
                patch: row[i],
                arcs: lines,
            });
        }
    }
    out
}

pub(super) struct TorusCircleSection {
    pub center: [f64; 3],
    pub radius: f64,
    pub w1: [f64; 3],
    pub w2: [f64; 3],
    pub clip: EllipseClip,
    pub uv_center: [f64; 2],
    pub uv_w1: [f64; 2],
    pub uv_w2: [f64; 2],
}

/// One resolved circle component family: full or clipped exact sweep, both
/// UV lifts, and the sampled residual bound. `w1`/`w2` are the exact 3D
/// circle basis vectors (length = radius); the circle parameter coincides
/// with the torus revolution angle (parallel) or profile angle (meridian).
pub(super) fn circle_components(
    torus: &CanonicalTorus,
    plane: &CanonicalPlane,
    section: TorusCircleSection,
    lift: &TorusLift<'_>,
) -> Result<Vec<PlaneTorusComponent>> {
    let TorusCircleSection {
        center,
        radius,
        w1,
        w2,
        clip,
        uv_center,
        uv_w1,
        uv_w2,
    } = section;
    let build = |start: f64, end: f64, full: bool| -> Result<PlaneTorusComponent> {
        let curve = if full {
            circle_curve(
                center,
                radius,
                w1.map(|x| x / radius),
                w2.map(|x| x / radius),
            )
        } else {
            conic_sweep(center, w1, w2, start, end)
        };
        let torus_uv = lift(torus, &[(start, end)]);
        let plane_uv = vec![PlanePatchCurve {
            patch: 0,
            arcs: conic_arcs_2d(uv_center, uv_w1, uv_w2, start, end),
        }];
        let max_sample_residual = circle_residuals(&curve, torus, plane, 16)?;
        Ok(PlaneTorusComponent::Circle {
            contact: Contact::Transverse,
            singular_points: Vec::new(),
            curve,
            center,
            radius,
            normal: plane.normal,
            full,
            plane_uv,
            torus_uv,
            max_sample_residual,
        })
    };
    match clip {
        EllipseClip::Empty => Ok(Vec::new()),
        EllipseClip::Full => Ok(vec![build(0., TAU, true)?]),
        EllipseClip::Arcs(intervals) => intervals
            .into_iter()
            .map(|(a, b)| build(a, b, false))
            .collect(),
    }
}
