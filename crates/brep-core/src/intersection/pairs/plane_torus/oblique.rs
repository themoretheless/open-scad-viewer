//! Oblique and offset plane sections of a ring torus: closed quartic loops.
//!
//! The height `n . x` over the torus has exactly four critical points for a
//! unit normal `n` tilted off the axis by an angle of sine `s`: the maximum
//! and minimum at `+-(R s + r)` and two saddles at `+-(R s - r)`. A plane at
//! height `d` away from those levels therefore cuts a known number of closed
//! curves: none beyond `R s + r`, one between a saddle and an extremum, two
//! between the saddles. Tracing only has to find that many different loops
//! for the answer to be complete.
//!
//! At a saddle level the section is singular. This includes the Villarceau
//! pair (`d = 0`, `R s = r`, two circles meeting at two points). It stays
//! `TangencyOrMultipleRoot`, as does any plane too close to a critical level
//! for a traced curve to be kept off the saddle.
use super::*;
use crate::intersection::pairs::{
    LIFT_TOLERANCE, TRACE_TOLERANCE,
    implicit_trace::{Implicit, PlaneImplicit, TorusImplicit, trace_intersection},
    sphere_torus::traced_lift::{Other, lift_against},
};

pub(super) struct Section<'a> {
    pub(super) plane: &'a CanonicalPlane,
    pub(super) torus: &'a CanonicalTorus,
    pub(super) torus_model: &'a Model,
    /// Sine of the angle between the plane normal and the torus axis.
    pub(super) tilt: f64,
    pub(super) band: f64,
    pub(super) scale: f64,
}

impl Section<'_> {
    /// A traced curve stays within `TRACE_TOLERANCE` of both surfaces. When
    /// the plane is farther than this from every critical level, the curve
    /// cannot pass from one branch to the other through a saddle.
    fn gap(&self) -> f64 {
        (10. * TRACE_TOLERANCE).max(1e-6 * self.scale) + self.band
    }

    /// A function of a section point whose sign separates the two loops
    /// between the saddles; it has no zero on the section there.
    fn branch(&self, p: [f64; 3]) -> f64 {
        let (t, n) = (self.torus, self.plane.normal);
        let d = sub(p, t.center);
        if t.major * self.tilt > t.minor {
            // The two crossings of the tube lie on opposite sides of the
            // plane through the axis and the normal: at `e . x = 0` the
            // height is at least `R s - r` in magnitude.
            let e = cross(t.axis, n);
            dot(d, e) / self.tilt
        } else {
            // Both loops run around the hole, on opposite sides of the
            // profile angle that extremizes the height on each meridian.
            let z = dot(d, t.axis);
            let radial: [f64; 3] = std::array::from_fn(|k| d[k] - z * t.axis[k]);
            let rho = norm(radial);
            let along = dot(radial, n) / rho;
            z * along - (rho - t.major) * dot(n, t.axis)
        }
    }
}

/// Rectangle parameters of a point of the plane.
fn plane_uv(plane: &CanonicalPlane, p: &[f64]) -> [f64; 2] {
    let d = sub([p[0], p[1], p[2]], plane.origin);
    [
        dot(d, plane.u) / (plane.u_len * plane.u_len),
        dot(d, plane.v) / (plane.v_len * plane.v_len),
    ]
}

enum Placement {
    Inside,
    Outside,
    Crossing,
}

/// Position of a loop against the finite rectangle. A span of a spline lies
/// in the convex hull of `degree + 1` consecutive control points, so a loop
/// is outside when every span is beyond some edge, also when it runs around
/// the rectangle.
fn placement(plane: &CanonicalPlane, arcs: &[Curve]) -> Placement {
    let margin = [
        2. * TRACE_TOLERANCE / plane.u_len,
        2. * TRACE_TOLERANCE / plane.v_len,
    ];
    let inside = |p: &Vec<f64>| (0..2).all(|k| p[k] > margin[k] && p[k] < 1. - margin[k]);
    let beyond = |hull: &[Vec<f64>]| {
        (0..2).any(|k| {
            hull.iter().all(|p| p[k] < -margin[k]) || hull.iter().all(|p| p[k] > 1. + margin[k])
        })
    };
    if arcs.iter().all(|c| c.control_points.iter().all(inside)) {
        Placement::Inside
    } else if arcs
        .iter()
        .all(|c| c.control_points.windows(c.degree + 1).all(beyond))
    {
        Placement::Outside
    } else {
        Placement::Crossing
    }
}

