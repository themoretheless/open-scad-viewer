use super::*;

pub(super) fn invalid(message: &str) -> Error {
    Error::new("BREP_ANALYTIC_SS_INVALID", message)
}

pub(super) fn normalize(a: [f64; 3]) -> Result<[f64; 3]> {
    let scale = a.iter().map(|v| v.abs()).fold(0., f64::max);
    if !a.iter().all(|v| v.is_finite()) || scale == 0. {
        return Err(invalid("Expected a finite nonzero direction"));
    }
    let scaled = a.map(|x| x / scale);
    Ok(mul(scaled, 1. / norm(scaled)))
}

#[derive(Clone, Debug)]
pub enum AnalyticSsComponent {
    Empty,
    InfiniteLine {
        origin: [f64; 3],
        direction: [f64; 3],
    },
    CoincidentPlane {
        origin: [f64; 3],
        normal: [f64; 3],
    },
    CoincidentSphere {
        center: [f64; 3],
        radius: f64,
    },
    Point {
        point: [f64; 3],
        contact: Contact,
    },
    Line {
        start: [f64; 3],
        end: [f64; 3],
    },
    /// Certified tangential contact along a generator: the exact contact
    /// discriminant of the binary64 inputs is zero, so the surfaces touch
    /// along this segment without crossing (`multiplicity` is 2).
    TangentLine {
        start: [f64; 3],
        end: [f64; 3],
        multiplicity: u32,
    },
    Circle {
        center: [f64; 3],
        normal: [f64; 3],
        radius: f64,
    },
    /// A double section at a regular circle of contact.
    TangentCircle {
        center: [f64; 3],
        normal: [f64; 3],
        radius: f64,
        multiplicity: u32,
    },
    /// A two-dimensional common surface. Heights use the first axis.
    CoincidentBand {
        origin: [f64; 3],
        axis: [f64; 3],
        heights: [f64; 2],
        radii: [f64; 2],
    },
    AxialArc(AxialArc),
    TorusArc(TorusArc),
    CoincidentTorus(RingTorus),
    RevolutionArc(Box<RevolutionArc>),
    GeneratorArc(Box<GeneratorArc>),
    CrossedCylinderArc(Box<CrossedCylinderArc>),
    Ellipse {
        center: [f64; 3],
        major: [f64; 3],
        minor: [f64; 3],
    },
}

#[derive(Clone, Copy, Debug)]
pub struct FiniteCylinder {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub radius: f64,
    pub height: [f64; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct FiniteCone {
    pub apex: [f64; 3],
    pub axis: [f64; 3],
    pub radius: f64,
    pub height: f64,
}

pub(super) fn complete_report<T>(components: Vec<T>) -> Report<T> {
    Report {
        components,
        unresolved: Vec::new(),
        boxes_visited: 1,
        bernstein_excluded: 0,
        coverage: Coverage::Complete,
    }
}

/// The exact predicate proves the component count. Require finite storage
/// as an independent postcondition of publishing the rounded representation.
pub(super) fn checked_report(
    components: Vec<AnalyticSsComponent>,
) -> Result<Report<AnalyticSsComponent>> {
    for c in &components {
        if matches!(c, AnalyticSsComponent::Empty) {
            continue;
        }
        for t in [0., 0.5, 1.] {
            c.evaluate_at(t, t)?;
        }
    }
    Ok(complete_report(components))
}

pub(super) fn incomplete_report<T>(domain: Vec<f64>, reason: UnresolvedReason) -> Report<T> {
    let mut report = Report::default();
    // Unbounded coordinates are not encoded using infinities. Pair
    // refusals without a narrower box refer to both whole unit charts.
    let domain = if domain.is_empty() {
        vec![0., 1., 0., 1., 0., 1., 0., 1.]
    } else {
        domain
    };
    report.unresolved(domain, reason);
    report
}

/// Degree-one line segment × plane with algebraic Complete coverage.
pub fn complete_line_plane(
    start: [f64; 3],
    end: [f64; 3],
    plane: Plane,
    options: Options,
) -> Result<Report<CurvePlaneComponent>> {
    let options = options.validate()?;
    let plane = plane.normalized()?;
    if !start.iter().chain(&end).all(|x| x.is_finite()) {
        return Err(invalid("Line/plane requires finite endpoints"));
    }
    let d0 = plane.distance(start);
    let d1 = plane.distance(end);
    if !d0.is_finite() || !d1.is_finite() {
        return Err(invalid("Line/plane distances must be finite"));
    }
    let tol = options.distance_tolerance;
    if d0.abs() <= tol && d1.abs() <= tol {
        return Ok(complete_report(vec![CurvePlaneComponent::Overlap {
            parameter_interval: [0., 1.],
            control_residual: d0.abs().max(d1.abs()),
        }]));
    }
    if d0.abs() <= tol {
        return Ok(complete_report(vec![CurvePlaneComponent::Point(
            CurvePoint {
                parameter: 0.,
                parameter_interval: [0., 0.],
                point: start,
                plane_residual: d0.abs(),
                contact: Contact::Boundary,
            },
        )]));
    }
    if d1.abs() <= tol {
        return Ok(complete_report(vec![CurvePlaneComponent::Point(
            CurvePoint {
                parameter: 1.,
                parameter_interval: [1., 1.],
                point: end,
                plane_residual: d1.abs(),
                contact: Contact::Boundary,
            },
        )]));
    }
    if d0.signum() == d1.signum() {
        return Ok(complete_report(vec![]));
    }
    let t = d0 / (d0 - d1);
    if !t.is_finite() || !(0. ..=1.).contains(&t) {
        return Ok(incomplete_report(
            vec![0., 1.],
            UnresolvedReason::NearCoincidence,
        ));
    }
    let point = add(start, mul(sub(end, start), t));
    let residual = plane.distance(point).abs();
    if residual > tol {
        return Ok(incomplete_report(
            vec![0., 1.],
            UnresolvedReason::NearCoincidence,
        ));
    }
    let Ok(tolerance_context) =
        cad_predicates::ToleranceContext::from_brep_tolerance_mm(options.distance_tolerance)
    else {
        return Ok(incomplete_report(
            vec![0., 1.],
            UnresolvedReason::NearCoincidence,
        ));
    };
    if crate::predicate_evidence::require_transverse_line_plane_evidence_in_context(
        start,
        end,
        plane,
        &tolerance_context,
    )
    .is_err()
    {
        return Ok(incomplete_report(
            vec![0., 1.],
            UnresolvedReason::NearCoincidence,
        ));
    }
    Ok(complete_report(vec![CurvePlaneComponent::Point(
        CurvePoint {
            parameter: t,
            parameter_interval: [t, t],
            point,
            plane_residual: residual,
            contact: Contact::Transverse,
        },
    )]))
}
