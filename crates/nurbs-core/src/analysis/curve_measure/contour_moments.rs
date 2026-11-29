use super::*;

#[derive(Clone, Debug)]
pub struct PlanarContourFillCentroidReport {
    pub area_bounds: [f64; 2],
    /// Bounds for the X and Y coordinates in the source coordinate system.
    pub centroid_bounds: [[f64; 2]; 2],
    pub orientation: PlanarContourOrientationReport,
}

/// Enclose the centroid of an even-odd filled planar contour hierarchy.
/// Area and first moments use the same interval subdivision. A strictly
/// positive filled area is required before dividing by it.
pub fn measure_planar_contour_fill_centroid(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_moment_cells: usize,
) -> Result<PlanarContourFillCentroidReport> {
    let (orientation, moments) = contour_fill_orientation_and_moments::<3>(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_moment_cells,
    )?;
    let [area, x, y] = sum_oriented_contour_integrals(moments, &orientation.reverse)?;
    check(area.lo > 0., "Filled area must be certified positive for centroid measurement")?;
    let origin = &contours[0].control_points[0];
    let x = x.div(area)?.add(Interval::point(origin[0]))?;
    let y = y.div(area)?.add(Interval::point(origin[1]))?;
    Ok(PlanarContourFillCentroidReport {
        area_bounds: [area.lo, area.hi],
        centroid_bounds: [[x.lo, x.hi], [y.lo, y.hi]],
        orientation,
    })
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillCentralMomentsReport {
    pub area_bounds: [f64; 2],
    pub centroid_bounds: [[f64; 2]; 2],
    /// Integrals of (x-cx)^2, (x-cx)(y-cy) and (y-cy)^2, respectively.
    pub central_moment_bounds: [[f64; 2]; 3],
    pub orientation: PlanarContourOrientationReport,
}

/// Enclose the central second moments of an even-odd filled contour
/// hierarchy. Moments are for unit areal density and retain model units.
pub fn measure_planar_contour_fill_central_moments(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_moment_cells: usize,
) -> Result<PlanarContourFillCentralMomentsReport> {
    let (orientation, moments) = contour_fill_orientation_and_moments::<6>(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_moment_cells,
    )?;
    let [area, x, y, xx, xy, yy] = sum_oriented_contour_integrals(moments, &orientation.reverse)?;
    check(area.lo > 0., "Filled area must be certified positive for central moments")?;
    let local_x = x.div(area)?;
    let local_y = y.div(area)?;
    let xx = xx.sub(x.mul(local_x)?)?;
    let xy = xy.sub(x.mul(local_y)?)?;
    let yy = yy.sub(y.mul(local_y)?)?;
    let origin = &contours[0].control_points[0];
    let cx = local_x.add(Interval::point(origin[0]))?;
    let cy = local_y.add(Interval::point(origin[1]))?;
    Ok(PlanarContourFillCentralMomentsReport {
        area_bounds: [area.lo, area.hi],
        centroid_bounds: [[cx.lo, cx.hi], [cy.lo, cy.hi]],
        central_moment_bounds: [[xx.lo.max(0.), xx.hi], [xy.lo, xy.hi], [yy.lo.max(0.), yy.hi]],
        orientation,
    })
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillPrincipalMomentsReport {
    /// Ascending principal second moments about the centroid.
    pub principal_moment_bounds: [[f64; 2]; 2],
    /// Bounds for the difference of the larger and smaller moments.
    pub moment_gap_bounds: [f64; 2],
    pub central: PlanarContourFillCentralMomentsReport,
}

/// Enclose the two principal second moments of an even-odd filled region
/// and their separation. The interval calculation supports repeated
/// moments, where the principal axes are not unique.
pub fn measure_planar_contour_fill_principal_moments(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_moment_cells: usize,
) -> Result<PlanarContourFillPrincipalMomentsReport> {
    let central = measure_planar_contour_fill_central_moments(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_moment_cells,
    )?;
    let [xx, xy, yy] = central_moment_intervals(&central)?;
    let half = Interval::point(0.5);
    let mean = xx.mul(half)?.add(yy.mul(half)?)?;
    let difference = xx.mul(half)?.sub(yy.mul(half)?)?;
    let offset = norm(&[difference, xy])?;
    let small = mean.sub(offset)?;
    let large = mean.add(offset)?;
    let gap = offset.mul(Interval::point(2.))?;
    Ok(PlanarContourFillPrincipalMomentsReport {
        principal_moment_bounds: [[small.lo.max(0.), small.hi], [large.lo.max(0.), large.hi]],
        moment_gap_bounds: [gap.lo.max(0.), gap.hi],
        central,
    })
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillPrincipalAxesReport {
    pub moments: PlanarContourFillPrincipalMomentsReport,
    /// Orthogonal projectors onto the principal axes, in ascending moment
    /// order. Each stores the XX, XY and YY entry bounds. None means that
    /// the moments could not be separated.
    pub projector_bounds: Option<[[[f64; 2]; 3]; 2]>,
}

/// Enclose the planar principal axes as sign-independent projectors.
/// Axes are only reported when a strictly positive spectral gap is proved.
pub fn measure_planar_contour_fill_principal_axes(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_moment_cells: usize,
) -> Result<PlanarContourFillPrincipalAxesReport> {
    let moments = measure_planar_contour_fill_principal_moments(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_moment_cells,
    )?;
    let [lower, upper] = moments.moment_gap_bounds;
    let projector_bounds = if lower > 0. {
        let [xx, xy, yy] = central_moment_intervals(&moments.central)?;
        let gap = Interval::new(lower, upper)?;
        let half = Interval::point(0.5);
        let difference = xx.mul(half)?.sub(yy.mul(half)?)?.div(gap)?;
        let off_diagonal = xy.div(gap)?.intersect(-0.5, 0.5)?;
        let major_x = half.add(difference)?.intersect(0., 1.)?;
        let major_y = half.sub(difference)?.intersect(0., 1.)?;
        let minor_xy = Interval::new(-off_diagonal.hi, -off_diagonal.lo)?;
        Some([[major_y, minor_xy, major_x], [major_x, off_diagonal, major_y]]
            .map(|axis| axis.map(|value| [value.lo, value.hi])))
    } else {
        None
    };
    Ok(PlanarContourFillPrincipalAxesReport { moments, projector_bounds })
}

fn central_moment_intervals(central: &PlanarContourFillCentralMomentsReport) -> Result<[Interval; 3]> {
    let [[a, b], [c, d], [e, f]] = central.central_moment_bounds;
    Ok([Interval::new(a, b)?, Interval::new(c, d)?, Interval::new(e, f)?])
}

fn sum_oriented_contour_integrals<const N: usize>(
    moments: Vec<[Interval; N]>,
    reversals: &[bool],
) -> Result<[Interval; N]> {
    let mut total = [Interval::point(0.); N];
    for (values, &reverse) in moments.into_iter().zip(reversals) {
        for (sum, value) in total.iter_mut().zip(values) {
            let oriented = if reverse { Interval::new(-value.hi, -value.lo)? } else { value };
            *sum = sum.add(oriented)?;
        }
    }
    Ok(total)
}

#[derive(Clone, Debug)]
pub struct OrientedPlanarContours {
    pub contours: Vec<Curve>,
    pub orientation: PlanarContourOrientationReport,
    pub reversal_work: u64,
}

/// Orient simple planar boundaries for nonzero fill, preserving their
/// exact geometry and original active parameter intervals. A required
/// reversal that cannot store all reflected knots exactly fails the edit.
pub fn orient_planar_contours_for_nonzero_fill(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
    max_reversal_work: u64,
) -> Result<OrientedPlanarContours> {
    check((1..=cad_predicates::MAX_WORK).contains(&max_reversal_work),
        "Contour reversal requires bounded positive exact work")?;
    let orientation = certify_planar_contour_fill_orientations(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_orientation_cells,
    )?;
    let mut reversal_work = 0;
    let mut oriented = Vec::with_capacity(contours.len());
    for (&curve, &reverse) in contours.iter().zip(&orientation.reverse) {
        if !reverse {
            oriented.push(curve.clone());
            continue;
        }
        let remaining = max_reversal_work - reversal_work;
        if remaining == 0 {
            return Err(resource("Contour reversal work budget exhausted"));
        }
        let [start, end] = curve.domain();
        let report = crate::exact_geometry::exact_projective::affine_curve_clock(curve, [end, start], remaining)?;
        reversal_work += report.work_used;
        let reversed = report.geometry.ok_or_else(|| {
            resource("Contour reversal could not preserve the exact affine clock within the work budget")
        })?;
        oriented.push(reversed);
    }
    Ok(OrientedPlanarContours { contours: oriented, orientation, reversal_work })
}

pub(super) fn validate_distance_contours(contours: &[&Curve], max_cells: usize) -> Result<()> {
    check(!contours.is_empty(), "Contour distance requires at least one contour")?;
    check(contours.len() <= max_cells, "Distance budget must cover every contour")?;
    for curve in contours {
        validate_winding_curve(curve)?;
        check(curve.control_points.first() == curve.control_points.last(), "Distance contour must be closed")?;
    }
    Ok(())
}

pub(super) fn measure_contour_set_distance(
    contours: &[&Curve],
    tolerance: f64,
    max_cells: usize,
    gap: impl Fn(&[Interval]) -> Result<Interval>,
) -> Result<PlanarContourDistanceReport> {
    let initial = contours.iter().enumerate().flat_map(|(index, curve)| {
        active_spans(curve, curve.domain()).map(move |span| {
            ((index, span), [curve.knots[span], curve.knots[span + 1]])
        })
    });
    let measure = |(index, span): (usize, usize), domain: [f64; 2], witness: &mut ClearanceWitness| {
        let curve = contours[index];
        let cell = curve_jets::enclose(curve, span, domain)?;
        let lower = gap(&cell[0])?.lo;
        for (end, parameter) in [(false, domain[0]), (true, domain[1])] {
            let endpoint = curve_jets::endpoint(curve, span, domain, end)?;
            let upper = gap(&endpoint[0])?.hi;
            if upper < witness.0 {
                *witness = (upper, parameter, index);
            }
        }
        Ok(lower)
    };
    let (lower, witness, work_cells, stop_reason) = refine_minimum_clearance(
        initial, contours[0].domain()[0], tolerance, max_cells, measure,
    )?;
    Ok(PlanarContourDistanceReport {
        bounds: [lower, witness.0], witness_contour: witness.2,
        witness_parameter: witness.1, work_cells, stop_reason,
    })
}

pub(super) fn validate_winding_curve(direction: &Curve) -> Result<[f64; 2]> {
    validate_continuous_clamped_curve(direction, 2)
}

pub(super) fn validate_continuous_clamped_curve(direction: &Curve, dimension: usize) -> Result<[f64; 2]> {
    direction.validate()?;
    check(direction.control_points[0].len() == dimension, "Unexpected contour dimension")?;
    let domain = direction.domain();
    let degree = direction.degree;
    let last = direction.control_points.len();
    check(
        direction.knots[..=degree].iter().all(|&knot| knot == domain[0])
            && direction.knots[degree + 1] > domain[0]
            && direction.knots[last - 1] < domain[1]
            && direction.knots[last..].iter().all(|&knot| knot == domain[1]),
        "Orientation winding requires clamped endpoints",
    )?;
    let mut run = 0;
    let mut previous = domain[0];
    for &knot in &direction.knots[degree + 1..last] {
        run = if knot == previous { run + 1 } else { 1 };
        check(run <= degree, "Interior direction knots must guarantee continuity")?;
        previous = knot;
    }
    Ok(domain)
}

pub(super) fn winding_from_angular_travel(travel: PlanarAngularTravelReport) -> Result<PlanarOrientationWindingReport> {
    let tau = std::f64::consts::TAU;
    let turns = Interval::new(travel.net_bounds[0], travel.net_bounds[1])?
        .div(Interval::new(tau.next_down(), tau.next_up())?)?;
    let first = turns.lo.ceil();
    let last = turns.hi.floor();
    check(first <= last, "Closed orientation winding enclosure contains no integer")?;
    let winding = (first == last && first.abs() < i64::MAX as f64).then_some(first as i64);
    Ok(PlanarOrientationWindingReport { winding, travel })
}
