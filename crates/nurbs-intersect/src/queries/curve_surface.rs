use super::*;
mod curved;
mod quadric;

/// Enclosures on the original parameter clocks. The sign of the determinant
/// of [C', -Su, -Sv] is reported only for a strict interval uniqueness proof.
#[derive(Clone, Copy, Debug)]
pub struct CurveSurfaceEnclosure {
    pub uv_box: [f64; 4],
    pub position_bounds: [[f64; 2]; 3],
    pub crossing_sign: Option<i8>,
}
#[derive(Clone, Debug)]
pub enum CurveSurfaceComponent {
    Point {
        curve: CurvePoint,
        uv: [f64; 2],
        surface_residual: f64,
        enclosure: Option<CurveSurfaceEnclosure>,
    },
    Overlap {
        curve_interval: [f64; 2],
    },
}

/// Intersect a 3D curve with a finite retained surface. Affine rectangles
/// support coplanar clipping. On curved patches the original-coefficient
/// solver keeps uncertain, singular and budget-limited windows explicit.
pub fn curve_surface(
    curve: &Curve,
    surface: &Surface,
    options: Options,
) -> Result<Report<CurveSurfaceComponent>> {
    curve.validate()?;
    if curve.control_points[0].len() != 3 {
        return Err(invalid("Curve/surface requires a 3D curve"));
    }
    surface.validate()?;
    if surface.control_points[0][0].len() != 3 {
        return Err(invalid("Curve/surface requires a 3D surface"));
    }
    let options = options.validate()?;
    let Some(frame) = affine_frame(surface) else {
        return curved::intersect(curve, surface, options);
    };
    let normal = cross(frame.u, frame.v);
    let plane = Plane {
        normal,
        offset: dot(normal, frame.origin),
    };
    let source = curve_plane(curve, plane, options)?;
    let mut report = Report {
        components: vec![],
        unresolved: source.unresolved,
        boxes_visited: source.boxes_visited,
        bernstein_excluded: source.bernstein_excluded,
        coverage: source.coverage,
    };
    let inside = |uv: [f64; 2]| domain_clip::inside(&uv, &frame.domain);
    for component in source.components {
        match component {
            CurvePlaneComponent::Point(point) => {
                let uv = frame.project(point.point)?;
                if point.parameter_interval[0] < point.parameter_interval[1] {
                    let interval_curve =
                        curve.trim(point.parameter_interval[0], point.parameter_interval[1])?;
                    let hull: Vec<_> = interval_curve
                        .control_points
                        .iter()
                        .map(|p| frame.project(point3(p)))
                        .collect::<Result<_>>()?;
                    let outside = (0..2).any(|axis| {
                        hull.iter().all(|p| p[axis] < frame.domain[2 * axis])
                            || hull.iter().all(|p| p[axis] > frame.domain[2 * axis + 1])
                    });
                    if outside {
                        continue;
                    }
                    if !hull.iter().all(|p| inside(*p)) {
                        report.unresolved(
                            point.parameter_interval,
                            UnresolvedReason::BoundaryCrossing,
                        );
                        continue;
                    }
                }
                if inside(uv) {
                    let on_surface = surface.evaluate(uv[0], uv[1])?.point;
                    let delta = sub(on_surface, point.point);
                    let residual = dot(delta, delta).sqrt();
                    if residual <= options.distance_tolerance {
                        report.components.push(CurveSurfaceComponent::Point {
                            curve: point,
                            uv,
                            surface_residual: residual,
                            enclosure: None,
                        });
                    } else {
                        report.unresolved(
                            point.parameter_interval,
                            UnresolvedReason::NearCoincidence,
                        );
                    }
                }
            }
            CurvePlaneComponent::Overlap {
                parameter_interval, ..
            } => {
                let piece = curve.trim(parameter_interval[0], parameter_interval[1])?;
                let projected = domain_clip::projected(piece, frame)?;
                let intervals = match domain_clip::clip(
                    &projected,
                    frame.domain,
                    options,
                    &mut report.boxes_visited,
                ) {
                    Ok(ranges) => ranges,
                    Err(reason) => {
                        report.unresolved(parameter_interval, reason);
                        continue;
                    }
                };
                for pair in intervals {
                    let [a, b] = pair.map(|e| e.parameter());
                    let mut isolated = None;
                    let mut accepted = true;
                    for event in pair {
                        let t = event.parameter();
                        let point = point3(&curve.evaluate_validated(t)?.point);
                        let uv = event.constrain(frame.project(point)?);
                        if !inside(uv) {
                            accepted = false;
                            break;
                        }
                        let q = surface.evaluate_validated(uv[0], uv[1])?.point;
                        let residual = distance(point, q);
                        if !residual.is_finite() || residual > options.distance_tolerance {
                            accepted = false;
                            break;
                        }
                        if a == b {
                            isolated = Some(CurveSurfaceComponent::Point {
                                curve: CurvePoint {
                                    parameter: t,
                                    parameter_interval: event.bounds,
                                    point,
                                    plane_residual: plane.normalized()?.distance(point).abs(),
                                    contact: Contact::Boundary,
                                },
                                uv,
                                surface_residual: residual,
                                enclosure: None,
                            });
                            break;
                        }
                    }
                    if accepted {
                        report.components.push(isolated.unwrap_or(
                            CurveSurfaceComponent::Overlap {
                                curve_interval: [a, b],
                            },
                        ));
                    } else {
                        report.unresolved(
                            [pair[0].bounds[0], pair[1].bounds[1]],
                            UnresolvedReason::BoundaryCrossing,
                        );
                    }
                }
            }
        }
    }
    Ok(report)
}
