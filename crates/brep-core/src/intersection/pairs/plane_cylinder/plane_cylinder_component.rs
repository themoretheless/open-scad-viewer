use super::*;

#[derive(Clone, Debug)]
pub enum PlaneCylinderComponent {
    /// Plane perpendicular to the axis: the exact circle (full, or clipped
    /// to the finite plane domain) with lifts on both surfaces.
    Circle {
        /// Exact rational quadratic sweep (full circle: four 90-degree arcs,
        /// weights cos(pi/4), knots 0..=4).
        curve: Curve,
        center: [f64; 3],
        radius: f64,
        /// Unit plane normal.
        normal: [f64; 3],
        /// True when the circle lies fully inside the plane patch domain.
        full: bool,
        plane_uv: Vec<PlanePatchCurve>,
        /// Iso-v circle arcs on the side patches.
        cylinder_uv: Vec<CylinderPatchCurve>,
        max_sample_residual: f64,
    },
    /// Plane parallel to the axis: one exact straight ruling clipped by the
    /// finite height and the patch rectangle.
    Line {
        /// Exact degree-1 line, knots [0,0,1,1], unit weights, start -> end.
        curve: Curve,
        start: [f64; 3],
        end: [f64; 3],
        /// Unit cylinder axis (the line direction).
        direction: [f64; 3],
        /// Clip endpoints sit on cap planes or the patch boundary.
        contact: Contact,
        plane_uv: Vec<PlanePatchCurve>,
        /// Iso-u segments on the cylinder side patches (two entries when the
        /// ruling sits on a quadrant seam).
        cylinder_uv: Vec<CylinderPatchCurve>,
        max_sample_residual: f64,
    },
    /// Oblique plane: the exact ellipse (full, or clipped to the finite
    /// height and patch domain) with the exact plane-UV lift. The optional side
    /// lift contains rational quartics in world-parameter order.
    Ellipse {
        /// Exact rational quadratic sweep over the eccentric-angle interval.
        curve: Curve,
        center: [f64; 3],
        /// Semi-major R / |axis.n| along `major`.
        semi_major: f64,
        /// Semi-minor R along `minor`.
        semi_minor: f64,
        /// Unit in-plane direction of the axis projection (semi-major axis).
        major: [f64; 3],
        /// Unit in-plane direction perpendicular to it (semi-minor axis).
        minor: [f64; 3],
        /// Unit plane normal.
        normal: [f64; 3],
        /// True when the full ellipse survives every clip.
        full: bool,
        plane_uv: Vec<PlanePatchCurve>,
        cylinder_uv: Option<Vec<CylinderPatchCurve>>,
        max_sample_residual: f64,
    },
}

/// Plane UV coordinates of a 3D point under the rectangular patch frame.
pub(super) fn plane_uv(plane: &CanonicalPlane, point: [f64; 3]) -> [f64; 2] {
    let rel = sub(point, plane.origin);
    [
        dot(rel, plane.u) / (plane.u_len * plane.u_len),
        dot(rel, plane.v) / (plane.v_len * plane.v_len),
    ]
}

/// Worst residual over `count` curve samples against the cylinder side
/// equation and the plane equation.
pub(super) fn side_plane_residuals(
    curve: &Curve,
    cylinder: &CanonicalCylinder,
    plane: &CanonicalPlane,
    count: usize,
) -> Result<f64> {
    let [lo, hi] = curve.domain();
    let mut worst = 0_f64;
    for i in 0..count {
        let t = (lo + (hi - lo) * i as f64 / (count - 1) as f64).min(hi);
        let p = point3(&curve.evaluate(t)?.point);
        let rel = sub(p, cylinder.center);
        let a = dot(rel, cylinder.axis);
        let perp = sub(rel, cylinder.axis.map(|x| x * a));
        let side = (perp[0].hypot(perp[1]).hypot(perp[2]) - cylinder.radius).abs();
        let planar = dot(plane.normal, sub(p, plane.origin)).abs();
        worst = worst.max(side).max(planar);
    }
    Ok(worst)
}

