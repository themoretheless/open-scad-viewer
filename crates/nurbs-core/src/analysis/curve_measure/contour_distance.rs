use super::*;

/// Measure the signed winding of a closed planar contour around a point.
/// The curve must be clamped and continuous, with equal endpoints.
/// A point on or too close to the curve for separation to be certified
/// prevents a winding report.
pub fn measure_planar_curve_winding_about_point(
    curve: &Curve,
    point: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarOrientationWindingReport> {
    check(point.iter().all(|value| value.is_finite()), "Winding point must be finite")?;
    let domain = validate_winding_curve(curve)?;
    check(curve.control_points.first() == curve.control_points.last(), "Winding contour must be closed")?;
    let origin = Some(point.map(Interval::point));
    let travel = measure_planar_angular_travel_from(
        curve, domain, origin, parameter_tolerance, max_cells,
    )?;
    winding_from_angular_travel(travel)
}

/// Certify a common winding for all points in a closed axis-aligned box.
/// Bounds are given as lower and upper corners. Every curve cell must be
/// separated from the box. The travel bounds in the report are for the
/// box center, whose winding agrees with that of every point in the box.
pub fn measure_planar_curve_winding_over_box(
    curve: &Curve,
    bounds: [[f64; 2]; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarOrientationWindingReport> {
    let [[x_min, y_min], [x_max, y_max]] = bounds;
    let region = [Interval::new(x_min, x_max)?, Interval::new(y_min, y_max)?];
    let domain = validate_winding_curve(curve)?;
    check(curve.control_points.first() == curve.control_points.last(), "Winding contour must be closed")?;
    let travel = measure_planar_angular_travel_from(
        curve, domain, Some(region), parameter_tolerance, max_cells,
    )?;
    winding_from_angular_travel(travel)
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarCurveFillReport {
    /// Sum of the oriented winding numbers. Uncertain contours leave the
    /// sum and the fill decision unresolved.
    pub winding: Option<i32>,
    pub filled: Option<bool>,
    pub work_cells: usize,
}

/// Classify a query point against a set of closed planar NURBS contours.
/// Reserve the initial knot cells of every contour before sharing the
/// remaining refinement budget. All contours must be separated from the
/// query point for a result.
pub fn classify_planar_curve_fill(
    contours: &[&Curve],
    point: [f64; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarCurveFillReport> {
    check(point.iter().all(|value| value.is_finite()), "Winding point must be finite")?;
    classify_planar_curve_fill_for_region(
        contours, point.map(Interval::point), rule, parameter_tolerance, max_cells,
    )
}

/// Certify the same fill classification for every point in a closed
/// axis-aligned box given by its lower and upper corners. A contour
/// intersecting or touching the box prevents certification.
pub fn classify_planar_curve_fill_over_box(
    contours: &[&Curve],
    bounds: [[f64; 2]; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarCurveFillReport> {
    let [[x_min, y_min], [x_max, y_max]] = bounds;
    let region = [Interval::new(x_min, x_max)?, Interval::new(y_min, y_max)?];
    classify_planar_curve_fill_for_region(contours, region, rule, parameter_tolerance, max_cells)
}

fn classify_planar_curve_fill_for_region(
    contours: &[&Curve],
    region: [Interval; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarCurveFillReport> {
    validate(parameter_tolerance, max_cells)?;
    check(!contours.is_empty(), "Curve fill requires at least one contour")?;
    check(contours.len() <= max_cells, "Curve fill budget must cover every contour")?;
    let mut initial_work = 0;
    let mut span_counts = Vec::with_capacity(contours.len());
    for &curve in contours {
        let domain = validate_winding_curve(curve)?;
        check(curve.control_points.first() == curve.control_points.last(), "Winding contour must be closed")?;
        let spans = active_spans(curve, domain).count();
        if spans > max_cells - initial_work {
            return Err(resource("Curve fill budget must cover every original knot span"));
        }
        initial_work += spans;
        span_counts.push(spans);
    }

    let mut extra = max_cells - initial_work;
    let mut work_cells = 0;
    let mut winding = Some(0_i32);
    for (index, (&curve, spans)) in contours.iter().zip(span_counts).enumerate() {
        let share = extra / (contours.len() - index);
        let travel = measure_planar_angular_travel_from(
            curve, curve.domain(), Some(region), parameter_tolerance, spans + share,
        )?;
        work_cells += travel.work_cells;
        extra -= travel.work_cells.saturating_sub(spans);
        let report = winding_from_angular_travel(travel)?;
        winding = match (winding, report.winding) {
            (Some(sum), Some(turns)) => {
                let turns = i32::try_from(turns).map_err(|_| resource("Contour winding exceeds integer range"))?;
                Some(sum.checked_add(turns).ok_or_else(|| resource("Total winding exceeds integer range"))?)
            }
            _ => None,
        };
    }
    Ok(PlanarCurveFillReport {
        winding,
        filled: winding.map(|turns| crate::chord_winding::filled(turns, rule)),
        work_cells,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarCurveSignedDistanceReport {
    /// Negative inside the filled region, positive outside. The magnitude
    /// measures distance to the nearest supplied contour.
    pub signed_bounds: [f64; 2],
    pub fill: PlanarCurveFillReport,
    pub witness_contour: usize,
    pub witness_parameter: f64,
    pub distance_cells: usize,
    pub distance_stop_reason: StopReason,
}

/// Measure distance to the nearest closed NURBS contour and sign it using
/// the selected fill rule. Contours that cancel in the fill still count
/// toward distance. Each stage has its own explicit cell budget.
pub fn measure_planar_curve_fill_signed_distance(
    contours: &[&Curve],
    point: [f64; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_fill_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarCurveSignedDistanceReport> {
    validate(distance_tolerance, max_distance_cells)?;
    let fill = classify_planar_curve_fill(contours, point, rule, parameter_tolerance, max_fill_cells)?;
    measure_signed_contour_distance(contours, point, fill, distance_tolerance, max_distance_cells)
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarCurveBoxSignedDistanceReport {
    /// Bounds covering the signed nearest contour distance at every point
    /// in the query box.
    pub signed_bounds: [f64; 2],
    pub center: PlanarCurveSignedDistanceReport,
}

/// Bound the signed nearest contour distance throughout a separated
/// axis-aligned box. The fill is certified over the entire box. The
/// center distance is expanded by a bound on the box's radius.
pub fn measure_planar_curve_fill_signed_distance_over_box(
    contours: &[&Curve],
    bounds: [[f64; 2]; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_fill_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarCurveBoxSignedDistanceReport> {
    validate(distance_tolerance, max_distance_cells)?;
    let fill = classify_planar_curve_fill_over_box(contours, bounds, rule, parameter_tolerance, max_fill_cells)?;
    let region = [Interval::new(bounds[0][0], bounds[1][0])?, Interval::new(bounds[0][1], bounds[1][1])?];
    let point = region.map(|axis| {
        crate::distance_bounds::midpoint(axis.lo, axis.hi).clamp(axis.lo, axis.hi)
    });
    let center = measure_signed_contour_distance(contours, point, fill, distance_tolerance, max_distance_cells)?;
    let [lo, hi] = center.signed_bounds;
    let signed_bounds = if bounds[0] == bounds[1] {
        [lo, hi]
    } else {
        let (_, radius) = box_distance(&region, &point.map(Interval::point))?;
        let expanded = Interval::new(lo, hi)?.add(Interval::new(-radius, radius)?)?;
        match fill.filled {
            Some(true) => [expanded.lo, expanded.hi.min(0.)],
            Some(false) => [expanded.lo.max(0.), expanded.hi],
            None => [expanded.lo, expanded.hi],
        }
    };
    Ok(PlanarCurveBoxSignedDistanceReport { signed_bounds, center })
}

/// Bound signed distance to the actual boundary of a certified filled
/// region. Contours across which fill does not change are ignored.
/// The witness contour index addresses the original input. The fill
/// report's winding counts only contours active under the chosen rule.
pub fn measure_planar_contour_fill_boundary_signed_distance(
    contours: &[&Curve],
    point: [f64; 2],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_separation_cells: usize,
    max_orientation_cells: usize,
    max_fill_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarCurveSignedDistanceReport> {
    validate(distance_tolerance, max_distance_cells)?;
    check(point.iter().all(|value| value.is_finite()), "Distance point must be finite")?;
    let (_, transitions) = certify_contour_fill_transitions(
        contours, rule, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_separation_cells, max_orientation_cells,
    )?;
    let indices: Vec<_> = transitions.into_iter().enumerate()
        .filter_map(|(index, value)| (value != 0).then_some(index)).collect();
    let active: Vec<_> = indices.iter().map(|&index| contours[index]).collect();
    // Every retained contour toggles fill, even for a nonzero source rule.
    let mut report = measure_planar_curve_fill_signed_distance(
        &active, point, crate::chord_winding::FillRule::EvenOdd, parameter_tolerance,
        distance_tolerance, max_fill_cells, max_distance_cells,
    )?;
    report.witness_contour = indices[report.witness_contour];
    Ok(report)
}

fn measure_signed_contour_distance(
    contours: &[&Curve],
    point: [f64; 2],
    fill: PlanarCurveFillReport,
    distance_tolerance: f64,
    max_distance_cells: usize,
) -> Result<PlanarCurveSignedDistanceReport> {
    let point = point.map(Interval::point);
    let nearest = measure_contour_set_distance(contours, distance_tolerance, max_distance_cells, |cell| {
        let (lo, hi) = box_distance(cell, &point)?;
        Interval::new(lo, hi)
    })?;
    let [lower, upper] = nearest.bounds;
    let signed_bounds = match fill.filled {
        Some(true) => [-upper, -lower],
        Some(false) => [lower, upper],
        None => [-upper, upper],
    };
    Ok(PlanarCurveSignedDistanceReport {
        signed_bounds, fill, witness_contour: nearest.witness_contour,
        witness_parameter: nearest.witness_parameter,
        distance_cells: nearest.work_cells, distance_stop_reason: nearest.stop_reason,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarContourDistanceReport {
    pub bounds: [f64; 2],
    pub witness_contour: usize,
    pub witness_parameter: f64,
    pub work_cells: usize,
    pub stop_reason: StopReason,
}

/// Measure the minimum unsigned distance from a closed axis-aligned box
/// to a set of closed planar NURBS contours. A zero upper bound certifies
/// intersection with the box. The work budget is shared across contours.
pub fn measure_planar_contour_set_box_distance(
    contours: &[&Curve],
    bounds: [[f64; 2]; 2],
    tolerance: f64,
    max_cells: usize,
) -> Result<PlanarContourDistanceReport> {
    validate(tolerance, max_cells)?;
    let [minimum, maximum] = bounds;
    for (lo, hi) in minimum.into_iter().zip(maximum) {
        Interval::new(lo, hi)?;
    }
    validate_distance_contours(contours, max_cells)?;
    measure_contour_set_distance(contours, tolerance, max_cells, |cell| {
        solid_box_gap(cell, &minimum, &maximum, 0.)
    })
}

/// Bound the minimum unsigned distance between a closed disk and a set
/// of closed planar NURBS contours. A zero upper bound certifies that a
/// contour meets the disk, including its interior.
pub fn measure_planar_contour_set_disk_distance(
    contours: &[&Curve],
    center: [f64; 2],
    radius: f64,
    tolerance: f64,
    max_cells: usize,
) -> Result<PlanarContourDistanceReport> {
    validate(tolerance, max_cells)?;
    check(center.iter().all(|value| value.is_finite()), "Disk center must be finite")?;
    check(radius.is_finite() && radius >= 0., "Disk radius must be finite and nonnegative")?;
    validate_distance_contours(contours, max_cells)?;
    let center = center.map(Interval::point);
    let radius = Interval::point(radius);
    measure_contour_set_distance(contours, tolerance, max_cells, |cell| {
        let (lo, hi) = box_distance(cell, &center)?;
        let gap = Interval::new(lo, hi)?.sub(radius)?;
        Interval::new(gap.lo.max(0.), gap.hi.max(0.))
    })
}

/// Bound the minimum unsigned distance between a closed capsule and a
/// set of planar NURBS contours. A capsule consists of a segment and
/// its fixed-radius disk expansion. A zero upper bound certifies contact.
pub fn measure_planar_contour_set_capsule_distance(
    contours: &[&Curve],
    capsule: CapsuleObstacle<'_>,
    tolerance: f64,
    max_cells: usize,
) -> Result<PlanarContourDistanceReport> {
    validate(tolerance, max_cells)?;
    validate_distance_contours(contours, max_cells)?;
    let prepared = prepare_capsules(contours[0], &[capsule], 0.)?;
    measure_contour_set_distance(contours, tolerance, max_cells, |cell| {
        let gap = prepared[0].gap(cell)?;
        Interval::new(gap.lo.max(0.), gap.hi.max(0.))
    })
}

/// Measure the minimum unsigned distance between an oriented rectangle
/// and a set of closed planar contours. The axes must be orthogonal, but
/// do not need unit length. A zero upper bound certifies contact.
pub fn measure_planar_contour_set_oriented_box_distance(
    contours: &[&Curve],
    rectangle: OrientedBoxObstacle<'_>,
    tolerance: f64,
    max_cells: usize,
) -> Result<PlanarContourDistanceReport> {
    validate(tolerance, max_cells)?;
    validate_distance_contours(contours, max_cells)?;
    let prepared = prepare_oriented_boxes(contours[0], &[rectangle])?;
    measure_contour_set_distance(contours, tolerance, max_cells, |cell| {
        prepared[0].gap(cell, 0.)
    })
}

#[derive(Clone, Copy, Debug)]
pub struct ContourPairDistanceReport {
    pub bounds: [f64; 2],
    /// Contour index and source parameter in each input set.
    pub witness_contours: [usize; 2],
    pub witness_parameters: [f64; 2],
    pub work_cells: usize,
    pub converged: bool,
}

pub type PlanarContourPairDistanceReport = ContourPairDistanceReport;

/// Bound the minimum distance between two sets of closed planar NURBS
/// contours. Every original knot-span pair receives a cell before
/// refinement work is distributed across the contour pairs.
pub fn measure_planar_contour_sets_distance(
    first: &[&Curve],
    second: &[&Curve],
    tolerance: f64,
    max_cells: usize,
) -> Result<PlanarContourPairDistanceReport> {
    validate(tolerance, max_cells)?;
    validate_distance_contours(first, max_cells)?;
    validate_distance_contours(second, max_cells)?;
    measure_validated_contour_pairs(first, second, tolerance, max_cells, false)
}

/// Enclose the minimum 3D distance between two collections of clamped,
/// continuous closed spatial curves, with witnesses in source parameters.
pub fn measure_spatial_contour_sets_distance(
    first: &[&Curve], second: &[&Curve], tolerance: f64, max_cells: usize,
) -> Result<ContourPairDistanceReport> {
    validate(tolerance,max_cells)?;
    validate_spatial_distance_set(first, max_cells)?;
    validate_spatial_distance_set(second, max_cells)?;
    measure_validated_contour_pairs(first, second, tolerance, max_cells, false)
}

pub(super) fn validate_spatial_distance_set(set: &[&Curve], max_cells: usize) -> Result<()> {
    check(!set.is_empty() && set.len() <= max_cells, "Expected bounded nonempty spatial contour set")?;
    for curve in set {
        validate_continuous_clamped_curve(curve, 3)?;
        check(curve.control_points.first() == curve.control_points.last(), "Spatial contour must be closed")?;
    }
    Ok(())
}

/// Bound clearance between distinct members of one collection. Witness
/// indices are ordered. Two coincident entries are distinct members and
/// therefore can attain zero clearance.
pub fn closest_spatial_contour_pair(
    contours: &[&Curve], tolerance: f64, max_cells: usize,
) -> Result<ContourPairDistanceReport> {
    validate(tolerance, max_cells)?;
    check(contours.len() >= 2, "Closest pair needs at least two contours")?;
    validate_spatial_distance_set(contours, max_cells)?;
    measure_validated_contour_pairs(contours, contours, tolerance, max_cells, true)
}

fn measure_validated_contour_pairs(
    first: &[&Curve], second: &[&Curve], tolerance: f64, max_cells: usize, distinct_members: bool,
) -> Result<ContourPairDistanceReport> {
    let mut report = PlanarContourPairDistanceReport {
        bounds: [f64::INFINITY; 2],
        witness_contours: [0; 2],
        witness_parameters: [0.; 2],
        work_cells: 0,
        converged: false,
    };
    visit_contour_pairs(first, second, tolerance, max_cells, distinct_members, |[i,j], distance| {
            report.work_cells += distance.cells;
            report.bounds[0] = report.bounds[0].min(distance.distance_interval_mm[0]);
            if distance.distance_interval_mm[1] < report.bounds[1] {
                report.bounds[1] = distance.distance_interval_mm[1];
                report.witness_contours = [i, j];
                report.witness_parameters = distance.parameters;
            }
            Ok(())
    })?;
    report.converged = (report.bounds[1] - report.bounds[0]).next_up() <= tolerance;
    Ok(report)
}

pub(super) fn visit_contour_pairs(
    first: &[&Curve], second: &[&Curve], tolerance: f64, max_cells: usize, distinct_members: bool,
    mut visit: impl FnMut([usize;2], crate::curve_distance::CurveDistance) -> Result<()>,
) -> Result<()> {
    let counts = [first, second].map(|set| {
        set.iter().map(|curve| active_spans(curve, curve.domain()).count()).collect::<Vec<_>>()
    });
    let start = |i| if distinct_members { i + 1 } else { 0 };
    let mut extra = max_cells;
    let mut pairs = 0;
    for (i, &left) in counts[0].iter().enumerate() {
        for &right in &counts[1][start(i)..] {
            extra = extra.checked_sub(left * right)
                .ok_or_else(|| resource("Contour distance budget must cover every original span pair"))?;
            pairs += 1;
        }
    }
    for (i, a) in first.iter().enumerate() {
        for (j, b) in second.iter().enumerate().skip(start(i)) {
            let reserved = counts[0][i] * counts[1][j];
            let distance = crate::curve_distance::distance(a, b, tolerance, reserved + extra / pairs)?;
            pairs -= 1;
            extra -= distance.cells.saturating_sub(reserved);
            visit([i,j],distance)?;
        }
    }
    Ok(())
}
