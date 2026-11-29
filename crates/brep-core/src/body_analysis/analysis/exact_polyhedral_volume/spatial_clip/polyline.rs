use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactSpatialPolylineSimplification {
    pub points_mm: Vec<[Q; 3]>,
    /// Original vertex index for each retained point. Consecutive duplicate
    /// positions are represented by their first occurrence.
    pub source_vertices: Vec<usize>,
    pub exact_work: u64,
}

/// Remove consecutive duplicate vertices and vertices strictly between
/// their neighbors on a straight segment. Preserve the oriented trace,
/// including reversals and the anchor of a closed path.
pub fn simplify_exact_spatial_polyline(
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactSpatialPolylineSimplification> {
    super::super::validate_work(max_exact_work)?;
    if points_mm.is_empty() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Polyline requires at least one point",
        ));
    }
    let mut remaining = max_exact_work;
    let mut source_vertices: Vec<usize> = Vec::new();
    for (index, point) in points_mm.iter().enumerate() {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
        if source_vertices
            .last()
            .is_some_and(|&last| points_mm[last] == *point)
        {
            continue;
        }
        while let [.., before, last] = source_vertices.as_slice() {
            spend(&mut remaining, 20)?;
            let a = &points_mm[*before];
            let b = &points_mm[*last];
            let Some(axis) = (0..3).find(|&i| a[i] != point[i]) else {
                break;
            };
            let span = &point[axis] - &a[axis];
            let offset = &b[axis] - &a[axis];
            let t = offset / span;
            if t <= Q::zero()
                || t >= Q::one()
                || (0..3).any(|i| &b[i] - &a[i] != &t * (&point[i] - &a[i]))
            {
                break;
            }
            source_vertices.pop();
        }
        source_vertices.push(index);
    }
    let points_mm = source_vertices
        .iter()
        .map(|&index| points_mm[index].clone())
        .collect();
    Ok(ExactSpatialPolylineSimplification {
        points_mm,
        source_vertices,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialPolylineProjectionHit {
    /// Global parameter interval. A stationary span can attain the minimum
    /// throughout its interval. A singleton input has parameter zero.
    pub parameters: [Q; 2],
    pub point_mm: [Q; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactSpatialPolylineProjection {
    pub distance_squared_mm2: Q,
    /// Minimizers in path order, merged at common span endpoints.
    pub hits: Vec<SpatialPolylineProjectionHit>,
    pub exact_work: u64,
}

/// Project a rational point onto a rational spatial polyline using exact
/// arithmetic. Distinct visits to the same closest point remain distinct.
pub fn project_point_to_exact_spatial_polyline(
    points_mm: &[[Q; 3]],
    query_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<ExactSpatialPolylineProjection> {
    super::super::validate_work(max_exact_work)?;
    let mut remaining = max_exact_work;
    spend(&mut remaining, 4)?;
    validate_point(query_mm)?;
    if points_mm.is_empty() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Polyline requires at least one point",
        ));
    }
    for point in points_mm {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let first = &points_mm[0];
    let mut distance_squared_mm2: Q = first
        .iter()
        .zip(query_mm)
        .map(|(p, q)| (p - q).pow(2))
        .sum();
    let mut hits: Vec<SpatialPolylineProjectionHit> = vec![SpatialPolylineProjectionHit {
        parameters: [Q::zero(), Q::zero()],
        point_mm: first.clone(),
    }];
    for (span, pair) in points_mm.windows(2).enumerate() {
        spend(&mut remaining, 32)?;
        let (point_mm, distance, t) = super::super::project_segment_point(query_mm, &pair[0], &pair[1]);
        if distance > distance_squared_mm2 {
            continue;
        }
        if distance < distance_squared_mm2 {
            distance_squared_mm2 = distance;
            hits.clear();
        }
        let origin = Q::from_integer(span.into());
        let [lo, hi] = match t {
            Some(t) => {
                let at = origin + t;
                [at.clone(), at]
            }
            None => [origin.clone(), origin + Q::one()],
        };
        if let Some(last) = hits.last_mut()
            && last.parameters[1] == lo
        {
            last.parameters[1] = hi;
        } else {
            hits.push(SpatialPolylineProjectionHit {
                parameters: [lo, hi],
                point_mm,
            });
        }
    }
    Ok(ExactSpatialPolylineProjection {
        distance_squared_mm2,
        hits,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialPolylineIntersection {
    pub spans: [usize; 2],
    /// Local endpoint parameters for each span, in first-span traversal
    /// order. The second pair can descend. A stationary span has [0, 1].
    pub parameters: [[Q; 2]; 2],
    /// Coincident spatial endpoints. Equal endpoints denote point contact.
    pub points_mm: [[Q; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactSpatialPolylineIntersections {
    /// One record per intersecting span pair, in lexicographic span order.
    pub intersections: Vec<SpatialPolylineIntersection>,
    pub exact_work: u64,
}

/// Intersect two rational spatial polylines. Shared vertices can appear
/// in multiple records, preserving their incident spans.
pub fn intersect_exact_spatial_polylines(
    first_mm: &[[Q; 3]],
    second_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactSpatialPolylineIntersections> {
    super::super::validate_work(max_exact_work)?;
    if first_mm.len() < 2 || second_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Each intersection path requires two or more points",
        ));
    }
    let mut remaining = max_exact_work;
    for point in first_mm.iter().chain(second_mm) {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let mut intersections = Vec::new();
    for (i, a) in first_mm.windows(2).enumerate() {
        for (j, b) in second_mm.windows(2).enumerate() {
            spend(&mut remaining, 64)?;
            if let Some((parameters, points_mm)) = intersect_spatial_segments(a, b) {
                intersections.push(SpatialPolylineIntersection {
                    spans: [i, j],
                    parameters,
                    points_mm,
                });
            }
        }
    }
    Ok(ExactSpatialPolylineIntersections {
        intersections,
        exact_work: max_exact_work - remaining,
    })
}

pub(super) fn intersect_spatial_segments(a: &[[Q; 3]], b: &[[Q; 3]]) -> Option<([[Q; 2]; 2], [[Q; 3]; 2])> {
    let unit = Q::zero()..=Q::one();
    let (u, v, offset): ([Q; 3], [Q; 3], [Q; 3]) = (
        std::array::from_fn(|i| &a[1][i] - &a[0][i]),
        std::array::from_fn(|i| &b[1][i] - &b[0][i]),
        std::array::from_fn(|i| &b[0][i] - &a[0][i]),
    );
    let point_on_a = |t: &Q| std::array::from_fn(|i| &a[0][i] + t * &u[i]);
    let point_on_b = |t: &Q| std::array::from_fn(|i| &b[0][i] + t * &v[i]);
    let a_axis = u.iter().position(|coord| !coord.is_zero());
    let b_axis = v.iter().position(|coord| !coord.is_zero());
    let (Some(axis), Some(b_axis)) = (a_axis, b_axis) else {
        let (point, target, swapped) = if a_axis.is_none() {
            (&a[0], b, false)
        } else {
            (&b[0], a, true)
        };
        let (_, distance, t) = super::super::project_segment_point(point, &target[0], &target[1]);
        let span = || [Q::zero(), Q::one()];
        let projected = t.map_or_else(span, |t| [t.clone(), t]);
        let parameters = if swapped {
            [projected, span()]
        } else {
            [span(), projected]
        };
        return distance
            .is_zero()
            .then(|| (parameters, [point.clone(), point.clone()]));
    };
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let determinant = &u[j] * &v[i] - &u[i] * &v[j];
        if !determinant.is_zero() {
            let ta = (&offset[j] * &v[i] - &offset[i] * &v[j]) / &determinant;
            let tb = (&u[i] * &offset[j] - &u[j] * &offset[i]) / determinant;
            if !unit.contains(&ta) || !unit.contains(&tb) {
                return None;
            }
            let point = point_on_a(&ta);
            return (point == point_on_b(&tb))
                .then(|| ([[ta.clone(), ta], [tb.clone(), tb]], [point.clone(), point]));
        }
    }
    let start = &offset[axis] / &u[axis];
    if point_on_a(&start) != b[0] {
        return None;
    }
    let end = (&b[1][axis] - &a[0][axis]) / &u[axis];
    let lo = start.clone().min(end.clone()).max(Q::zero());
    let hi = start.max(end).min(Q::one());
    if lo > hi {
        return None;
    }
    let points = [point_on_a(&lo), point_on_a(&hi)];
    let on_b = points
        .each_ref()
        .map(|q| (&q[b_axis] - &b[0][b_axis]) / &v[b_axis]);
    Some(([[lo, hi], on_b], points))
}

/// Find spatial self-intersections and retraced intervals, using original
/// span indices. Stationary spans are ignored when deciding adjacency.
/// The shared vertex of adjacent spans, including the seam of a closed path,
/// is omitted when it is their only intersection.
pub fn self_intersections_exact_spatial_polyline(
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactSpatialPolylineIntersections> {
    super::super::validate_work(max_exact_work)?;
    if points_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Self-intersection path requires at least two points",
        ));
    }
    let mut remaining = max_exact_work;
    for point in points_mm {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let mut spans = Vec::new();
    for (index, pair) in points_mm.windows(2).enumerate() {
        spend(&mut remaining, 4)?;
        if pair[0] != pair[1] {
            spans.push((index, pair));
        }
    }
    let closed = points_mm.first() == points_mm.last();
    let mut intersections = Vec::new();
    for (i, &(first, a)) in spans.iter().enumerate() {
        for (j, &(second, b)) in spans.iter().enumerate().skip(i + 1) {
            spend(&mut remaining, 64)?;
            let adjacent = j == i + 1 || (closed && i == 0 && j + 1 == spans.len());
            if let Some((parameters, points_mm)) = intersect_spatial_segments(a, b)
                && (!adjacent || points_mm[0] != points_mm[1])
            {
                intersections.push(SpatialPolylineIntersection {
                    spans: [first, second],
                    parameters,
                    points_mm,
                });
            }
        }
    }
    Ok(ExactSpatialPolylineIntersections {
        intersections,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactSpatialPolylineDistance {
    pub distance_squared_mm2: Q,
    pub spans: [usize; 2],
    pub parameters: [Q; 2],
    pub points_mm: [[Q; 3]; 2],
    pub exact_work: u64,
}

/// Find the exact squared distance and a closest pair on two spatial
/// polylines. Ties favor the first span pair, then the earliest local
/// parameters. A repeated vertex can represent a point as a stationary span.
pub fn distance_between_exact_spatial_polylines(
    first_mm: &[[Q; 3]],
    second_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactSpatialPolylineDistance> {
    super::super::validate_work(max_exact_work)?;
    if first_mm.len() < 2 || second_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Each distance path requires two or more points",
        ));
    }
    let mut remaining = max_exact_work;
    for point in first_mm.iter().chain(second_mm) {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let mut best: Option<ExactSpatialPolylineDistance> = None;
    for (i, a) in first_mm.windows(2).enumerate() {
        for (j, b) in second_mm.windows(2).enumerate() {
            spend(&mut remaining, 160)?;
            let (distance_squared_mm2, parameters, points_mm) = closest_spatial_segments(a, b);
            if best
                .as_ref()
                .is_none_or(|entry| distance_squared_mm2 < entry.distance_squared_mm2)
            {
                best = Some(ExactSpatialPolylineDistance {
                    distance_squared_mm2,
                    spans: [i, j],
                    parameters,
                    points_mm,
                    exact_work: 0,
                });
            }
        }
    }
    let mut best = best.expect("validated paths have at least one span pair");
    best.exact_work = max_exact_work - remaining;
    Ok(best)
}

fn closest_spatial_segments(a: &[[Q; 3]], b: &[[Q; 3]]) -> (Q, [Q; 2], [[Q; 3]; 2]) {
    let mut best = None;
    let mut offer = |distance: Q, parameters: [Q; 2], points: [[Q; 3]; 2]| {
        if best
            .as_ref()
            .is_none_or(|(current, at, _)| (&distance, &parameters) < (current, at))
        {
            best = Some((distance, parameters, points));
        }
    };
    // A minimum on the boundary of the parameter square is an endpoint
    // projection. Rank-deficient interior minima also reach this boundary.
    for index in 0..2 {
        let at = Q::from_integer(index.into());
        let (closest, distance, t) = super::super::project_segment_point(&a[index], &b[0], &b[1]);
        offer(
            distance,
            [at.clone(), t.unwrap_or_default()],
            [a[index].clone(), closest],
        );
        let (closest, distance, t) = super::super::project_segment_point(&b[index], &a[0], &a[1]);
        offer(
            distance,
            [t.unwrap_or_default(), at],
            [closest, b[index].clone()],
        );
    }

    let u = std::array::from_fn(|i| &a[1][i] - &a[0][i]);
    let v = std::array::from_fn(|i| &b[1][i] - &b[0][i]);
    let uu = dot(&u, &u);
    let vv = dot(&v, &v);
    let uv = dot(&u, &v);
    let determinant = &uu * &vv - uv.pow(2);
    if determinant.is_positive() {
        let offset = std::array::from_fn(|i| &b[0][i] - &a[0][i]);
        let du = dot(&u, &offset);
        let dv = dot(&v, &offset);
        let t = (&vv * &du - &uv * &dv) / &determinant;
        let s = (&uv * &du - &uu * &dv) / determinant;
        let unit = Q::zero()..=Q::one();
        if unit.contains(&t) && unit.contains(&s) {
            let first: [Q; 3] = std::array::from_fn(|i| &a[0][i] + &t * &u[i]);
            let second: [Q; 3] = std::array::from_fn(|i| &b[0][i] + &s * &v[i]);
            let distance = first.iter().zip(&second).map(|(p, q)| (p - q).pow(2)).sum();
            offer(distance, [t, s], [first, second]);
        }
    }
    best.expect("endpoint projections always exist")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedSpatialPolylineSimplification {
    pub points_mm: Vec<[Q; 3]>,
    pub source_vertices: Vec<usize>,
    /// Squared error bound for an order-preserving continuous traversal.
    pub deviation_squared_mm2: Q,
    pub exact_work: u64,
}

/// Simplify a spatial polyline within a rational distance tolerance. A chord
/// is accepted only if its clamped projections of the source vertices are
/// monotone and within tolerance. Interpolating those projections along
/// each original span proves a continuous bound in both directions.
/// Topology preservation requires a separate test.
pub fn simplify_bounded_spatial_polyline(
    points_mm: &[[Q; 3]],
    tolerance_mm: &Q,
    max_exact_work: u64,
) -> Result<BoundedSpatialPolylineSimplification> {
    super::super::validate_work(max_exact_work)?;
    if points_mm.is_empty()
        || tolerance_mm.is_negative()
        || tolerance_mm.numer().bits().max(tolerance_mm.denom().bits()) > 8192
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Expected a nonempty path and a bounded nonnegative tolerance",
        ));
    }
    let mut remaining = max_exact_work;
    for point in points_mm {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let tolerance_squared = tolerance_mm.pow(2);
    let mut source_vertices = vec![0];
    let mut deviation_squared_mm2 = Q::zero();
    let mut pending = Vec::new();
    if points_mm.len() > 1 {
        pending.push([0, points_mm.len() - 1]);
    }
    while let Some([first, last]) = pending.pop() {
        spend(&mut remaining, 4)?;
        let a = &points_mm[first];
        let b = &points_mm[last];
        let mut previous = Q::zero();
        let mut worst = Q::zero();
        let mut furthest = None;
        let mut reversal = None;
        for (offset, point) in points_mm[first + 1..last].iter().enumerate() {
            spend(&mut remaining, 32)?;
            let (_, distance, t) = super::super::project_segment_point(point, a, b);
            let t = t.unwrap_or_default();
            let index = first + 1 + offset;
            if t < previous {
                reversal = Some(index);
                break;
            }
            previous = t;
            if distance > worst {
                worst = distance;
                furthest = Some(index);
            }
        }
        if let Some(split) = reversal.or(furthest.filter(|_| a == b || worst > tolerance_squared)) {
            pending.push([split, last]);
            pending.push([first, split]);
        } else {
            deviation_squared_mm2 = deviation_squared_mm2.max(worst);
            source_vertices.push(last);
        }
    }
    let points_mm = source_vertices
        .iter()
        .map(|&index| points_mm[index].clone())
        .collect();
    Ok(BoundedSpatialPolylineSimplification {
        points_mm,
        source_vertices,
        deviation_squared_mm2,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodedSpatialPolylineEdge {
    pub source_span: usize,
    pub parameters: [Q; 2],
    /// Start and end node indices in traversal order.
    pub nodes: [usize; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactNodedSpatialPolyline {
    /// Unique exact positions, indexed in order of first visit.
    pub nodes_mm: Vec<[Q; 3]>,
    /// Directed occurrences in source order, including retracing and stationary spans.
    pub edges: Vec<NodedSpatialPolylineEdge>,
    pub exact_work: u64,
}

/// Split a spatial polyline at self-crossings, nonlocal touches and both
/// ends of every overlap. Coincident positions share a node.
pub fn node_exact_spatial_polyline(
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactNodedSpatialPolyline> {
    let report = self_intersections_exact_spatial_polyline(points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - report.exact_work;
    spend(&mut remaining, 4 * (points_mm.len() as u64 - 1))?;
    let mut cuts = vec![vec![Q::zero(), Q::one()]; points_mm.len() - 1];
    for hit in report.intersections {
        spend(&mut remaining, 4)?;
        for (span, parameters) in hit.spans.into_iter().zip(hit.parameters) {
            cuts[span].extend(parameters);
        }
    }
    let mut nodes_mm = Vec::new();
    let mut indices = BTreeMap::new();
    let mut edges = Vec::new();
    for (source_span, (pair, mut parameters)) in points_mm.windows(2).zip(cuts).enumerate() {
        let count = parameters.len() as u64;
        spend(
            &mut remaining,
            count.saturating_mul(8 * u64::from(count.ilog2() + 1)),
        )?;
        parameters.sort_unstable();
        parameters.dedup();
        let direction: [Q; 3] = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        let mut previous = None;
        for at in parameters {
            let depth = u64::from((indices.len() + 1).ilog2()) + 1;
            spend(&mut remaining, 16 + 8 * depth)?;
            let point = std::array::from_fn(|i| &pair[0][i] + &at * &direction[i]);
            let node = *indices.entry(point.clone()).or_insert_with(|| {
                let index = nodes_mm.len();
                nodes_mm.push(point);
                index
            });
            if let Some((lo, start)) = previous {
                edges.push(NodedSpatialPolylineEdge {
                    source_span,
                    parameters: [lo, at.clone()],
                    nodes: [start, node],
                });
            }
            previous = Some((at, node));
        }
    }
    Ok(ExactNodedSpatialPolyline {
        nodes_mm,
        edges,
        exact_work: max_exact_work - remaining,
    })
}
