use super::*;

#[derive(Clone, Debug)]
pub enum ConeTorusComponent {
    /// Transverse intersection: the exact circle plus both UV lifts.
    Circle {
        /// Exact rational full circle: degree 2, knots 0..=4, four 90-degree
        /// arcs with weights cos(pi/4).
        curve: Curve,
        center: [f64; 3],
        radius: f64,
        /// Unit cone axis (the circle plane normal).
        normal: [f64; 3],
        cone_uv: Vec<CylinderPatchCurve>,
        torus_uv: Vec<TorusPatchCurve>,
        /// Worst residual over 16 circle samples against the cone side
        /// profile or cap plane equation and the scaled torus implicit
        /// equation.
        max_sample_residual: f64,
    },
    /// General (tilted or offset) contact with the torus strictly between
    /// the cap planes (and away from the apex): closed loops on the side
    /// wall, traced and certified within `distance_bound` of both
    /// surfaces; `complete` says whether the set is certified complete (on
    /// the cone side charts). UV lifts cut at the patch seams, certified
    /// within `lift_deviation` of the other surface.
    Traced {
        pieces: Vec<Curve>,
        distance_bound: f64,
        spans: usize,
        complete: bool,
        cone_uv: Vec<CylinderPatchCurve>,
        torus_uv: Vec<TorusPatchCurve>,
        lift_deviation: f64,
    },
}

/// Where a resolved circle sits on the cone boundary.
#[derive(Clone, Copy)]
pub(super) enum CircleSite {
    /// On the side wall: radius is the linearly interpolated rho(axial).
    Side,
    /// On a ring cap disk (slot 0 bottom, slot 1 top) with the circle radius.
    Cap(usize, f64),
}


