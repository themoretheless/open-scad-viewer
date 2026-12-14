//! Intersect a retained section with a finite affine chart. The two output
//! traces use the same clock. Project all rational poles, never a sample fit.
//! Only the root classification on the projected curve is exact. The plane,
//! inverse chart and converted trace use binary64, so coverage is numerical.
use super::*;
mod affine_projection;

type Decision<T> = std::result::Result<T, UnresolvedReason>;
const NUMERIC: UnresolvedReason = UnresolvedReason::NearCoincidence;
const BUDGET: UnresolvedReason = UnresolvedReason::BudgetExceeded;

use super::domain_clip::{clip, inside, projected};

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if t == 0. {
        a
    } else if t == 1. {
        b
    } else {
        a + (b - a) * t
    }
}

fn restrict(trace: &SurfaceTrace, [s, t]: [f64; 2]) -> Decision<SurfaceTrace> {
    if [s, t] == [0., 1.] {
        return Ok(trace.clone());
    }
    let mut out = trace.clone();
    match &mut out {
        SurfaceTrace::Line { start, end, .. } => {
            let at = |f| std::array::from_fn(|i| lerp(start[i], end[i], f));
            (*start, *end) = (at(s), at(t));
        }
        SurfaceTrace::Ruled {
            u_interval: range, ..
        }
        | SurfaceTrace::RuledU {
            v_interval: range, ..
        } => {
            *range = [s, t].map(|f| lerp(range[0], range[1], f));
        }
        SurfaceTrace::Pcurve { uv_curve, .. } => {
            let [a, b] = uv_curve.domain();
            *uv_curve = uv_curve
                .trim(lerp(a, b, s), lerp(a, b, t))
                .map_err(|_| NUMERIC)?;
        }
    }
    Ok(out)
}

struct Target<'a> {
    surface: &'a Surface,
    frame: AffineFrame,
    plane: Plane,
    swapped: bool,
    options: Options,
    projection: Option<affine_projection::Map>,
}

impl Target<'_> {
    fn pair<T>(&self, a: T, b: T) -> (T, T) {
        if self.swapped { (b, a) } else { (a, b) }
    }

    fn point(&self, source: SurfacePoint) -> Decision<Option<SurfaceSurfaceComponent>> {
        let uv = self.frame.project(source.point).map_err(|_| NUMERIC)?;
        self.point_at(source, uv)
    }

    fn point_at(
        &self,
        source: SurfacePoint,
        uv: [f64; 2],
    ) -> Decision<Option<SurfaceSurfaceComponent>> {
        if !inside(&uv, &self.frame.domain) {
            return Ok(None);
        }
        let point = self
            .surface
            .evaluate(uv[0], uv[1])
            .map_err(|_| NUMERIC)?
            .point;
        let residual = distance(source.point, point);
        if !residual.is_finite() || residual > self.options.distance_tolerance {
            return Err(NUMERIC);
        }
        let (first, second) = self.pair(
            source,
            SurfacePoint {
                uv,
                point,
                plane_residual: self.plane.distance(point).abs(),
            },
        );
        Ok(Some(SurfaceSurfaceComponent::Point {
            first,
            second,
            residual,
        }))
    }

    fn project(
        &self,
        trace: &SurfaceTrace,
        boxes: &mut usize,
    ) -> Decision<Vec<SurfaceSurfaceComponent>> {
        let uv = match (trace, &self.projection) {
            (SurfaceTrace::Pcurve { uv_curve, .. }, Some(map)) => {
                map.apply(uv_curve).ok_or(NUMERIC)?
            }
            _ => projected(
                trace
                    .to_curve()
                    .map_err(|_| UnresolvedReason::UnsupportedSurface)?,
                self.frame,
            )
            .map_err(|_| NUMERIC)?,
        };
        let [lo, hi] = uv.domain();
        let intervals = clip(&uv, self.frame.domain, self.options, boxes)?;
        let mut result = Vec::new();
        for events in intervals {
            let [a, b] = events.map(|e| e.parameter());
            let fraction = [a, b].map(|t| (t - lo) / (hi - lo));
            if a == b {
                let p = trace.evaluate(fraction[0]).map_err(|_| NUMERIC)?;
                let projected = self.frame.project(p.point).map_err(|_| NUMERIC)?;
                result.push(
                    self.point_at(p, events[0].constrain(projected))?
                        .ok_or(UnresolvedReason::BoundaryCrossing)?,
                );
                continue;
            }
            let mut path = uv.trim(a, b).map_err(|_| NUMERIC)?;
            for p in &mut path.control_points {
                p.truncate(2);
            }
            let domain = self.frame.domain;
            // Move a rounded intersection endpoint onto its clipping edge
            // only when the common XYZ replay below accepts the displacement.
            let last = path.control_points.len() - 1;
            for (i, event) in [0, last].into_iter().zip(events) {
                let p = &mut path.control_points[i];
                let end = event.constrain([p[0], p[1]]);
                p.copy_from_slice(&end);
            }
            if !path.control_points.iter().all(|p| inside(p, &domain)) {
                return Err(UnresolvedReason::BoundaryCrossing);
            }
            let source = restrict(trace, fraction)?;
            let multiplicity = match trace {
                SurfaceTrace::Pcurve { multiplicity, .. } => *multiplicity,
                _ => None,
            };
            let target = SurfaceTrace::Pcurve {
                surface: self.surface.clone(),
                plane: Some(self.plane),
                uv_curve: path,
                multiplicity,
            };
            let mut maximum = 0_f64;
            for i in 0..=8 {
                let at = |t: &SurfaceTrace| t.evaluate(f64::from(i) / 8.).map_err(|_| NUMERIC);
                let (p, q) = (at(&source)?, at(&target)?);
                for value in [
                    distance(p.point, q.point),
                    p.plane_residual,
                    q.plane_residual,
                ] {
                    if !value.is_finite() || value > self.options.distance_tolerance {
                        return Err(NUMERIC);
                    }
                    maximum = maximum.max(value);
                }
            }
            let (first, second) = self.pair(Box::new(source), Box::new(target));
            result.push(SurfaceSurfaceComponent::Curve {
                first,
                second,
                max_sample_residual: maximum,
            });
        }
        Ok(result)
    }
}