pub(super) fn section(
    s: &Section<'_>,
    mut report: Report<PlaneTorusComponent>,
    domain: Vec<f64>,
) -> Result<Report<PlaneTorusComponent>> {
    let (plane, torus) = (s.plane, s.torus);
    let height = dot(plane.normal, sub(plane.origin, torus.center)).abs();
    let extremum = torus.major * s.tilt + torus.minor;
    let saddle = (torus.major * s.tilt - torus.minor).abs();
    if height > extremum + s.band {
        return Ok(report);
    }
    if (height - extremum).abs() <= s.gap() || (height - saddle).abs() <= s.gap() {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let expected = if height < saddle { 2 } else { 1 };
    let ring = TorusImplicit {
        center: torus.center,
        frame: [torus.frame[0], torus.frame[1], torus.axis],
        major: torus.major,
        minor: torus.minor,
    };
    let sheet = || PlaneImplicit {
        origin: plane.origin,
        normal: plane.normal,
    };
    // Seed lines: profile circles (the polar parameter covers a full turn).
    let seed = |theta: f64, phi: f64| -> [f64; 3] {
        let (sp, cp) = (2. * theta).sin_cos();
        let (sr, cr) = phi.sin_cos();
        let rho = torus.major + torus.minor * cp;
        std::array::from_fn(|k| {
            torus.center[k]
                + rho * (cr * torus.frame[0][k] + sr * torus.frame[1][k])
                + torus.minor * sp * torus.axis[k]
        })
    };
    let loops =
        match trace_intersection(&ring, &sheet(), seed, s.scale, torus.minor, TRACE_TOLERANCE) {
            Ok(loops) => loops,
            Err(e) => {
                let reason = if e.message.contains("tangency") {
                    UnresolvedReason::TangencyOrMultipleRoot
                } else {
                    UnresolvedReason::UnsupportedSurface
                };
                report.unresolved(domain, reason);
                return Ok(report);
            }
        };
    if loops.len() != expected {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    }
    if expected == 2 {
        // The count proves completeness only for two different loops.
        let mut sides = [0_f64; 2];
        for (side, l) in sides.iter_mut().zip(&loops) {
            for piece in &l.pieces {
                let [lo, hi] = piece.domain();
                let p = piece.evaluate(0.5 * (lo + hi))?.point;
                let value = s.branch([p[0], p[1], p[2]]);
                if value.abs() > side.abs() {
                    *side = value;
                }
            }
        }
        if sides[0] * sides[1] >= 0. || sides.iter().any(|x| x.abs() <= s.gap()) {
            report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
            return Ok(report);
        }
    }
    for l in loops {
        // The rectangle chart is affine, so mapping the control points gives
        // the exact pcurve of the orthogonal projection onto the plane.
        let arcs: Vec<Curve> = l
            .pieces
            .iter()
            .map(|piece| Curve {
                control_points: piece
                    .control_points
                    .iter()
                    .map(|p| plane_uv(plane, p).to_vec())
                    .collect(),
                ..piece.clone()
            })
            .collect();
        match placement(plane, &arcs) {
            Placement::Inside => {}
            Placement::Outside => continue,
            Placement::Crossing => {
                report.unresolved(domain.clone(), UnresolvedReason::BoundaryCrossing);
                continue;
            }
        }
        let Ok((lift, deviation)) = lift_against(
            Other::Torus(torus),
            s.torus_model,
            &|_| Box::new(sheet()) as Box<dyn Implicit>,
            &l.pieces,
        ) else {
            report.unresolved(domain.clone(), UnresolvedReason::UnsupportedSurface);
            continue;
        };
        debug_assert!(deviation <= LIFT_TOLERANCE);
        report.components.push(PlaneTorusComponent::Traced {
            pieces: l.pieces,
            distance_bound: l.distance_bound,
            spans: l.spans,
            complete: true,
            plane_uv: vec![PlanePatchCurve { patch: 0, arcs }],
            torus_uv: lift
                .into_iter()
                .map(|(patch, arcs)| TorusPatchCurve { patch, arcs })
                .collect(),
            // The projection onto the plane moves a point of the piece by at
            // most `distance_bound`, and the piece is that close to the torus.
            lift_deviation: deviation.max(2. * l.distance_bound),
        });
    }
    // `complete` speaks about the finite operands: a loop left unresolved
    // means the listed ones are not all of them.
    if !report.unresolved.is_empty() {
        for component in &mut report.components {
            if let PlaneTorusComponent::Traced { complete, .. } = component {
                *complete = false;
            }
        }
    }
    Ok(report)
}
