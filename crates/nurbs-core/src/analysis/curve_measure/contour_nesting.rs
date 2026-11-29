use super::*;

#[derive(Clone, Debug)]
pub struct PlanarContourPlacementReport {
    pub boundary_distance: PlanarContourPairDistanceReport,
    /// Classification for each tested contour. A missing entry means
    /// separation between the contour sets could not be proved.
    pub placements: Vec<Option<PlanarCurveFillReport>>,
    pub fill_work_cells: usize,
}

/// Classify entire tested contours against a filled planar contour set.
/// Positive separation makes the fill constant along each connected
/// tested contour, so its clamped endpoint determines the placement.
pub fn classify_planar_contour_placement(
    tested: &[&Curve],
    region: &[&Curve],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_fill_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarContourPlacementReport> {
    validate(parameter_tolerance, max_fill_cells)?;
    let boundary_distance = measure_planar_contour_sets_distance(
        tested, region, distance_tolerance, max_distance_cells,
    )?;
    let mut placements = vec![None; tested.len()];
    let mut fill_work_cells = 0;
    if boundary_distance.bounds[0] > 0. {
        for (index, (curve, placement)) in tested.iter().zip(&mut placements).enumerate() {
            let first = &curve.control_points[0];
            let budget = (max_fill_cells - fill_work_cells) / (tested.len() - index);
            if budget == 0 {
                return Err(resource("Placement budget must cover every contour query"));
            }
            let fill = classify_planar_curve_fill(
                region, [first[0], first[1]], rule, parameter_tolerance, budget,
            )?;
            fill_work_cells += fill.work_cells;
            *placement = Some(fill);
        }
    }
    Ok(PlanarContourPlacementReport { boundary_distance, placements, fill_work_cells })
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarContourNestingPair {
    pub contours: [usize; 2],
    pub distance_bounds: [f64; 2],
    /// Winding of the second contour around the first, then of the first
    /// around the second. Missing values are unresolved.
    pub windings: [Option<i64>; 2],
}

#[derive(Clone, Debug)]
pub struct PlanarContourNestingReport {
    pub pairs: Vec<PlanarContourNestingPair>,
    pub distance_work_cells: usize,
    pub winding_work_cells: usize,
}

/// Report pairwise nesting of closed planar contours, retaining signed
/// winding even for self-intersecting inputs. Each pair is classified only
/// after proving separation. The two budgets cover all distance and
/// winding queries, respectively.
pub fn analyze_planar_contour_nesting(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_winding_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarContourNestingReport> {
    validate(parameter_tolerance, max_winding_cells)?;
    validate(distance_tolerance, max_distance_cells)?;
    validate_distance_contours(contours, max_distance_cells)?;
    let count = contours.len();
    let spans: Vec<_> = contours.iter().map(|curve| active_spans(curve, curve.domain()).count()).collect();
    let mut reserved_distance = 0;
    let mut earlier = 0_usize;
    for &current in &spans {
        let work = earlier.checked_mul(current)
            .filter(|&work| work <= max_distance_cells - reserved_distance)
            .ok_or_else(|| resource("Nesting distance budget must cover every span pair"))?;
        reserved_distance += work;
        earlier += current;
    }
    let reserved_winding = earlier.checked_mul(count - 1)
        .filter(|&work| work <= max_winding_cells)
        .ok_or_else(|| resource("Nesting winding budget must cover every contour query"))?;
    let mut distance_extra = max_distance_cells - reserved_distance;
    let mut winding_extra = max_winding_cells - reserved_winding;
    let mut remaining_pairs = count * (count - 1) / 2;
    let mut report = PlanarContourNestingReport {
        pairs: Vec::with_capacity(remaining_pairs), distance_work_cells: 0, winding_work_cells: 0,
    };
    for j in 1..count {
        for i in 0..j {
            let work = spans[i] * spans[j];
            let distance = crate::curve_distance::distance(
                contours[i], contours[j], distance_tolerance, work + distance_extra / remaining_pairs,
            )?;
            distance_extra -= distance.cells.saturating_sub(work);
            report.distance_work_cells += distance.cells;
            let mut windings = [None; 2];
            if distance.distance_interval_mm[0] > 0. {
                for (slot, (tested, reference)) in windings.iter_mut().zip([(i, j), (j, i)]) {
                    let point = &contours[tested].control_points[0];
                    let winding = measure_planar_curve_winding_about_point(
                        contours[reference], [point[0], point[1]], parameter_tolerance,
                        spans[reference] + winding_extra / (2 * remaining_pairs),
                    )?;
                    *slot = winding.winding;
                    winding_extra -= winding.travel.work_cells.saturating_sub(spans[reference]);
                    report.winding_work_cells += winding.travel.work_cells;
                }
            }
            report.pairs.push(PlanarContourNestingPair {
                contours: [i, j], distance_bounds: distance.distance_interval_mm, windings,
            });
            remaining_pairs -= 1;
        }
    }
    Ok(report)
}

#[derive(Clone, Debug)]
pub struct PlanarContourHierarchyReport {
    /// Immediate containing contour in input order. Outermost contours
    /// have no parent.
    pub parents: Vec<Option<usize>>,
    /// Number of containing contours. Odd depths bound holes under the
    /// even-odd fill rule.
    pub depths: Vec<usize>,
    pub nesting: PlanarContourNestingReport,
    pub simplicity_pairs: usize,
    pub simplicity_cells: usize,
}

/// Build a nesting forest for pairwise separated simple planar contours.
/// Exact span segmentation and the trim simplicity proof are required
/// before winding results can establish parent relationships.
pub fn certify_planar_contour_hierarchy(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
) -> Result<PlanarContourHierarchyReport> {
    validate(distance_tolerance, max_simplicity_work)?;
    validate_distance_contours(contours, max_simplicity_work)?;
    let budget = max_simplicity_work / contours.len();
    let mut simplicity_pairs = 0;
    let mut simplicity_cells = 0;
    for curve in contours {
        let spans = active_spans(curve, curve.domain()).count();
        check((2..=256).contains(&spans), "Hierarchy simplicity requires 2..256 exact span pieces")?;
        if spans * (spans - 1) / 2 > budget {
            return Err(resource("Hierarchy budget must cover every simplicity span pair"));
        }
        let pieces = crate::exact_curve_segments::inspect(curve)
            .ok_or_else(|| resource("Contour has no certified exact span representation"))?;
        let proof = crate::trim_simplicity::inspect(&pieces, distance_tolerance, budget, budget)?;
        check(proof.proven_simple, "Contour simplicity is unproven")?;
        simplicity_pairs += proof.pairs.len();
        simplicity_cells += proof.cells;
    }
    let nesting = analyze_planar_contour_nesting(
        contours, parameter_tolerance, distance_tolerance, max_winding_cells, max_distance_cells,
    )?;
    let mut containers = vec![Vec::new(); contours.len()];
    for pair in &nesting.pairs {
        let [a, b] = pair.contours;
        match pair.windings {
            [Some(0), Some(0)] => {}
            [Some(1 | -1), Some(0)] => containers[a].push(b),
            [Some(0), Some(1 | -1)] => containers[b].push(a),
            _ => return Err(resource("Hierarchy requires separated contours with certified nesting")),
        }
    }
    let depths: Vec<_> = containers.iter().map(Vec::len).collect();
    let parents = containers.into_iter().map(|items| {
        items.into_iter().max_by_key(|&index| depths[index])
    }).collect();
    Ok(PlanarContourHierarchyReport { parents, depths, nesting, simplicity_pairs, simplicity_cells })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanarContourOrientation {
    Clockwise,
    Counterclockwise,
}

#[derive(Clone, Debug)]
pub struct PlanarContourOrientationReport {
    pub hierarchy: PlanarContourHierarchyReport,
    pub orientations: Vec<PlanarContourOrientation>,
    /// Reverse these contours to orient even depths counterclockwise and
    /// odd depths clockwise, so nonzero fill reproduces even-odd fill.
    pub reverse: Vec<bool>,
    pub orientation_work_cells: usize,
}

/// Determine the current and desired orientation of every boundary in a
/// certified simple-contour hierarchy. The area integral retains the
/// original NURBS definition and must certify a nonzero sign.
pub fn certify_planar_contour_fill_orientations(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
) -> Result<PlanarContourOrientationReport> {
    let (report, _) = contour_fill_orientation_and_moments::<1>(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_orientation_cells,
    )?;
    Ok(report)
}

pub(super) fn contour_fill_orientation_and_moments<const N: usize>(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
) -> Result<(PlanarContourOrientationReport, Vec<[Interval; N]>)> {
    validate(parameter_tolerance, max_orientation_cells)?;
    let hierarchy = certify_planar_contour_hierarchy(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells,
    )?;
    let mut orientations = Vec::with_capacity(contours.len());
    let mut signed_moments = Vec::with_capacity(contours.len());
    let mut orientation_work_cells = 0;
    for (index, curve) in contours.iter().enumerate() {
        let budget = (max_orientation_cells - orientation_work_cells) / (contours.len() - index);
        let origin = if N > 1 { &contours[0].control_points[0] }
            else { &curve.control_points[0] };
        let (cells, work) = partition_motion_cells(
            curve, curve.domain(), parameter_tolerance, budget,
            |jets, _| {
                // The local jet already includes the cell width.
                let x = jets[0][0].sub(Interval::point(origin[0]))?;
                let y = jets[0][1].sub(Interval::point(origin[1]))?;
                let [dx, dy] = [jets[1][0], jets[1][1]];
                let mut values = [Interval::point(0.); N];
                values[0] = x.mul(dy)?.sub(y.mul(dx)?)?;
                if N >= 3 {
                    let x_squared = x.mul(x)?;
                    let y_squared = y.mul(y)?;
                    values[1] = x_squared.mul(dy)?;
                    values[2] = Interval::point(-1.).mul(y_squared.mul(dx)?)?;
                    if N >= 6 {
                        values[3] = x_squared.mul(x)?.mul(dy)?;
                        values[4] = x_squared.mul(y)?.mul(dy)?;
                        values[5] = Interval::point(-1.).mul(y_squared.mul(y)?.mul(dx)?)?;
                    }
                }
                Ok((values, true))
            },
        )?;
        let mut integrals = [Interval::point(0.); N];
        for (_, _, cell) in cells {
            for (sum, value) in integrals.iter_mut().zip(cell) {
                *sum = sum.add(value)?;
            }
        }
        let doubled_area = integrals[0];
        let orientation = if doubled_area.lo > 0. {
            PlanarContourOrientation::Counterclockwise
        } else if doubled_area.hi < 0. {
            PlanarContourOrientation::Clockwise
        } else {
            return Err(resource("Contour orientation is unresolved under the area work budget"));
        };
        orientations.push(orientation);
        for (index, value) in integrals.iter_mut().enumerate() {
            let divisor = if index == 3 || index == 5 { 3. } else { 2. };
            *value = value.div(Interval::point(divisor))?;
        }
        signed_moments.push(integrals);
        orientation_work_cells += work;
    }
    let reverse = orientations.iter().zip(&hierarchy.depths).map(|(orientation, depth)| {
        let counterclockwise = *orientation == PlanarContourOrientation::Counterclockwise;
        counterclockwise != (depth % 2 == 0)
    }).collect();
    let report = PlanarContourOrientationReport { hierarchy, orientations, reverse, orientation_work_cells };
    Ok((report, signed_moments))
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillAreaReport {
    pub area_bounds: [f64; 2],
    /// Signed area of each original contour in input order.
    pub signed_contour_area_bounds: Vec<[f64; 2]>,
    pub orientation: PlanarContourOrientationReport,
}

/// Bound the area filled by a certified contour hierarchy using even-odd
/// parity. Odd depths subtract enclosed area and even depths add it,
/// regardless of the direction of the input contours.
pub fn measure_planar_contour_fill_area(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_area_cells: usize,
) -> Result<PlanarContourFillAreaReport> {
    let (orientation, areas) = contour_fill_orientation_and_moments::<1>(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_area_cells,
    )?;
    let mut total = Interval::point(0.);
    for ([area], &reverse) in areas.iter().zip(&orientation.reverse) {
        let contribution = if reverse { Interval::new(-area.hi, -area.lo)? } else { *area };
        total = total.add(contribution)?;
    }
    let signed_contour_area_bounds = areas.into_iter().map(|[area]| [area.lo, area.hi]).collect();
    Ok(PlanarContourFillAreaReport {
        area_bounds: [total.lo.max(0.), total.hi],
        signed_contour_area_bounds,
        orientation,
    })
}

#[derive(Clone, Debug)]
pub struct PlanarContourNonzeroFillAreaReport {
    pub area_bounds: [f64; 2],
    /// Winding just inside each contour, in input order.
    pub interior_windings: Vec<i32>,
    /// Each contour's unsigned area multiplier: add, subtract or skip.
    pub area_multipliers: Vec<i32>,
    pub orientation: PlanarContourOrientationReport,
}

/// Bound nonzero-fill area using the original directions of a certified
/// simple contour hierarchy. Only transitions between zero and nonzero
/// winding contribute to the area.
pub fn measure_planar_contour_nonzero_fill_area(
    contours: &[&Curve],
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_area_cells: usize,
) -> Result<PlanarContourNonzeroFillAreaReport> {
    let (orientation, areas) = contour_fill_orientation_and_moments::<1>(
        contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_area_cells,
    )?;
    let (interior_windings, area_multipliers) = nonzero_contour_transitions(&orientation);
    let mut total = Interval::point(0.);
    for (index, &multiplier) in area_multipliers.iter().enumerate() {
        if multiplier != 0 {
            let direction = contour_orientation_sign(orientation.orientations[index]);
            let factor = Interval::point(f64::from(multiplier * direction));
            total = total.add(areas[index][0].mul(factor)?)?;
        }
    }
    Ok(PlanarContourNonzeroFillAreaReport {
        area_bounds: [total.lo.max(0.), total.hi],
        interior_windings,
        area_multipliers,
        orientation,
    })
}

fn contour_orientation_sign(orientation: PlanarContourOrientation) -> i32 {
    match orientation {
        PlanarContourOrientation::Counterclockwise => 1,
        PlanarContourOrientation::Clockwise => -1,
    }
}

fn nonzero_contour_transitions(orientation: &PlanarContourOrientationReport) -> (Vec<i32>, Vec<i32>) {
    let count = orientation.orientations.len();
    let mut order: Vec<_> = (0..count).collect();
    order.sort_by_key(|&index| orientation.hierarchy.depths[index]);
    let mut windings = vec![0; count];
    let mut multipliers = vec![0; count];
    for index in order {
        let exterior = orientation.hierarchy.parents[index].map_or(0, |parent| windings[parent]);
        let interior = exterior + contour_orientation_sign(orientation.orientations[index]);
        windings[index] = interior;
        multipliers[index] = i32::from(interior != 0) - i32::from(exterior != 0);
    }
    (windings, multipliers)
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillPerimeterReport {
    pub perimeter_bounds: [f64; 2],
    /// Original indices of contours that separate filled and empty regions.
    pub boundary_contours: Vec<usize>,
    pub work_cells: usize,
    pub converged: bool,
}

/// Bound the perimeter of a simple contour hierarchy under the given
/// fill rule. Length work is shared only among actual fill boundaries.
pub fn measure_planar_contour_fill_perimeter(
    contours: &[&Curve],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    length_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
    max_length_cells: usize,
) -> Result<PlanarContourFillPerimeterReport> {
    validate(length_tolerance, max_length_cells)?;
    let (_, multipliers) = certify_contour_fill_transitions(
        contours, rule, parameter_tolerance, length_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_orientation_cells,
    )?;
    let boundary_contours: Vec<_> = multipliers.into_iter().enumerate()
        .filter_map(|(index, value)| (value != 0).then_some(index)).collect();
    let mut initial = 0;
    let mut span_counts = Vec::with_capacity(boundary_contours.len());
    for &index in &boundary_contours {
        let curve = contours[index];
        let spans = active_spans(curve, curve.domain()).count();
        if spans > max_length_cells - initial {
            return Err(resource("Perimeter budget must cover every boundary span"));
        }
        initial += spans;
        span_counts.push(spans);
    }
    let mut extra = max_length_cells - initial;
    let mut work_cells = 0;
    let mut total = Interval::point(0.);
    let count = boundary_contours.len();
    let per_contour_tolerance = (length_tolerance / 2. / count as f64).max(f64::from_bits(1));
    for (position, (&index, spans)) in boundary_contours.iter().zip(span_counts).enumerate() {
        let share = extra / (count - position);
        let report = length(contours[index], per_contour_tolerance, spans + share)?;
        extra -= report.cells.saturating_sub(spans);
        work_cells += report.cells;
        total = total.add(Interval::new(report.bounds[0], report.bounds[1])?)?;
    }
    Ok(PlanarContourFillPerimeterReport {
        perimeter_bounds: [total.lo.max(0.), total.hi],
        boundary_contours,
        work_cells,
        converged: total.width().next_up() <= length_tolerance,
    })
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillComponent {
    pub outer: usize,
    pub holes: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct PlanarContourFillTopology {
    pub components: Vec<PlanarContourFillComponent>,
    pub inactive_contours: Vec<usize>,
    pub euler_characteristic: isize,
    pub hierarchy: PlanarContourHierarchyReport,
}

/// Group the connected filled components and their holes from a
/// certified simple contour hierarchy. Indices refer to input contours.
pub fn analyze_planar_contour_fill_topology(
    contours: &[&Curve],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
) -> Result<PlanarContourFillTopology> {
    let (hierarchy, transitions) = certify_contour_fill_transitions(
        contours, rule, parameter_tolerance, distance_tolerance, max_simplicity_work,
        max_winding_cells, max_distance_cells, max_orientation_cells,
    )?;
    let mut order: Vec<_> = (0..contours.len()).collect();
    order.sort_by_key(|&index| hierarchy.depths[index]);
    let mut owners: Vec<Option<usize>> = vec![None; contours.len()];
    let mut components: Vec<PlanarContourFillComponent> = Vec::new();
    let mut inactive_contours = Vec::new();
    let mut euler_characteristic = 0;
    for index in order {
        let owner = hierarchy.parents[index].and_then(|parent| owners[parent]);
        match transitions[index] {
            1 => {
                owners[index] = Some(components.len());
                components.push(PlanarContourFillComponent { outer: index, holes: Vec::new() });
                euler_characteristic += 1;
            }
            -1 => {
                let owner = owner.ok_or_else(|| crate::numeric_err("Hole has no containing fill component"))?;
                components[owner].holes.push(index);
                euler_characteristic -= 1;
            }
            _ => {
                owners[index] = owner;
                inactive_contours.push(index);
            }
        }
    }
    Ok(PlanarContourFillTopology { components, inactive_contours, euler_characteristic, hierarchy })
}

pub(super) fn certify_contour_fill_transitions(
    contours: &[&Curve],
    rule: crate::chord_winding::FillRule,
    parameter_tolerance: f64,
    distance_tolerance: f64,
    max_simplicity_work: usize,
    max_winding_cells: usize,
    max_distance_cells: usize,
    max_orientation_cells: usize,
) -> Result<(PlanarContourHierarchyReport, Vec<i32>)> {
    use crate::chord_winding::FillRule;
    match rule {
        FillRule::EvenOdd => {
            let hierarchy = certify_planar_contour_hierarchy(
                contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
                max_winding_cells, max_distance_cells,
            )?;
            let transitions = hierarchy.depths.iter().map(|depth| if depth % 2 == 0 { 1 } else { -1 }).collect();
            Ok((hierarchy, transitions))
        }
        FillRule::NonZero => {
            let orientation = certify_planar_contour_fill_orientations(
                contours, parameter_tolerance, distance_tolerance, max_simplicity_work,
                max_winding_cells, max_distance_cells, max_orientation_cells,
            )?;
            let (_, transitions) = nonzero_contour_transitions(&orientation);
            Ok((orientation.hierarchy, transitions))
        }
    }
}
