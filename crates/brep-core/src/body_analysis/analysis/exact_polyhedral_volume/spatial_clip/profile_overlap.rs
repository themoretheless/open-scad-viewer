use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineRegionIntersection {
    /// Disjoint closed segments in order of the first nonzero line axis.
    /// Repeated endpoints represent isolated contacts.
    pub segments_mm: Vec<[[Q; 3]; 2]>,
    pub exact_work: u64,
}

/// Intersect two closed planar profiles on nonparallel supports. Both
/// profiles can contain disjoint interior holes.
pub fn intersect_transverse_exact_planar_polyline_regions(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineRegionIntersection> {
    super::super::validate_work(max_exact_work)?;
    let mut remaining = max_exact_work;
    let a = prepare_planar_polyline_region(first_outer_mm, first_holes_mm, &mut remaining)?;
    let b = prepare_planar_polyline_region(second_outer_mm, second_holes_mm, &mut remaining)?;
    spend(&mut remaining, 64)?;
    let na = face_normal(&a)?;
    let nb = face_normal(&b)?;
    let (axis, base, direction) =
        planar_support_intersection_line(na, &dot(na, &a.origin), nb, &dot(nb, &b.origin))
            .ok_or_else(|| refuse("Profile supports must be nonparallel"))?;
    spend(&mut remaining, 4 * first_outer_mm.len() as u64)?;
    let coordinates = first_outer_mm.iter().map(|point| &point[axis]);
    let lo = coordinates.clone().min().expect("certified outer contour");
    let hi = coordinates.max().expect("certified outer contour");
    let [start, end] = [lo, hi].map(|t| std::array::from_fn(|i| &base[i] + t * &direction[i]));
    let span = std::array::from_fn(|i| &end[i] - &start[i]);
    let left = spatial_segment_region_contacts(&a, &start, &end, &span, &mut remaining)?;
    let right = spatial_segment_region_contacts(&b, &start, &end, &span, &mut remaining)?;
    let intervals = intersect_closed_intervals(&left, &right, &mut remaining)?;
    spend(&mut remaining, 16 * intervals.len() as u64)?;
    let segments_mm = intervals
        .into_iter()
        .map(|bounds| bounds.map(|t| std::array::from_fn(|i| &start[i] + &t * &span[i])))
        .collect();
    Ok(ExactPlanarPolylineRegionIntersection {
        segments_mm,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineRegionOverlapArea {
    /// Area vector oriented by the first profile.
    pub area_vector_mm2: [Q; 3],
    pub area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Measure exact common area of two coplanar profiles with disjoint holes.
/// Boundary-only intersection gives zero area.
pub fn exact_coplanar_planar_polyline_region_overlap_area(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineRegionOverlapArea> {
    let (area, _, _) = coplanar_profile_overlap(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        max_exact_work,
        false,
    )?;
    Ok(area)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineRegionOverlapMass {
    /// Absent when the common region has zero area.
    pub centroid_mm: Option<[Q; 3]>,
    pub area_vector_mm2: [Q; 3],
    pub area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Measure the exact area and centroid of the common material of two
/// coplanar regions with holes. Area orientation follows the first profile.
pub fn exact_coplanar_planar_polyline_region_overlap_mass(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineRegionOverlapMass> {
    let (area, centroid_mm, _) = coplanar_profile_overlap(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        max_exact_work,
        true,
    )?;
    Ok(ExactCoplanarPolylineRegionOverlapMass {
        centroid_mm,
        area_vector_mm2: area.area_vector_mm2,
        area_squared_mm4: area.area_squared_mm4,
        exact_work: area.exact_work,
    })
}

fn coplanar_profile_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
    measure_centroid: bool,
) -> Result<(
    ExactCoplanarPolylineRegionOverlapArea,
    Option<[Q; 3]>,
    [Q; 2],
)> {
    let a =
        exact_planar_spatial_polyline_region_mass(first_outer_mm, first_holes_mm, max_exact_work)?;
    let mut remaining = max_exact_work - a.exact_work;
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let b = exact_planar_spatial_polyline_region_mass(second_outer_mm, second_holes_mm, remaining)?;
    remaining -= b.exact_work;
    let normal = &a.area_vector_mm2;
    let axes = plane_axes(normal);
    for point in second_outer_mm {
        spend(&mut remaining, 16)?;
        let offset = std::array::from_fn(|i| &point[i] - &first_outer_mm[0][i]);
        if !dot(&offset, normal).is_zero() {
            return Err(refuse("Profile supports must coincide"));
        }
    }
    let first = projected_profile_triangles(first_outer_mm, first_holes_mm, axes, &mut remaining)?;
    let second =
        projected_profile_triangles(second_outer_mm, second_holes_mm, axes, &mut remaining)?;
    let mut twice_area = Q::zero();
    let mut first_moment = [Q::zero(), Q::zero()];
    for (a_hole, a) in &first {
        for (b_hole, b) in &second {
            let polygon = projected_triangle_overlap(a, b, &mut remaining)?;
            let mut signed_area = Q::zero();
            let mut moment = [Q::zero(), Q::zero()];
            for (p, q) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                spend(&mut remaining, 8)?;
                let cross = &p[0] * &q[1] - &p[1] * &q[0];
                if measure_centroid {
                    spend(&mut remaining, 12)?;
                    for i in 0..2 {
                        moment[i] += (&p[i] + &q[i]) * &cross;
                    }
                }
                signed_area += cross;
            }
            if signed_area.is_zero() {
                continue;
            }
            if a_hole == b_hole {
                twice_area += signed_area.abs();
            } else {
                twice_area -= signed_area.abs();
            }
            if measure_centroid {
                spend(&mut remaining, 4)?;
                let add = signed_area.is_positive() == (a_hole == b_hole);
                for (total, value) in first_moment.iter_mut().zip(moment) {
                    if add {
                        *total += value;
                    } else {
                        *total -= value;
                    }
                }
            }
        }
    }
    spend(&mut remaining, 16)?;
    if twice_area.is_negative() {
        return Err(refuse("Negative exact profile overlap area"));
    }
    let [u, v] = axes;
    let axis = 3 - u - v;
    let centroid = if measure_centroid && twice_area.is_positive() {
        spend(&mut remaining, 24)?;
        let denominator = &twice_area * Q::from_integer(3.into());
        let mut point = [Q::zero(), Q::zero(), Q::zero()];
        point[u] = &first_moment[0] / &denominator;
        point[v] = &first_moment[1] / &denominator;
        let origin = &first_outer_mm[0];
        point[axis] = &origin[axis]
            - (&normal[u] * (&point[u] - &origin[u]) + &normal[v] * (&point[v] - &origin[v]))
                / &normal[axis];
        Some(point)
    } else {
        None
    };
    let scale = twice_area / (normal[3 - axes[0] - axes[1]].abs() * Q::from_integer(2.into()));
    let area_vector_mm2 = normal.each_ref().map(|component| component * &scale);
    Ok((
        ExactCoplanarPolylineRegionOverlapArea {
            area_squared_mm4: dot(&area_vector_mm2, &area_vector_mm2),
            area_vector_mm2,
            exact_work: max_exact_work - remaining,
        },
        centroid,
        [a.area_squared_mm4, b.area_squared_mm4],
    ))
}

type ProjectedTriangle = [[Q; 2]; 3];

fn projected_profile_triangles(
    outer: &[[Q; 3]],
    holes: &[&[[Q; 3]]],
    [u, v]: [usize; 2],
    remaining: &mut u64,
) -> Result<Vec<(bool, ProjectedTriangle)>> {
    let mut triangles = Vec::new();
    for (index, contour) in std::iter::once(outer)
        .chain(holes.iter().copied())
        .enumerate()
    {
        if *remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let report = triangulate_exact_planar_spatial_polyline(contour, *remaining)?;
        *remaining -= report.exact_work;
        for indices in report.triangles {
            spend(remaining, 12)?;
            triangles.push((
                index != 0,
                indices.map(|i| [contour[i][u].clone(), contour[i][v].clone()]),
            ));
        }
    }
    Ok(triangles)
}

fn projected_triangle_overlap(
    a: &ProjectedTriangle,
    b: &ProjectedTriangle,
    remaining: &mut u64,
) -> Result<Vec<[Q; 2]>> {
    spend(remaining, 12)?;
    let side = |a: &[Q; 2], b: &[Q; 2], p: &[Q; 2]| {
        (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0])
    };
    let positive = side(&b[0], &b[1], &b[2]).is_positive();
    let inside = |s: &Q| s.is_zero() || s.is_positive() == positive;
    let mut polygon = a.to_vec();
    for edge in 0..3 {
        let start = &b[edge];
        let end = &b[(edge + 1) % 3];
        let Some(mut previous) = polygon.last() else {
            return Ok(Vec::new());
        };
        spend(remaining, 8)?;
        let mut previous_side = side(start, end, previous);
        let mut clipped = Vec::new();
        for point in &polygon {
            spend(remaining, 12)?;
            let current_side = side(start, end, point);
            if inside(&previous_side) != inside(&current_side)
                && !previous_side.is_zero()
                && !current_side.is_zero()
            {
                spend(remaining, 16)?;
                let t = &previous_side / (&previous_side - &current_side);
                clipped.push(std::array::from_fn(|i| {
                    &previous[i] + &t * (&point[i] - &previous[i])
                }));
            }
            if inside(&current_side) {
                clipped.push(point.clone());
            }
            previous = point;
            previous_side = current_side;
        }
        polygon = clipped;
    }
    Ok(polygon)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoplanarPolylineRegionRelation {
    Disjoint,
    TouchingAtPoints,
    TouchingAlongEdges,
    PartialOverlap,
    FirstInsideSecond,
    SecondInsideFirst,
    Equal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineRegionRelation {
    pub relation: CoplanarPolylineRegionRelation,
    pub overlap_area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Classify two filled coplanar profiles. Containment includes shared
/// boundaries. Touching variants apply only when common area is zero.
pub fn classify_exact_coplanar_planar_polyline_regions(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineRegionRelation> {
    use CoplanarPolylineRegionRelation::*;

    let (area, _, [first_area, second_area]) = coplanar_profile_overlap(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        max_exact_work,
        false,
    )?;
    let mut remaining = max_exact_work - area.exact_work;
    spend(&mut remaining, 4)?;
    let overlap = area.area_squared_mm4;
    let relation = if overlap.is_zero() {
        let first = std::iter::once(first_outer_mm).chain(first_holes_mm.iter().copied());
        let second = std::iter::once(second_outer_mm).chain(second_holes_mm.iter().copied());
        let mut relation = Disjoint;
        'contours: for a in first {
            for b in second.clone() {
                for pa in a.windows(2) {
                    for pb in b.windows(2) {
                        spend(&mut remaining, 64)?;
                        if let Some((_, points)) = intersect_spatial_segments(pa, pb) {
                            if points[0] != points[1] {
                                relation = TouchingAlongEdges;
                                break 'contours;
                            }
                            relation = TouchingAtPoints;
                        }
                    }
                }
            }
        }
        relation
    } else {
        // A nonempty difference of regular closed polygonal regions
        // contains a positive-area subset of the larger region.
        match (overlap == first_area, overlap == second_area) {
            (true, true) => Equal,
            (true, false) => FirstInsideSecond,
            (false, true) => SecondInsideFirst,
            (false, false) => PartialOverlap,
        }
    };
    Ok(ExactCoplanarPolylineRegionRelation {
        relation,
        overlap_area_squared_mm4: overlap,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineRegionOverlapCells {
    /// Convex three- or four-vertex cells in first-profile winding.
    /// Interiors are disjoint. The union is the closure of the area overlap.
    pub cells_mm: Vec<Vec<[Q; 3]>>,
    pub exact_work: u64,
}

/// Construct the positive-area intersection of two profiles on a common
/// plane. The exact cells retain holes and disconnected material.
pub fn decompose_exact_coplanar_planar_polyline_region_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineRegionOverlapCells> {
    let report = decompose_exact_coplanar_planar_polyline_region_boolean(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        CoplanarPolylineBoolean::Intersection,
        max_exact_work,
    )?;
    Ok(ExactCoplanarPolylineRegionOverlapCells {
        cells_mm: report.cells_mm,
        exact_work: report.exact_work,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoplanarPolylineBoolean {
    Intersection,
    Union,
    Difference,
    SymmetricDifference,
}

impl CoplanarPolylineBoolean {
    fn contains(self, [first, second]: [bool; 2]) -> bool {
        match self {
            Self::Intersection => first && second,
            Self::Union => first || second,
            Self::Difference => first && !second,
            Self::SymmetricDifference => first != second,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineRegionBooleanCells {
    /// Convex cells with disjoint interiors, oriented like the first profile.
    pub cells_mm: Vec<Vec<[Q; 3]>>,
    pub exact_work: u64,
}

/// Decompose a regularized Boolean result into exact convex cells. The
/// result is the closure of the selected area, discarding isolated
/// zero-area remnants. Difference subtracts the second from the first.
pub fn decompose_exact_coplanar_planar_polyline_region_boolean(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineRegionBooleanCells> {
    let (report, _) = planar_profile_boolean_cells(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    Ok(report)
}

pub(super) fn planar_profile_boolean_cells(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<(ExactCoplanarPolylineRegionBooleanCells, [usize; 2])> {
    super::super::validate_work(max_exact_work)?;
    let mut remaining = max_exact_work;
    let first = prepare_planar_polyline_region(first_outer_mm, first_holes_mm, &mut remaining)?;
    let second = prepare_planar_polyline_region(second_outer_mm, second_holes_mm, &mut remaining)?;
    let normal = face_normal(&first)?;
    let [u, v] = plane_axes(normal);
    let axis = 3 - u - v;
    let mut cuts = Vec::new();
    for [a, b] in first.segments.iter().chain(&second.segments) {
        spend(&mut remaining, 16)?;
        let offset = std::array::from_fn(|i| &a[i] - &first.origin[i]);
        if !dot(&offset, normal).is_zero() {
            return Err(refuse("Profile supports must coincide"));
        }
        cuts.extend([a[u].clone(), b[u].clone()]);
    }
    for a in &first.segments {
        for b in &second.segments {
            spend(&mut remaining, 64)?;
            if let Some((_, points)) = intersect_spatial_segments(a, b) {
                cuts.extend(points.map(|point| point[u].clone()));
            }
        }
    }
    let count = cuts.len() as u64;
    spend(
        &mut remaining,
        count.saturating_mul(8 * u64::from(count.ilog2() + 1)),
    )?;
    cuts.sort_unstable();
    cuts.dedup();
    let two = Q::from_integer(2.into());
    let lift = |x: &Q, y: &Q| {
        let mut point = [Q::zero(), Q::zero(), Q::zero()];
        point[u] = x.clone();
        point[v] = y.clone();
        point[axis] = &first.origin[axis]
            - (&normal[u] * (x - &first.origin[u]) + &normal[v] * (y - &first.origin[v]))
                / &normal[axis];
        point
    };
    let mut cells_mm = Vec::new();
    for window in cuts.windows(2) {
        spend(&mut remaining, 4)?;
        let lo = &window[0];
        let hi = &window[1];
        let mid = (lo + hi) / &two;
        let bands = profile_boolean_slice_bands(
            [&first, &second],
            [u, v],
            &mid,
            operation,
            &mut remaining,
        )?;
        for [lower, upper] in bands {
            spend(&mut remaining, 64)?;
            let mut cell = vec![
                lift(lo, &profile_edge_ordinate(lower, [u, v], lo)),
                lift(hi, &profile_edge_ordinate(lower, [u, v], hi)),
                lift(hi, &profile_edge_ordinate(upper, [u, v], hi)),
                lift(lo, &profile_edge_ordinate(upper, [u, v], lo)),
            ];
            cell.dedup();
            if cell.first() == cell.last() {
                cell.pop();
            }
            if normal[axis].is_negative() {
                cell.reverse();
            }
            cells_mm.push(cell);
        }
    }
    Ok((
        ExactCoplanarPolylineRegionBooleanCells {
            cells_mm,
            exact_work: max_exact_work - remaining,
        },
        [u, v],
    ))
}

type PlanarProfileEdge = [[Q; 3]; 2];

fn profile_boolean_slice_bands<'a>(
    faces: [&'a FaceBoundary; 2],
    axes: [usize; 2],
    at: &Q,
    operation: CoplanarPolylineBoolean,
    remaining: &mut u64,
) -> Result<Vec<[&'a PlanarProfileEdge; 2]>> {
    let [u, _] = axes;
    let mut crossings = Vec::new();
    for (index, face) in faces.into_iter().enumerate() {
        for edge in &face.segments {
            spend(remaining, 4)?;
            if (&edge[0][u] < at) != (&edge[1][u] < at) {
                spend(remaining, 12)?;
                crossings.push((profile_edge_ordinate(edge, axes, at), edge, index));
            }
        }
    }
    let count = crossings.len() as u64;
    spend(
        remaining,
        count.saturating_mul(8 * (u64::from(count.checked_ilog2().unwrap_or(0)) + 1)),
    )?;
    crossings.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
    let mut inside = [false; 2];
    let mut lower = None;
    let mut bands = Vec::new();
    for group in crossings.chunk_by(|a, b| a.0 == b.0) {
        let before = operation.contains(inside);
        for (_, _, index) in group {
            spend(remaining, 4)?;
            inside[*index] = !inside[*index];
        }
        let edge = group[0].1;
        match (before, operation.contains(inside)) {
            (false, true) => lower = Some(edge),
            (true, false) => {
                bands.push([lower.take().expect("open selected band"), edge]);
            }
            _ => {}
        }
    }
    if inside != [false; 2] {
        return Err(refuse("Unexpected open planar slice"));
    }
    Ok(bands)
}

fn profile_edge_ordinate([a, b]: &[[Q; 3]; 2], [u, v]: [usize; 2], at: &Q) -> Q {
    &a[v] + (at - &a[u]) * (&b[v] - &a[v]) / (&b[u] - &a[u])
}
