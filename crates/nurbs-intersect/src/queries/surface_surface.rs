use super::*;
#[derive(Clone, Debug)]
pub enum SurfaceSurfaceComponent {
    /// Implicitly closed convex boundary, ordered counterclockwise in first UV.
    Overlap {
        first_boundary: Vec<[f64; 2]>,
        second_boundary: Vec<[f64; 2]>,
        points: Vec<[f64; 3]>,
        max_sample_residual: f64,
    },
    Point {
        first: SurfacePoint,
        second: SurfacePoint,
        residual: f64,
    },
    /// Both retained traces use the same fraction in [0,1].
    Curve {
        first: Box<SurfaceTrace>,
        second: Box<SurfaceTrace>,
        max_sample_residual: f64,
    },
}

/// Finite surface intersections with paired UV correspondence. One affine
/// chart can receive curved sections. Coplanar affine overlap keeps both polygons.
pub fn surface_surface(
    first: &Surface,
    second: &Surface,
    options: Options,
) -> Result<Report<SurfaceSurfaceComponent>> {
    first.validate()?;
    second.validate()?;
    let options = options.validate()?;
    use nurbs_core::surface_injectivity::ExactAffineChart;

    // Only a strict separation of the original positive-weight control hulls
    // proves an empty result without resolving a trace.
    let (amin, amax) = crate::nurbs_ss::bbox(first);
    let (bmin, bmax) = crate::nurbs_ss::bbox(second);
    if (0..3).any(|i| amax[i] < bmin[i] || bmax[i] < amin[i]) {
        return Ok(Report {
            boxes_visited: 1,
            bernstein_excluded: 1,
            coverage: Coverage::Complete,
            ..Report::default()
        });
    }
    match (ExactAffineChart::new(first), ExactAffineChart::new(second)) {
        (Some(a), Some(b)) => {
            return Ok(super::affine_pair::intersect(
                first,
                second,
                [&a, &b],
                options,
            ));
        }
        (None, Some(_)) => {
            if let Some(frame) = affine_frame(second) {
                return super::finite_section::intersect(first, second, frame, false, options);
            }
        }
        (Some(_), None) => {
            if let Some(frame) = affine_frame(first) {
                return super::finite_section::intersect(second, first, frame, true, options);
            }
        }
        (None, None) => {
            if let Some(report) = super::graph_pair::intersect(first, second, options)? {
                return Ok(report);
            }
            if let Some(report) = super::graph_conic::pair(first, second, options) {
                return Ok(report);
            }
            if let Some(report) =
                super::quadratic_contact::paired_section(first, second, options)?
            {
                return Ok(report);
            }
        }
    }
    let mut report = Report {
        boxes_visited: 1,
        ..Report::default()
    };
    report.unresolved(
        [surface_domain(first), surface_domain(second)].concat(),
        UnresolvedReason::UnsupportedSurface,
    );
    Ok(report)
}

pub(crate) fn invalid(message: &str) -> Error {
    Error::new("BREP_INTERSECTION_INVALID_INPUT", message)
}
