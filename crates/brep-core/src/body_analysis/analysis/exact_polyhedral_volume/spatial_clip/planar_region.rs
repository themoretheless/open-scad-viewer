use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineArea {
    /// Oriented area vector in square millimeters, reversed by contour reversal.
    pub area_vector_mm2: [Q; 3],
    pub area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Certify that an explicitly closed spatial polyline encloses a simple
/// planar region and compute its exact area vector and squared area.
pub fn exact_planar_spatial_polyline_area(
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineArea> {
    super::super::validate_work(max_exact_work)?;
    if points_mm.len() < 4 || points_mm.first() != points_mm.last() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Area requires an explicitly closed contour",
        ));
    }
    let mut remaining = max_exact_work;
    for point in points_mm {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let origin = &points_mm[0];
    let mut double_area = [Q::zero(), Q::zero(), Q::zero()];
    for pair in points_mm.windows(2) {
        spend(&mut remaining, 16)?;
        let a: [Q; 3] = std::array::from_fn(|i| &pair[0][i] - &origin[i]);
        let b: [Q; 3] = std::array::from_fn(|i| &pair[1][i] - &origin[i]);
        for (k, (i, j)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            double_area[k] += &a[i] * &b[j] - &a[j] * &b[i];
        }
    }
    if double_area.iter().all(Zero::is_zero) {
        return Err(refuse("Contour has zero oriented area"));
    }
    for point in points_mm {
        spend(&mut remaining, 12)?;
        let offset = std::array::from_fn(|i| &point[i] - &origin[i]);
        if !dot(&offset, &double_area).is_zero() {
            return Err(refuse("Contour is not planar"));
        }
    }
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let topology = self_intersections_exact_spatial_polyline(points_mm, remaining)?;
    remaining -= topology.exact_work;
    if !topology.intersections.is_empty() {
        return Err(refuse("Contour has self-intersections"));
    }
    spend(&mut remaining, 12)?;
    let two = Q::from_integer(2.into());
    let area_vector_mm2 = double_area.map(|coord| coord / &two);
    Ok(ExactPlanarPolylineArea {
        area_squared_mm4: dot(&area_vector_mm2, &area_vector_mm2),
        area_vector_mm2,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineCentroid {
    pub centroid_mm: [Q; 3],
    pub area: ExactPlanarPolylineArea,
    pub exact_work: u64,
}

/// Compute the area centroid of a simple planar spatial polyline.
/// Signed triangle contributions account for concavity and orientation.
pub fn exact_planar_spatial_polyline_centroid(
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineCentroid> {
    let area = exact_planar_spatial_polyline_area(points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - area.exact_work;
    spend(&mut remaining, 16)?;
    let [i, j] = plane_axes(&area.area_vector_mm2);
    let origin = &points_mm[0];
    let mut moment = [Q::zero(), Q::zero(), Q::zero()];
    for pair in points_mm.windows(2) {
        spend(&mut remaining, 20)?;
        let a: [Q; 3] = std::array::from_fn(|k| &pair[0][k] - &origin[k]);
        let b: [Q; 3] = std::array::from_fn(|k| &pair[1][k] - &origin[k]);
        let twice_area = &a[i] * &b[j] - &a[j] * &b[i];
        for k in 0..3 {
            moment[k] += (&a[k] + &b[k]) * &twice_area;
        }
    }
    // plane_axes may return either orientation. Use the corresponding
    // oriented component of the area vector in the triangle denominator.
    let normal_axis = 3 - i - j;
    let sign = if (i + 1) % 3 == j { 6 } else { -6 };
    let denominator = &area.area_vector_mm2[normal_axis] * Q::from_integer(sign.into());
    let centroid_mm = std::array::from_fn(|k| &origin[k] + &moment[k] / &denominator);
    Ok(ExactPlanarPolylineCentroid {
        centroid_mm,
        area,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanarPolylinePointLocation {
    Interior,
    Boundary,
    Exterior,
    OffPlane,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylinePointLocations {
    /// Locations in query input order.
    pub locations: Vec<PlanarPolylinePointLocation>,
    pub exact_work: u64,
}

/// Classify a batch of rational points relative to a simple planar contour.
/// The support and contour are certified once for the whole batch.
pub fn locate_points_in_exact_planar_spatial_polyline(
    points_mm: &[[Q; 3]],
    queries_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylinePointLocations> {
    let area = exact_planar_spatial_polyline_area(points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - area.exact_work;
    let axes = plane_axes(&area.area_vector_mm2);
    spend(&mut remaining, 8 * (points_mm.len() as u64 - 1))?;
    let boundary: Vec<_> = points_mm
        .windows(2)
        .map(|pair| [pair[0].clone(), pair[1].clone()])
        .collect();
    let mut locations = Vec::new();
    for query in queries_mm {
        spend(&mut remaining, 16)?;
        validate_point(query)?;
        let offset = std::array::from_fn(|i| &query[i] - &points_mm[0][i]);
        let location = if dot(&offset, &area.area_vector_mm2).is_zero() {
            match point_in_face(&boundary, query, axes, &mut remaining)? {
                FaceLocation::Inside => PlanarPolylinePointLocation::Interior,
                FaceLocation::Boundary => PlanarPolylinePointLocation::Boundary,
                FaceLocation::Outside => PlanarPolylinePointLocation::Exterior,
            }
        } else {
            PlanarPolylinePointLocation::OffPlane
        };
        locations.push(location);
    }
    Ok(ExactPlanarPolylinePointLocations {
        locations,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylinePathClip {
    /// Closed local parameter intervals per path span, including single points.
    pub span_intervals: Vec<Vec<[Q; 2]>>,
    pub exact_work: u64,
}

/// Intersect a spatial path with the closed planar region of a simple
/// contour. Coplanar spans can produce intervals; transverse spans can
/// produce isolated points. Both include the contour boundary.
pub fn clip_spatial_path_to_exact_planar_polyline(
    contour_mm: &[[Q; 3]],
    path_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylinePathClip> {
    clip_path_to_planar_region(contour_mm, &[], path_mm, max_exact_work)
}

/// Clip to the closed material of a planar polygon with disjoint holes.
/// Hole interiors are excluded and their boundaries are retained.
pub fn clip_spatial_path_to_exact_planar_polyline_region(
    outer_mm: &[[Q; 3]],
    holes_mm: &[&[[Q; 3]]],
    path_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylinePathClip> {
    clip_path_to_planar_region(outer_mm, holes_mm, path_mm, max_exact_work)
}

fn clip_path_to_planar_region(
    outer_mm: &[[Q; 3]],
    holes_mm: &[&[[Q; 3]]],
    path_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylinePathClip> {
    if path_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Clip path requires at least two vertices",
        ));
    }
    let mut remaining = max_exact_work;
    let boundary = prepare_planar_polyline_region(outer_mm, holes_mm, &mut remaining)?;
    for point in path_mm {
        spend(&mut remaining, 4)?;
        validate_point(point)?;
    }
    let mut span_intervals = Vec::new();
    for pair in path_mm.windows(2) {
        spend(&mut remaining, 3)?;
        let direction = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        span_intervals.push(spatial_segment_region_contacts(
            &boundary,
            &pair[0],
            &pair[1],
            &direction,
            &mut remaining,
        )?);
    }
    Ok(ExactPlanarPolylinePathClip {
        span_intervals,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineRegionProjection {
    pub closest_mm: [Q; 3],
    pub distance_squared_mm2: Q,
    /// Location of the returned closest point on the region.
    pub location: PlanarPolylinePointLocation,
    pub exact_work: u64,
}

/// Find a closest point on a filled simple planar contour. If the
/// orthogonal projection lies outside, use the nearest boundary feature.
/// Boundary ties favor the first occurrence in contour order.
pub fn project_point_to_exact_planar_polyline_region(
    contour_mm: &[[Q; 3]],
    query_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineRegionProjection> {
    let area = exact_planar_spatial_polyline_area(contour_mm, max_exact_work)?;
    let mut remaining = max_exact_work - area.exact_work;
    spend(&mut remaining, 32 + 8 * (contour_mm.len() as u64 - 1))?;
    validate_point(query_mm)?;
    let normal = &area.area_vector_mm2;
    let offset = std::array::from_fn(|i| &query_mm[i] - &contour_mm[0][i]);
    let height = dot(&offset, normal);
    let scale = &height / &area.area_squared_mm4;
    let projected = std::array::from_fn(|i| &query_mm[i] - &scale * &normal[i]);
    let boundary: Vec<_> = contour_mm
        .windows(2)
        .map(|pair| [pair[0].clone(), pair[1].clone()])
        .collect();
    let location = point_in_face(&boundary, &projected, plane_axes(normal), &mut remaining)?;
    let (closest_mm, distance_squared_mm2, location) = match location {
        FaceLocation::Inside => (
            projected,
            height * scale,
            PlanarPolylinePointLocation::Interior,
        ),
        FaceLocation::Boundary => (
            projected,
            height * scale,
            PlanarPolylinePointLocation::Boundary,
        ),
        FaceLocation::Outside => {
            let mut best = None;
            for [a, b] in &boundary {
                spend(&mut remaining, 32)?;
                let (point, distance) = nearest_segment_point(query_mm, a, b);
                if best.as_ref().is_none_or(|(_, squared)| &distance < squared) {
                    best = Some((point, distance));
                }
            }
            let (point, distance) = best.expect("certified contour has boundary segments");
            (point, distance, PlanarPolylinePointLocation::Boundary)
        }
    };
    Ok(ExactPlanarPolylineRegionProjection {
        closest_mm,
        distance_squared_mm2,
        location,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineTriangulation {
    /// Positive-area triangles in contour orientation, indexing the input.
    /// Consecutive duplicates use their first occurrence.
    pub triangles: Vec<[usize; 3]>,
    pub exact_work: u64,
}

/// Triangulate a simple planar polygon using exact orientation and visibility
/// predicates. Collinear boundary vertices participate in the triangulation.
pub fn triangulate_exact_planar_spatial_polyline(
    contour_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineTriangulation> {
    let area = exact_planar_spatial_polyline_area(contour_mm, max_exact_work)?;
    let mut remaining = max_exact_work - area.exact_work;
    let [u, v] = plane_axes(&area.area_vector_mm2);
    let positive = area.area_vector_mm2[3 - u - v].is_positive();
    let side = |a: usize, b: usize, c: usize| {
        let [a, b, c] = [&contour_mm[a], &contour_mm[b], &contour_mm[c]];
        (&b[u] - &a[u]) * (&c[v] - &a[v]) - (&b[v] - &a[v]) * (&c[u] - &a[u])
    };
    let is_forward = |value: &Q| !value.is_zero() && value.is_positive() == positive;
    let mut ring = vec![0];
    for index in 1..contour_mm.len() - 1 {
        spend(&mut remaining, 4)?;
        if contour_mm[index] != contour_mm[index - 1] {
            ring.push(index);
        }
    }
    if contour_mm[*ring.last().unwrap()] == contour_mm[0] && ring.len() > 1 {
        ring.pop();
    }
    let mut triangles = Vec::new();
    while ring.len() > 3 {
        let mut ear = None;
        for index in 0..ring.len() {
            let triangle = [
                ring[(index + ring.len() - 1) % ring.len()],
                ring[index],
                ring[(index + 1) % ring.len()],
            ];
            spend(&mut remaining, 12)?;
            if !is_forward(&side(triangle[0], triangle[1], triangle[2])) {
                continue;
            }
            let mut blocked = false;
            for &point in &ring {
                spend(&mut remaining, 24)?;
                if triangle.contains(&point) {
                    continue;
                }
                if [(0, 1), (1, 2), (2, 0)].into_iter().all(|(a, b)| {
                    let signed = side(triangle[a], triangle[b], point);
                    signed.is_zero() || is_forward(&signed)
                }) {
                    blocked = true;
                    break;
                }
            }
            if !blocked {
                ear = Some((index, triangle));
                break;
            }
        }
        let (index, triangle) = ear.ok_or_else(|| refuse("No valid triangulation ear"))?;
        spend(&mut remaining, (ring.len() - index) as u64)?;
        ring.remove(index);
        triangles.push(triangle);
    }
    spend(&mut remaining, 12)?;
    let [a, b, c] =
        <[usize; 3]>::try_from(ring).map_err(|_| refuse("Expected three terminal vertices"))?;
    if !is_forward(&side(a, b, c)) {
        return Err(refuse("Degenerate terminal triangle"));
    }
    triangles.push([a, b, c]);
    Ok(ExactPlanarPolylineTriangulation {
        triangles,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineSecondMoments {
    pub centroid_mm: [Q; 3],
    pub area_squared_mm4: Q,
    /// Area-average products of coordinate offsets from the centroid.
    /// Multiplying by area gives the central second moment integrals.
    pub normalized_central_moments_mm2: [[Q; 3]; 3],
    pub exact_work: u64,
}

/// Integrate central second moments of a simple planar profile at uniform
/// area density. Normalization by area preserves exact rational values.
pub fn exact_planar_spatial_polyline_second_moments(
    contour_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineSecondMoments> {
    let properties = exact_planar_spatial_polyline_centroid(contour_mm, max_exact_work)?;
    let mut remaining = max_exact_work - properties.exact_work;
    let normalized_central_moments_mm2 = planar_region_central_moments(
        contour_mm,
        &[],
        &properties.centroid_mm,
        &properties.area.area_vector_mm2,
        &mut remaining,
    )?;
    Ok(ExactPlanarPolylineSecondMoments {
        centroid_mm: properties.centroid_mm,
        area_squared_mm4: properties.area.area_squared_mm4,
        normalized_central_moments_mm2,
        exact_work: max_exact_work - remaining,
    })
}

/// Integrate the area-normalized central second moments of a planar profile
/// with disjoint holes. Hole order and orientation do not affect the tensor.
pub fn exact_planar_spatial_polyline_region_second_moments(
    outer_mm: &[[Q; 3]],
    holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineSecondMoments> {
    if holes_mm.is_empty() {
        return exact_planar_spatial_polyline_second_moments(outer_mm, max_exact_work);
    }
    let properties = exact_planar_spatial_polyline_region_mass(outer_mm, holes_mm, max_exact_work)?;
    let mut remaining = max_exact_work - properties.exact_work;
    let normalized_central_moments_mm2 = planar_region_central_moments(
        outer_mm,
        holes_mm,
        &properties.centroid_mm,
        &properties.area_vector_mm2,
        &mut remaining,
    )?;
    Ok(ExactPlanarPolylineSecondMoments {
        centroid_mm: properties.centroid_mm,
        area_squared_mm4: properties.area_squared_mm4,
        normalized_central_moments_mm2,
        exact_work: max_exact_work - remaining,
    })
}

fn planar_region_central_moments(
    outer: &[[Q; 3]],
    holes: &[&[[Q; 3]]],
    centroid: &[Q; 3],
    area_vector: &[Q; 3],
    remaining: &mut u64,
) -> Result<[[Q; 3]; 3]> {
    let [u, v] = plane_axes(area_vector);
    let normal_area = &area_vector[3 - u - v];
    let denominator = normal_area.abs() * Q::from_integer(24.into());
    let zero_matrix = || std::array::from_fn(|_| std::array::from_fn(|_| Q::zero()));
    let mut net: [[Q; 3]; 3] = zero_matrix();
    for (index, contour) in std::iter::once(outer)
        .chain(holes.iter().copied())
        .enumerate()
    {
        spend(remaining, 24)?;
        let mut projected_area = Q::zero();
        let mut moments: [[Q; 3]; 3] = zero_matrix();
        for pair in contour.windows(2) {
            spend(remaining, 96)?;
            let a: [Q; 3] = std::array::from_fn(|i| &pair[0][i] - &centroid[i]);
            let b: [Q; 3] = std::array::from_fn(|i| &pair[1][i] - &centroid[i]);
            let twice_area = &a[u] * &b[v] - &a[v] * &b[u];
            projected_area += &twice_area;
            for i in 0..3 {
                for j in i..3 {
                    let diagonal = &a[i] * &a[j] + &b[i] * &b[j];
                    let mixed = &a[i] * &b[j] + &b[i] * &a[j];
                    moments[i][j] += (&diagonal + &diagonal + mixed) * &twice_area;
                }
            }
        }
        let add = projected_area.is_positive() == (index == 0);
        for (net_row, row) in net.iter_mut().zip(moments) {
            for (total, value) in net_row.iter_mut().zip(row) {
                if add {
                    *total += value;
                } else {
                    *total -= value;
                }
            }
        }
    }
    spend(remaining, 16)?;
    Ok(std::array::from_fn(|i| {
        std::array::from_fn(|j| &net[i.min(j)][i.max(j)] / &denominator)
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedPlanarPolylinePrincipalMoments {
    /// Inclusive bounds for the smaller and larger area-normalized moments
    /// in the profile plane. The normal direction has a zero moment.
    pub principal_bounds_mm2: [[Q; 2]; 2],
    pub centroid_mm: [Q; 3],
    pub area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Bound the two in-plane eigenvalues of a simple profile's normalized
/// central second moment tensor. Each enclosure has width at most tolerance.
pub fn bounded_planar_spatial_polyline_principal_moments(
    contour_mm: &[[Q; 3]],
    tolerance_mm2: f64,
    max_exact_work: u64,
) -> Result<BoundedPlanarPolylinePrincipalMoments> {
    let tolerance = enclosure_width(tolerance_mm2)?;
    let report = exact_planar_spatial_polyline_second_moments(contour_mm, max_exact_work)?;
    let mut remaining = max_exact_work - report.exact_work;
    spend(&mut remaining, 64)?;
    let tensor = &report.normalized_central_moments_mm2;
    let trace: Q = (0..3).map(|i| &tensor[i][i]).sum();
    let squared_trace: Q = tensor
        .iter()
        .flatten()
        .map(|component| component.pow(2))
        .sum();
    let two = Q::from_integer(2.into());
    // The normal eigenvalue is zero. Thus 2*tr(M²)-tr(M)² is the
    // squared gap between the two in-plane eigenvalues.
    let discriminant = &two * squared_trace - trace.pow(2);
    if discriminant.is_negative() {
        return Err(refuse("Invalid exact second moment spectrum"));
    }
    let [lo, hi] = bound_root_sum(vec![discriminant], &two * tolerance, &mut remaining)?;
    let principal_bounds_mm2 = [
        [
            ((&trace - &hi) / &two).max(Q::zero()),
            (&trace - &lo) / &two,
        ],
        [(&trace + lo) / &two, (trace + hi) / two],
    ];
    Ok(BoundedPlanarPolylinePrincipalMoments {
        principal_bounds_mm2,
        centroid_mm: report.centroid_mm,
        area_squared_mm4: report.area_squared_mm4,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPlanarPolylineRegionMass {
    pub centroid_mm: [Q; 3],
    /// Net area vector oriented by the outer contour.
    pub area_vector_mm2: [Q; 3],
    pub area_squared_mm4: Q,
    pub exact_work: u64,
}

/// Compute area and centroid for a planar region with strictly interior,
/// pairwise disjoint holes. Hole winding is immaterial.
pub fn exact_planar_spatial_polyline_region_mass(
    outer_mm: &[[Q; 3]],
    holes_mm: &[&[[Q; 3]]],
    max_exact_work: u64,
) -> Result<ExactPlanarPolylineRegionMass> {
    let outer = exact_planar_spatial_polyline_centroid(outer_mm, max_exact_work)?;
    let mut remaining = max_exact_work - outer.exact_work;
    let normal = &outer.area.area_vector_mm2;
    let axes = plane_axes(normal);
    let axis = 3 - axes[0] - axes[1];
    let mut weight = normal[axis].abs();
    let mut moment = outer.centroid_mm.map(|coord| coord * &weight);
    let segments = |points: &[[Q; 3]], remaining: &mut u64| -> Result<Vec<[[Q; 3]; 2]>> {
        spend(remaining, 8 * (points.len() as u64 - 1))?;
        Ok(points
            .windows(2)
            .map(|pair| [pair[0].clone(), pair[1].clone()])
            .collect())
    };
    let mut boundaries = vec![(outer_mm, segments(outer_mm, &mut remaining)?)];
    for &hole in holes_mm {
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let properties = exact_planar_spatial_polyline_centroid(hole, remaining)?;
        remaining -= properties.exact_work;
        for point in hole {
            spend(&mut remaining, 16)?;
            let offset = std::array::from_fn(|i| &point[i] - &outer_mm[0][i]);
            if !dot(&offset, normal).is_zero() {
                return Err(refuse("Hole does not lie on the outer support"));
            }
        }
        let edges = segments(hole, &mut remaining)?;
        for (index, (other, other_edges)) in boundaries.iter().enumerate() {
            for edge in &edges {
                for other_edge in other_edges {
                    spend(&mut remaining, 64)?;
                    if intersect_spatial_segments(edge, other_edge).is_some() {
                        return Err(refuse("Profile contours intersect"));
                    }
                }
            }
            let hole_location = point_in_face(other_edges, &hole[0], axes, &mut remaining)?;
            if index == 0 {
                if hole_location != FaceLocation::Inside {
                    return Err(refuse("Hole must lie strictly inside the exterior contour"));
                }
            } else if hole_location != FaceLocation::Outside
                || point_in_face(&edges, &other[0], axes, &mut remaining)? != FaceLocation::Outside
            {
                return Err(refuse("Profile holes must be disjoint and unnested"));
            }
        }
        spend(&mut remaining, 16)?;
        let hole_weight = properties.area.area_vector_mm2[axis].abs();
        for (sum, coord) in moment.iter_mut().zip(properties.centroid_mm) {
            *sum -= coord * &hole_weight;
        }
        weight -= hole_weight;
        boundaries.push((hole, edges));
    }
    spend(&mut remaining, 24)?;
    if !weight.is_positive() {
        return Err(refuse("Expected positive net profile area"));
    }
    let centroid_mm = moment.map(|component| component / &weight);
    let area_vector_mm2 = normal
        .each_ref()
        .map(|component| component * &weight / normal[axis].abs());
    Ok(ExactPlanarPolylineRegionMass {
        centroid_mm,
        area_squared_mm4: dot(&area_vector_mm2, &area_vector_mm2),
        area_vector_mm2,
        exact_work: max_exact_work - remaining,
    })
}

pub(super) fn prepare_planar_polyline_region(
    outer_mm: &[[Q; 3]],
    holes_mm: &[&[[Q; 3]]],
    remaining: &mut u64,
) -> Result<FaceBoundary> {
    if *remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let (normal, used) = if holes_mm.is_empty() {
        let area = exact_planar_spatial_polyline_area(outer_mm, *remaining)?;
        (area.area_vector_mm2, area.exact_work)
    } else {
        let mass = exact_planar_spatial_polyline_region_mass(outer_mm, holes_mm, *remaining)?;
        (mass.area_vector_mm2, mass.exact_work)
    };
    *remaining -= used;
    let mut segments = Vec::new();
    for contour in std::iter::once(outer_mm).chain(holes_mm.iter().copied()) {
        spend(remaining, 8 * (contour.len() as u64 - 1))?;
        segments.extend(
            contour
                .windows(2)
                .map(|pair| [pair[0].clone(), pair[1].clone()]),
        );
    }
    Ok(FaceBoundary {
        origin: outer_mm[0].clone(),
        normal: Some(normal),
        segments,
    })
}