/// Exact circle component at torus-axial height `z` (measured along the
/// torus's own axis), with UV lifts on both surfaces and a 16-sample
/// residual bound.
pub(super) fn circle_component(
    cone: &CanonicalCone,
    torus: &CanonicalTorus,
    z: f64,
    site: CircleSite,
) -> Result<ConeTorusComponent> {
    let center = std::array::from_fn(|k| torus.center[k] + z * torus.axis[k]);
    let (radius, cone_uv) = match site {
        CircleSite::Side => {
            // Side patches: u sweeps the quadrant, v runs bottom ring to top
            // ring, so the circle is the iso-v line v = axial / h on each.
            let axial = dot(sub(center, cone.bottom), cone.axis);
            let v0 = axial / cone.height;
            let radius = cone.r_bottom + cone.slope * axial;
            let arcs = vec![Curve {
                degree: 1,
                knots: vec![0., 0., 1., 1.],
                control_points: vec![[0., v0].to_vec(), [1., v0].to_vec()],
                weights: vec![1., 1.],
                periodic: false,
            }];
            (
                radius,
                cone.sides
                    .iter()
                    .map(|&patch| CylinderPatchCurve {
                        patch,
                        arcs: arcs.clone(),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        CircleSite::Cap(slot, rho) => {
            let face = cone.caps[slot].ok_or_else(|| invalid("cap circle needs a cap face"))?;
            let ring_r = if slot == 0 { cone.r_bottom } else { cone.r_top };
            // Cap UV maps the plane as [1/2 + x/(2R), 1/2 + y/(2R)] at that
            // ring's radius: an exact UV circle of radius rho/(2R).
            (
                rho,
                vec![CylinderPatchCurve {
                    patch: face,
                    arcs: circle_arcs([0.5, 0.5], rho / (2. * ring_r), 0., TAU),
                }],
            )
        }
    };
    let curve = circle_curve(center, radius, cone.frame[0], cone.frame[1]);
    // Torus lift: the iso-v parallel at the exact profile angle.
    let profile = z.atan2(radius - torus.major).rem_euclid(TAU);
    let torus_uv = lift_parallel(torus, profile, &[(0., TAU)]);
    let mut max_sample_residual = 0_f64;
    for i in 0..16 {
        let point = point3(&curve.evaluate(i as f64 / 4.)?.point);
        let cone_residual = match site {
            CircleSite::Side => {
                let rel = sub(point, cone.bottom);
                let a = dot(rel, cone.axis);
                let perp = sub(rel, cone.axis.map(|x| x * a));
                (perp[0].hypot(perp[1]).hypot(perp[2]) - (cone.r_bottom + cone.slope * a)).abs()
            }
            CircleSite::Cap(slot, _) => {
                let q = if slot == 0 { 0. } else { cone.height };
                (dot(sub(point, cone.bottom), cone.axis) - q).abs()
            }
        };
        max_sample_residual = max_sample_residual
            .max(cone_residual)
            .max(torus_residual(torus, point));
    }
    Ok(ConeTorusComponent::Circle {
        curve,
        center,
        radius,
        normal: cone.axis,
        cone_uv,
        torus_uv,
        max_sample_residual,
    })
}

/// Analytic cone/torus intersection of a canonical conical frustum solid and
/// a canonical ring-torus solid, coaxial configuration only (either axis
/// orientation). Non-canonical operands and clearly tilted or off-axis pairs
/// are explicit unsupported regions, never a numerical fallback;
/// recognition-scale near-coaxial bands, the meridian line/circle tangency,
/// rim contacts and cap-plane tube tangencies stay unresolved — tangent
/// contacts are never guessed. Provable misses (the line missing the
/// meridian circle, roots beyond the finite height, cap circles outside the
/// ring disks) resolve empty.
pub fn intersect_cone_torus(
    cone_model: &Model,
    torus_model: &Model,
    options: Options,
) -> Result<Report<ConeTorusComponent>> {
    let options = options.validate()?;
    let _ = options;
    let mut report = Report::default();
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let (Some(cone), Some(torus)) = (recognize_cone(cone_model)?, recognize_torus(torus_model)?)
    else {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    };
    report.boxes_visited = 1;
    let delta = sub(torus.center, cone.bottom);
    let terms = cone.height
        + cone.r_bottom
        + cone.r_top
        + torus.major
        + torus.minor
        + delta.iter().map(|v| v.abs()).fold(0., f64::max)
        + 1.;
    // Outward binary64 classification band: both recognition deviations plus
    // a rounding allowance on the axial coordinates and radii.
    let band = cone.error + torus.error + 16. * f64::EPSILON * terms;
    // Axis parallelism is certified, never forced: pure-rounding direction
    // disagreement snaps to parallel, recognition-scale tilt reports
    // near_coincidence, and a clearly tilted pair is the unsupported general
    // (quartic) case.
    let direction = cross(cone.axis, torus.axis);
    let tilt = direction[0].hypot(direction[1]).hypot(direction[2]);
    let axis_snap =
        64. * f64::EPSILON + cone.error / cone.height + torus.error / (2. * torus.major);
    if tilt > axis_snap {
        if tilt <= RECOGNITION {
            report.unresolved(domain, UnresolvedReason::NearCoincidence);
            return Ok(report);
        }
        return general(
            report,
            domain,
            Pair {
                cone_model,
                torus_model,
                cone: &cone,
                torus: &torus,
            },
            band,
            terms,
        );
    }
    // Coaxiality: a center-line distance at pure rounding scale snaps to
    // zero; a recognition-scale offset is near_coincidence, never forced;
    // a clear offset is the unsupported general (quartic) configuration.
    let along = dot(delta, cone.axis);
    let perp = sub(delta, cone.axis.map(|x| x * along));
    let d_perp = crate::intersection::pairs::scaled_norm(perp);
    let dist_snap = 64. * f64::EPSILON * terms + cone.error + torus.error;
    if d_perp > dist_snap {
        if d_perp <= RECOGNITION * terms {
            report.unresolved(domain, UnresolvedReason::NearCoincidence);
            return Ok(report);
        }
        return general(
            report,
            domain,
            Pair {
                cone_model,
                torus_model,
                cone: &cone,
                torus: &torus,
            },
            band,
            terms,
        );
    }
    coaxial_circles(report, domain, &cone, &torus, band)
}

fn rim_touches_torus(cone: &CanonicalCone, torus: &CanonicalTorus, z_bottom: f64, orientation: f64, band: f64) -> bool {
    [(0., cone.r_bottom), (cone.height, cone.r_top)].into_iter().any(|(height, radius)| {
        let z = z_bottom + orientation * height;
        let radial_gap = radius - torus.major;
        let distance = (radial_gap * radial_gap + z * z).sqrt();
        (distance - torus.minor).abs() <= band
    })
}

fn coaxial_circles(
    mut report: Report<ConeTorusComponent>,
    domain: Vec<f64>,
    cone: &CanonicalCone,
    torus: &CanonicalTorus,
    band: f64,
) -> Result<Report<ConeTorusComponent>> {
    let (r, big_r) = (torus.minor, torus.major);
    let (r_b, m, h) = (cone.r_bottom, cone.slope, cone.height);
    // Orientation: the torus-axial height of the point at cone-axial t is
    // z(t) = z_b + s t with s = +-1 the axes' relative orientation; the
    // meridian circle is symmetric in z, so the sign enters only the height
    // map and the torus profile angles.
    let s = if dot(cone.axis, torus.axis) >= 0. {
        1.
    } else {
        -1.
    };
    let z_b = dot(sub(cone.bottom, torus.center), torus.axis);
    let mut tangency = false;
    let mut found: Vec<(f64, CircleSite)> = Vec::new();
    // Meridian line (rho, z) = (r_b + m t, z_b + s t) against the circle
    // (rho - R)^2 + z^2 = r^2: the quadratic (1+m^2) t^2 + 2 B t + C = 0
    // with B = (r_b - R) m + z_b s and discriminant r^2 (1+m^2) - D^2,
    // D = (R - r_b) s + z_b m the signed cross of center-minus-line-point
    // with the line direction — the line passes the circle center at
    // distance |D| / sqrt(1+m^2).
    let k2 = 1. + m * m;
    let cross_d = (big_r - r_b) * s + z_b * m;
    let dist = cross_d.abs() / k2.sqrt();
    if dist > r + band {
        // Provable miss: the line clears the meridian circle.
    } else if (dist - r).abs() <= band {
        // Tangent line: a double root. Only a tangency whose foot lands on
        // the finite side segment belongs to this surface; beyond it the
        // rim bands below own the contact.
        let foot = ((big_r - r_b) * m - z_b * s) / k2;
        if (-band..=h + band).contains(&foot) {
            tangency = true;
        }
    } else {
        // Two distinct roots t = (-B +- sqrt(r^2 k2 - D^2)) / k2.
        let b = (r_b - big_r) * m + z_b * s;
        let disc2 = r * r * k2 - cross_d * cross_d;
        if !disc2.is_finite() || disc2 <= 0. {
            // Defensive: the band comparisons above should have caught every
            // tangency; a non-positive discriminant here is rounding spill
            // and stays unresolved rather than guessed.
            tangency = true;
        } else {
            let disc = disc2.sqrt();
            for sign in [1., -1.] {
                let t = (-b + sign * disc) / k2;
                if !(-band..=h + band).contains(&t) {
                    // Provably beyond a ring plane: honestly absent.
                    continue;
                }
                // A root within the band of a ring plane is the rim contact.
                if t.abs() <= band || (t - h).abs() <= band {
                    tangency = true;
                    continue;
                }
                // A root whose radius collapses into the band would be the
                // apex/pole degeneracy: unreachable for a canonical strict
                // ring torus (the meridian circle stays at rho >= R - r),
                // kept as an honest guard, never guessed through.
                let rho = r_b + m * t;
                if rho <= band {
                    tangency = true;
                    continue;
                }
                found.push((z_b + s * t, CircleSite::Side));
            }
        }
    }
    tangency |= rim_touches_torus(cone, torus, z_b, s, band);
    // Cap-plane contacts: the ring plane at torus-axial height h_c cuts the
    // tube at the circles of radii R +- sqrt(r^2 - h_c^2) — the plane/torus
    // perpendicular branch, reduced to the ring disk.
    for slot in 0..2 {
        if cone.caps[slot].is_none() {
            continue;
        }
        let t_cap = if slot == 0 { 0. } else { h };
        let r_ring = if slot == 0 { r_b } else { cone.r_top };
        let h_c = z_b + s * t_cap;
        let ah = h_c.abs();
        if ah > r + band {
            // Provable miss: the whole band clears the minor radius.
            continue;
        }
        if ah >= (r - band).max(0.) {
            // Tangent plane, or a band straddling it: never a guessed circle.
            tangency = true;
            continue;
        }
        let s2 = r * r - h_c * h_c;
        if !s2.is_finite() || s2 <= 0. {
            tangency = true;
            continue;
        }
        let root = s2.sqrt();
        if big_r - root <= band {
            // Inner-radius collapse (a pole degeneracy): unreachable for a
            // canonical strict ring torus (R - r >= 1e-5), kept unresolved,
            // never guessed.
            tangency = true;
            continue;
        }
        for side in [1., -1.] {
            let rho = big_r + side * root;
            if rho > r_ring + band {
                // Provably outside the ring disk: honestly absent.
                continue;
            }
            if (rho - r_ring).abs() <= band {
                // Rim tangency: the cap circle meets the side wall.
                tangency = true;
                continue;
            }
            found.push((h_c, CircleSite::Cap(slot, rho)));
        }
    }
    if tangency {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
    }
    // Deterministic order: by torus-axial height, then by radius.
    let radius_of = |site: &CircleSite| match site {
        CircleSite::Side => 0.,
        CircleSite::Cap(_, rho) => *rho,
    };
    found.sort_by(|x, y| {
        x.0.total_cmp(&y.0)
            .then(radius_of(&x.1).total_cmp(&radius_of(&y.1)))
    });
    for (z, site) in found {
        report
            .components
            .push(circle_component(cone, torus, z, site)?);
    }
    Ok(report)
}

/// The two operands of a cone/torus intersection: their models and
/// canonical forms.
#[derive(Clone, Copy)]
struct Pair<'a> {
    cone_model: &'a Model,
    torus_model: &'a Model,
    cone: &'a CanonicalCone,
    torus: &'a CanonicalTorus,
}

/// The traced wall contact handed to [`capped`]: the wall and ring
/// implicits, the wall loops and whether they are provably complete.
struct WallContact<'a> {
    wall: &'a crate::intersection::pairs::implicit_trace::ConeImplicit,
    ring: &'a crate::intersection::pairs::implicit_trace::TorusImplicit,
    loops: Vec<Vec<Curve>>,
    complete: bool,
}

/// General tilted or offset pair. Only a torus strictly between the cap
/// planes and on the authored nappe's side of the apex is handled: then every
/// contact is a closed loop on the side wall.
fn general(
    mut report: Report<ConeTorusComponent>,
    domain: Vec<f64>,
    pair: Pair<'_>,
    band: f64,
    terms: f64,
) -> Result<Report<ConeTorusComponent>> {
    let Pair {
        cone_model,
        torus_model,
        cone,
        torus,
    } = pair;
    let s = dot(sub(torus.center, cone.bottom), cone.axis);
    let c = dot(torus.axis, cone.axis).clamp(-1., 1.);
    let reach = torus.major * (1. - c * c).sqrt() + torus.minor;
    let apex = -cone.r_bottom / cone.slope;
    if s - reach > cone.height + band || s + reach < -band {
        return Ok(report);
    }
    if (s - reach..=s + reach).contains(&apex) {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    }
    let reaches_cap = s - reach <= band || s + reach >= cone.height - band;
    let frame = [cone.frame[0], cone.frame[1], cone.axis];
    let wall = crate::intersection::pairs::implicit_trace::ConeImplicit {
        bottom: cone.bottom,
        frame,
        r_bottom: cone.r_bottom,
        slope: cone.slope,
    };
    let ring = crate::intersection::pairs::implicit_trace::TorusImplicit {
        center: torus.center,
        frame: [torus.frame[0], torus.frame[1], torus.axis],
        major: torus.major,
        minor: torus.minor,
    };
    let seed = |theta: f64, phi: f64| -> [f64; 3] {
        let z = (theta / std::f64::consts::PI) * cone.height;
        let rho = cone.r_bottom + cone.slope * z;
        let (sp, cp) = phi.sin_cos();
        std::array::from_fn(|k| cone.bottom[k] + rho * (cp * frame[0][k] + sp * frame[1][k]) + z * frame[2][k])
    };
    let feature = torus.minor.min(cone.r_bottom.min(cone.r_top).max(1e-3));
    let loops = match crate::intersection::pairs::implicit_trace::trace_intersection(&wall, &ring, seed, terms, feature, crate::intersection::pairs::TRACE_TOLERANCE) {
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
    let all: Vec<Vec<Curve>> = loops.iter().map(|l| l.pieces.clone()).collect();
    let complete = crate::intersection::pairs::sphere_torus::completeness::certify_complete_on_cone(
        cone,
        cone_model,
        &crate::intersection::pairs::sphere_torus::completeness::Quadric::Torus(torus),
        &all,
    );
    if reaches_cap {
        return capped(
            report,
            domain,
            pair,
            WallContact {
                wall: &wall,
                ring: &ring,
                loops: all,
                complete,
            },
            terms,
        );
    }
    if loops.is_empty() {
        if !complete {
            report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        }
        return Ok(report);
    }
    for l in loops {
        let Ok((side, ring, lift_deviation)) = crate::intersection::pairs::sphere_torus::traced_lift::lift_pair(
            crate::intersection::pairs::sphere_torus::traced_lift::Other::Cone(cone),
            cone_model,
            crate::intersection::pairs::sphere_torus::traced_lift::Other::Torus(torus),
            torus_model,
            &l.pieces,
        ) else {
            report.components.clear();
            report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
            return Ok(report);
        };
        report.components.push(ConeTorusComponent::Traced {
            pieces: l.pieces,
            distance_bound: l.distance_bound,
            spans: l.spans,
            complete,
            cone_uv: side.into_iter().map(|(patch, arcs)| CylinderPatchCurve { patch, arcs }).collect(),
            torus_uv: ring.into_iter().map(|(patch, arcs)| TorusPatchCurve { patch, arcs }).collect(),
            lift_deviation,
        });
    }
    Ok(report)
}

/// The torus reaches a cap plane of the frustum: as for the cylinder, with
/// ring caps of radii `r_bottom` and `r_top`.
fn capped(
    mut report: Report<ConeTorusComponent>,
    domain: Vec<f64>,
    pair: Pair<'_>,
    contact: WallContact<'_>,
    terms: f64,
) -> Result<Report<ConeTorusComponent>> {
    let Pair {
        cone_model,
        torus_model,
        cone,
        torus,
    } = pair;
    let WallContact {
        wall,
        ring,
        loops: wall_loops,
        complete: wall_complete,
    } = contact;
    let refuse = |mut report: Report<ConeTorusComponent>, reason| {
        report.components.clear();
        report.unresolved(domain.clone(), reason);
        Ok(report)
    };
    let frame = [cone.frame[0], cone.frame[1], cone.axis];
    let mut caps: [Vec<Vec<Curve>>; 2] = [Vec::new(), Vec::new()];
    let mut planes = Vec::new();
    for (slot, cap_loops) in caps.iter_mut().enumerate() {
        let (z, r) = if slot == 0 { (0., cone.r_bottom) } else { (cone.height, cone.r_top) };
        let origin: [f64; 3] = std::array::from_fn(|k| cone.bottom[k] + z * cone.axis[k]);
        let plane = crate::intersection::pairs::implicit_trace::PlaneImplicit { origin, normal: cone.axis };
        let reach = 1.5 * r.max(cone.r_bottom.max(cone.r_top));
        let seed = |theta: f64, phi: f64| -> [f64; 3] {
            let rr = reach * theta / std::f64::consts::PI;
            let (sp, cp) = phi.sin_cos();
            std::array::from_fn(|k| origin[k] + rr * (cp * frame[0][k] + sp * frame[1][k]))
        };
        match crate::intersection::pairs::implicit_trace::trace_intersection(&plane, ring, seed, terms, torus.minor, crate::intersection::pairs::TRACE_TOLERANCE) {
            Ok(loops) => *cap_loops = loops.into_iter().map(|l| l.pieces).collect(),
            Err(e) if e.message.contains("tangency") => {
                return refuse(report, UnresolvedReason::TangencyOrMultipleRoot);
            }
            Err(_) => return refuse(report, UnresolvedReason::UnsupportedSurface),
        }
        planes.push(plane);
    }
    let complete = wall_complete
        && crate::intersection::pairs::sphere_torus::completeness::certify_complete_on_cone_caps(
            cone,
            cone_model,
            &crate::intersection::pairs::sphere_torus::completeness::Quadric::Torus(torus),
            &caps,
        );
    let slab = crate::intersection::pairs::sphere_cylinder::capped::Slab {
        origin: cone.bottom,
        frame,
        planes: [(0., cone.r_bottom), (cone.height, cone.r_top)],
    };
    let Ok(cycles) = crate::intersection::pairs::sphere_cylinder::capped::capped_cycles_in(
        crate::intersection::pairs::sphere_cylinder::capped::CapContacts::Traced(&caps),
        &slab,
        &wall_loops,
    ) else {
        return refuse(report, UnresolvedReason::UnsupportedSurface);
    };
    for cycle in cycles {
        let mut bound = 0_f64;
        for piece in &cycle {
            let [lo, hi] = piece.domain();
            let m = piece.evaluate(0.5 * (lo + hi))?.point;
            let d = sub([m[0], m[1], m[2]], cone.bottom);
            let z = dot(d, cone.axis);
            let rho = dot(d, frame[0]).hypot(dot(d, frame[1]));
            let to_wall = (rho - cone.r_bottom - cone.slope * z).abs() / cone.slope.hypot(1.);
            let surface: &dyn crate::intersection::pairs::implicit_trace::Implicit = if to_wall <= z.abs().min((z - cone.height).abs()) {
                wall
            } else {
                &planes[usize::from(z > 0.5 * cone.height)]
            };
            match crate::intersection::pairs::implicit_trace::certify_curve([ring, surface], piece, crate::intersection::pairs::TRACE_TOLERANCE)? {
                Some(b) => bound = bound.max(b),
                None => return refuse(report, UnresolvedReason::UnsupportedSurface),
            }
        }
        let Ok((side, ring_uv, lift_deviation)) = crate::intersection::pairs::sphere_torus::traced_lift::lift_pair(
            crate::intersection::pairs::sphere_torus::traced_lift::Other::Cone(cone),
            cone_model,
            crate::intersection::pairs::sphere_torus::traced_lift::Other::Torus(torus),
            torus_model,
            &cycle,
        ) else {
            return refuse(report, UnresolvedReason::UnsupportedSurface);
        };
        report.components.push(ConeTorusComponent::Traced {
            spans: cycle.iter().map(|c| c.control_points.len() / 3).sum(),
            pieces: cycle,
            distance_bound: bound,
            complete,
            cone_uv: side.into_iter().map(|(patch, arcs)| CylinderPatchCurve { patch, arcs }).collect(),
            torus_uv: ring_uv.into_iter().map(|(patch, arcs)| TorusPatchCurve { patch, arcs }).collect(),
            lift_deviation,
        });
    }
    if report.components.is_empty() && !complete {
        return refuse(report, UnresolvedReason::UnsupportedSurface);
    }
    Ok(report)
}
