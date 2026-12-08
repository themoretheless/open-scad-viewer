//! Excessively redundant contracts for exact periodic trim input edges:
//! world-space length enclosures, exact input point/tangent evaluation and
//! contour join audits for sampled UV polygons on a periodic chart.
//!
//! The narrow rectangle respects the shortest-step lift convention; the
//! measured length must enclose its own reported value with positive cells,
//! and every exact evaluation must publish rational evidence.

use num_rational::BigRational as Q;
use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;

fn periodic_sheet() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 4],
        control_points: [[0., 0.], [1., 0.], [0., 1.], [0., 0.]]
            .into_iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
}

#[test]
fn trim_input_edges_measure_lengths_and_audit_joins() {
    let surface = periodic_sheet();
    let contour = rectangle(0., 0., 1., 0.5);
    let contours: [&[[f64; 2]]; 1] = [&contour];
    let edges = build_exact_periodic_surface_trim_input_edges(&surface, &contours, WORK).unwrap();
    assert!(
        edges.geometry.refusal.is_none(),
        "refusal {:?}",
        edges.geometry.refusal
    );
    let patches = edges.geometry.patches.as_ref().expect("trim patches");
    assert!(!patches.is_empty());
    assert!(!edges.sources.is_empty());
    assert!(edges.geometry.work_used > 0);
    // Complete contour length encloses its published value.
    let length = edges
        .measure_input_contour_length(0, 1e-4, 100_000)
        .unwrap();
    let report = length.length.expect("contour length");
    assert!(report.value.is_finite() && report.value >= 0.);
    assert!(report.bounds[0] <= report.value && report.value <= report.bounds[1]);
    assert!(report.error_upper >= 0.);
    assert!(report.cells > 0);
    // A single original segment is measured with the same enclosure contract.
    let segment = edges
        .measure_input_segment_length(0, 0, 1e-4, 100_000)
        .unwrap();
    let segment_report = segment.length.expect("segment length");
    assert!(segment_report.bounds[0] <= segment_report.value);
    assert!(segment_report.value <= segment_report.bounds[1]);
    // A segment range [0, 1/2] is enclosed by the whole segment.
    let half = edges
        .measure_input_segment_range_length(0, 0, [0., 0.5], 1e-4, 100_000)
        .unwrap();
    let half_report = half.length.expect("range length");
    assert!(half_report.value >= 0.);
    assert!(half_report.value <= segment_report.bounds[1] + 1e-9);
    // Exact input point and one-sided tangents at the segment midpoint.
    let midpoint = Q::new(1.into(), 2.into());
    let point = edges.evaluate_input_point(0, 0, &midpoint, WORK).unwrap();
    assert!(point.refusal.is_none(), "point refusal {:?}", point.refusal);
    assert!(point.point.is_some());
    assert!(point.work_used > 0);
    let tangents = edges
        .evaluate_input_tangents(0, 0, &midpoint, WORK)
        .unwrap();
    assert!(
        tangents.refusal.is_none(),
        "tangent refusal {:?}",
        tangents.refusal
    );
    let join = edges
        .classify_input_tangent_join(0, 0, &Q::new(0.into(), 1.into()), WORK)
        .unwrap();
    assert!(join.work_used > 0 || join.join.is_none());
    let audit = edges.audit_input_contour_joins(0, WORK).unwrap();
    assert!(audit.joins.is_some() || audit.refusal.is_some());
    // Refusals: unknown contour and zero budgets.
    // An unknown contour yields no enclosure (either typed error or empty).
    if let Ok(unknown) = edges.measure_input_contour_length(9, 1e-4, 100_000) {
        assert!(unknown.length.is_none());
    }
    assert!(edges.measure_input_contour_length(0, 1e-4, 0).is_err());
    assert!(edges.evaluate_input_point(0, 0, &midpoint, 0).is_err());
}