/// Clipped iso-v circle lifts on the side patches for a section circle whose
/// swept parameter intervals are `arcs`. `point_at(phi)` evaluates the exact
/// 3D circle point; the angular direction per arc is fixed by the exact
/// midpoint image, and the per-quadrant trims use the exact rational-arc
/// parameter (a quadratic solve in tan(theta), never a linear fraction).
pub(super) fn lift_circle_side(
    cylinder: &CanonicalCylinder,
    center: [f64; 3],
    v0: f64,
    arcs: &[(f64, f64)],
    point_at: impl Fn(f64) -> [f64; 3],
) -> Vec<CylinderPatchCurve> {
    let mut lifted = Vec::new();
    for &(a, b) in arcs {
        let sweep = b - a;
        if !sweep.is_finite() || sweep <= 0. {
            continue;
        }
        let theta = |phi: f64| {
            let rel = sub(point_at(phi), center);
            dot(rel, cylinder.frame[1])
                .atan2(dot(rel, cylinder.frame[0]))
                .rem_euclid(TAU)
        };
        let (ta, tb, tm) = (theta(a), theta(b), theta(a + sweep / 2.));
        let forward = (tb - ta).rem_euclid(TAU);
        let image = if (tm - ta).rem_euclid(TAU) <= forward {
            (ta, forward)
        } else {
            (tb, (ta - tb).rem_euclid(TAU))
        };
        for (quadrant, patch) in cylinder.sides.iter().enumerate() {
            let span = (quadrant as f64 * QUARTER, QUARTER);
            for (s0, sw) in ccw_intersect(span, image) {
                let rel0 = s0 - quadrant as f64 * QUARTER;
                let u0 = arc_parameter(rel0);
                let u1 = arc_parameter(rel0 + sw);
                if u1 - u0 <= 1e-12 {
                    continue;
                }
                lifted.push(CylinderPatchCurve {
                    patch: *patch,
                    arcs: vec![Curve {
                        degree: 1,
                        knots: vec![0., 0., 1., 1.],
                        control_points: vec![[u0, v0].to_vec(), [u1, v0].to_vec()],
                        weights: vec![1., 1.],
                        periodic: false,
                    }],
                });
            }
        }
    }
    lifted
}

/// Iso-v lines on all four side patches (full circle at height v0).
pub(super) fn lift_circle_side_full(
    cylinder: &CanonicalCylinder,
    v0: f64,
) -> Vec<CylinderPatchCurve> {
    cylinder
        .sides
        .iter()
        .map(|&patch| CylinderPatchCurve {
            patch,
            arcs: vec![Curve {
                degree: 1,
                knots: vec![0., 0., 1., 1.],
                control_points: vec![[0., v0].to_vec(), [1., v0].to_vec()],
                weights: vec![1., 1.],
                periodic: false,
            }],
        })
        .collect()
}

/// Clip the line `foot_uv + t * dir_uv` (t in model units along the axis) to
/// `[lo0, hi0]` and the unit square. Returns the surviving interval, or the
/// reason it fails: misses are silent, boundary-coincident lines, band-thin
/// clips and patch-corner touches are tangencies.
pub(super) enum LineClip {
    Miss,
    Tangent,
    Span(f64, f64),
}

pub(super) fn clip_line_rect(
    foot_uv: [f64; 2],
    dir_uv: [f64; 2],
    lo0: f64,
    hi0: f64,
    band: f64,
    band_uv: [f64; 2],
) -> LineClip {
    let mut lo = lo0;
    let mut hi = hi0;
    for k in 0..2 {
        let f = foot_uv[k];
        let d = dir_uv[k];
        if d.abs() <= 1e-30 {
            // Line parallel to this axis' domain edges.
            if f < -band_uv[k] || f > 1. + band_uv[k] {
                return LineClip::Miss;
            }
            if f.abs() <= band_uv[k] || (f - 1.).abs() <= band_uv[k] {
                // The line runs along the patch boundary within the band.
                return LineClip::Tangent;
            }
            continue;
        }
        let t0 = -f / d;
        let t1 = (1. - f) / d;
        lo = lo.max(t0.min(t1));
        hi = hi.min(t0.max(t1));
    }
    if hi < lo - band {
        return LineClip::Miss;
    }
    if hi - lo <= band {
        // Band-thin clip: a boundary touch, never a degenerate segment.
        return LineClip::Tangent;
    }
    // Patch-corner touch: a clip endpoint within the band of an edge in both
    // UV axes is a tangency, never a guessed corner segment endpoint.
    for t in [lo, hi] {
        let q = [foot_uv[0] + t * dir_uv[0], foot_uv[1] + t * dir_uv[1]];
        let near_u = q[0].abs() <= band_uv[0] || (q[0] - 1.).abs() <= band_uv[0];
        let near_v = q[1].abs() <= band_uv[1] || (q[1] - 1.).abs() <= band_uv[1];
        if near_u && near_v {
            return LineClip::Tangent;
        }
    }
    LineClip::Span(lo, hi)
}