pub(super) fn intersect(
    source: &Surface,
    surface: &Surface,
    frame: AffineFrame,
    swapped: bool,
    options: Options,
) -> Result<Report<SurfaceSurfaceComponent>> {
    let normal = cross(frame.u, frame.v);
    let plane = Plane {
        normal,
        offset: dot(normal, frame.origin),
    };
    let mut target = Target {
        surface,
        frame,
        plane: plane.normalized()?,
        swapped,
        options,
        projection: None,
    };
    let section = surface_plane(source, plane, options)?;
    let mut report = Report {
        boxes_visited: section.boxes_visited,
        bernstein_excluded: section.bernstein_excluded,
        ..Report::default()
    };
    let count = source.control_points.len() * source.control_points[0].len();
    if section.components.iter().any(|component| {
        matches!(
            component,
            SurfacePlaneComponent::Curve {
                trace: SurfaceTrace::Pcurve { .. },
                ..
            }
        )
    }) && count <= 4096
        && report.boxes_visited + count + section.components.len() <= options.max_boxes
    {
        target.projection = affine_projection::Map::prove(source, surface);
        report.boxes_visited += count;
    }
    let box_pair = |d: &[f64]| {
        if swapped {
            [&frame.domain[..], d].concat()
        } else {
            [d, &frame.domain[..]].concat()
        }
    };
    for pending in section.unresolved {
        report.unresolved(box_pair(&pending.parameter_box), pending.reason);
    }
    for component in section.components {
        if report.boxes_visited >= options.max_boxes {
            report.unresolved(box_pair(&surface_domain(source)), BUDGET);
            break;
        }
        report.boxes_visited += 1;
        let (domain, decision) = match component {
            SurfacePlaneComponent::Curve {
                trace,
                parameter_box,
                ..
            } => (
                parameter_box,
                target.project(&trace, &mut report.boxes_visited),
            ),
            SurfacePlaneComponent::Point(point) => (
                surface_domain(source),
                target.point(point).map(|p| p.into_iter().collect()),
            ),
            SurfacePlaneComponent::Overlap { parameter_box, .. } => {
                (parameter_box, Err(UnresolvedReason::CoincidentTrim))
            }
        };
        match decision {
            Ok(components) => report.components.extend(components),
            Err(reason) => report.unresolved(box_pair(&domain), reason),
        }
    }
    Ok(report)
}
