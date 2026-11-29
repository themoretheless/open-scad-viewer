use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathFaceContacts {
    pub span: usize,
    pub face: usize,
    /// Closed local parameter intervals, including isolated intersections.
    pub intervals: Vec<[Q; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathBoundaryContacts {
    /// Nonempty contacts in path order, then by source face index.
    pub contacts: Vec<PolyhedralPathFaceContacts>,
    pub exact_work: u64,
}

/// Compute the full set of zero-radius contacts between a spatial polyline
/// and the boundary of a qualified polyhedral solid. Coplanar overlaps are
/// clipped against the retained face, so holes can split the contact set.
pub fn exact_polyhedral_path_boundary_contacts(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathBoundaryContacts> {
    let mut remaining = max_exact_work;
    let faces = prepare_path_faces(solid, points_mm, &mut remaining)?;
    let mut contacts = Vec::new();
    for (span, pair) in points_mm.windows(2).enumerate() {
        contacts.extend(span_face_contacts(
            &faces,
            span,
            &pair[0],
            &pair[1],
            &mut remaining,
        )?);
    }
    Ok(ExactPolyhedralPathBoundaryContacts {
        contacts,
        exact_work: max_exact_work - remaining,
    })
}

fn prepare_path_faces(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    remaining: &mut u64,
) -> Result<BTreeMap<usize, FaceBoundary>> {
    if points_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Spatial path requires at least two points",
        ));
    }
    let faces = prepare_faces(solid, remaining)?;
    for point in points_mm {
        spend(remaining, 1)?;
        validate_point(point)?;
    }
    Ok(faces)
}

fn span_face_contacts(
    faces: &BTreeMap<usize, FaceBoundary>,
    span: usize,
    start: &[Q; 3],
    end: &[Q; 3],
    remaining: &mut u64,
) -> Result<Vec<PolyhedralPathFaceContacts>> {
    let mut contacts = Vec::new();
    let direction: [Q; 3] = std::array::from_fn(|i| &end[i] - &start[i]);
    spend(remaining, 3)?;
    for (&face, boundary) in faces {
        let intervals =
            spatial_segment_region_contacts(boundary, start, end, &direction, remaining)?;
        if !intervals.is_empty() {
            contacts.push(PolyhedralPathFaceContacts {
                span,
                face,
                intervals,
            });
        }
    }
    Ok(contacts)
}

pub(super) fn spatial_segment_region_contacts(
    boundary: &FaceBoundary,
    start: &[Q; 3],
    end: &[Q; 3],
    direction: &[Q; 3],
    remaining: &mut u64,
) -> Result<Vec<[Q; 2]>> {
    use super::super::section_loops::clip::clip_planar_segment;

    spend(remaining, 24)?;
    let normal = face_normal(boundary)?;
    let delta = std::array::from_fn(|i| &boundary.origin[i] - &start[i]);
    let numerator = dot(normal, &delta);
    let denominator = dot(normal, direction);
    let axes = plane_axes(normal);
    if denominator.is_zero() {
        if !numerator.is_zero() {
            return Ok(Vec::new());
        }
        return clip_planar_segment(
            boundary.segments.iter().map(|[a, b]| (a, b)),
            axes,
            start,
            end,
            remaining,
            |point, remaining| {
                Ok(point_in_face(&boundary.segments, point, axes, remaining)?
                    != FaceLocation::Outside)
            },
        );
    }
    let t = numerator / denominator;
    if t.is_negative() || t > Q::one() {
        return Ok(Vec::new());
    }
    let point = std::array::from_fn(|i| &start[i] + &t * &direction[i]);
    if point_in_face(&boundary.segments, &point, axes, remaining)? == FaceLocation::Outside {
        return Ok(Vec::new());
    }
    Ok(vec![[t.clone(), t]])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathMaterialClip {
    /// Sorted, disjoint closed intervals of local parameters for each span.
    pub span_intervals: Vec<Vec<[Q; 2]>>,
    pub exact_work: u64,
}

/// Clip a spatial polyline to the closed material of a qualified polyhedral
/// solid. Intervals include boundary overlaps and isolated tangencies.
pub fn exact_polyhedral_path_material_clip(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathMaterialClip> {
    let (span_intervals, exact_work) =
        partition_path(solid, points_mm, max_exact_work, |intervals, part| {
            if part.location != PolyhedralPathLocation::Exterior {
                append_closed_interval(intervals, part.parameters);
            }
        })?;
    Ok(ExactPolyhedralPathMaterialClip {
        span_intervals,
        exact_work,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralInteriorInterval {
    pub parameters: [Q; 2],
    /// Whether the start and end parameters, respectively, are strictly inside.
    pub endpoints_included: [bool; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathInteriorClip {
    /// Strict interior intervals in local parameter order, one list per span.
    pub span_intervals: Vec<Vec<PolyhedralInteriorInterval>>,
    pub exact_work: u64,
}

/// Clip a spatial polyline to the strict interior of a qualified polyhedral
/// solid. Boundary runs and isolated contacts are excluded from the result.
pub fn exact_polyhedral_path_interior_clip(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathInteriorClip> {
    let (span_intervals, exact_work) =
        partition_path(solid, points_mm, max_exact_work, |intervals, part| {
            if part.location == PolyhedralPathLocation::Interior {
                intervals.push(PolyhedralInteriorInterval {
                    parameters: part.parameters,
                    endpoints_included: part.endpoints_included,
                });
            }
        })?;
    Ok(ExactPolyhedralPathInteriorClip {
        span_intervals,
        exact_work,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolyhedralPathLocation {
    Interior,
    Boundary,
    Exterior,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathPart {
    pub location: PolyhedralPathLocation,
    pub parameters: [Q; 2],
    /// Whether the start and end parameters, respectively, belong to this part.
    pub endpoints_included: [bool; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathPartition {
    /// Disjoint parts covering [0, 1] in order for each local span.
    pub spans: Vec<Vec<PolyhedralPathPart>>,
    pub exact_work: u64,
}

/// Partition each polyline span into strict interior, boundary and exterior
/// parts. Isolated contacts remain distinct zero-width boundary parts.
pub fn exact_polyhedral_path_partition(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathPartition> {
    let (spans, exact_work) = partition_path(solid, points_mm, max_exact_work, Vec::push)?;
    Ok(ExactPolyhedralPathPartition { spans, exact_work })
}

fn partition_path<T>(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
    mut visit: impl FnMut(&mut Vec<T>, PolyhedralPathPart),
) -> Result<(Vec<Vec<T>>, u64)> {
    let mut remaining = max_exact_work;
    let faces = prepare_path_faces(solid, points_mm, &mut remaining)?;
    let mut span_intervals = Vec::new();
    for (span, pair) in points_mm.windows(2).enumerate() {
        let [start, end] = [&pair[0], &pair[1]];
        let contacts = span_face_contacts(&faces, span, start, end, &mut remaining)?
            .into_iter()
            .flat_map(|contact| contact.intervals)
            .collect();
        let boundary = merge_closed_intervals(contacts, &mut remaining)?;

        let mut intervals = Vec::new();
        let mut cursor = Q::zero();
        let mut start_included = true;
        let direction: [Q; 3] = std::array::from_fn(|i| &end[i] - &start[i]);
        let two = Q::from_integer(2.into());
        for contact in boundary.into_iter().map(Some).chain([None]) {
            let end_included = contact.is_none();
            let lo = contact
                .as_ref()
                .map_or_else(Q::one, |interval| interval[0].clone());
            if cursor < lo {
                spend(&mut remaining, 8)?;
                let t = (&cursor + &lo) / &two;
                let point = std::array::from_fn(|i| &start[i] + &t * &direction[i]);
                let location = match classify_open_point(&faces, &point, &mut remaining)? {
                    PolyhedralPointLocation::Material => PolyhedralPathLocation::Interior,
                    PolyhedralPointLocation::Exterior => PolyhedralPathLocation::Exterior,
                    PolyhedralPointLocation::Boundary { .. } => {
                        return Err(refuse("Path gap intersects boundary"));
                    }
                };
                visit(
                    &mut intervals,
                    PolyhedralPathPart {
                        location,
                        parameters: [cursor.clone(), lo],
                        endpoints_included: [start_included, end_included],
                    },
                );
            }
            if let Some([lo, hi]) = contact {
                cursor = hi.clone();
                start_included = false;
                visit(
                    &mut intervals,
                    PolyhedralPathPart {
                        location: PolyhedralPathLocation::Boundary,
                        parameters: [lo, hi],
                        endpoints_included: [true, true],
                    },
                );
            }
        }
        span_intervals.push(intervals);
    }
    Ok((span_intervals, max_exact_work - remaining))
}

pub(super) fn merge_closed_intervals(mut intervals: Vec<[Q; 2]>, remaining: &mut u64) -> Result<Vec<[Q; 2]>> {
    let count = intervals.len() as u64;
    spend(
        remaining,
        count.saturating_mul(8 * (u64::from(count.checked_ilog2().unwrap_or(0)) + 1)),
    )?;
    intervals.sort_unstable();
    spend(remaining, count.saturating_mul(4))?;
    let mut merged = Vec::new();
    for interval in intervals {
        append_closed_interval(&mut merged, interval);
    }
    Ok(merged)
}

fn append_closed_interval(intervals: &mut Vec<[Q; 2]>, interval: [Q; 2]) {
    if let Some(last) = intervals.last_mut()
        && last[1] >= interval[0]
    {
        if interval[1] > last[1] {
            last[1] = interval[1].clone();
        }
    } else {
        intervals.push(interval);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedPolyhedralPathMaterialLength {
    /// Inclusive bounds in millimeters for distance traveled in closed material.
    pub length_bounds_mm: [Q; 2],
    pub exact_work: u64,
}

/// Bound the length of a polyline restricted to a qualified polyhedral solid.
/// Boundary travel contributes to length, and repeated traversals count separately.
pub fn bounded_polyhedral_path_material_length(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    tolerance_mm: f64,
    max_exact_work: u64,
) -> Result<BoundedPolyhedralPathMaterialLength> {
    let tolerance = enclosure_width(tolerance_mm)?;
    let clip = exact_polyhedral_path_material_clip(solid, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - clip.exact_work;
    let mut squares = Vec::new();
    for (pair, intervals) in points_mm.windows(2).zip(clip.span_intervals) {
        spend(&mut remaining, 8)?;
        let mut fraction = Q::zero();
        for [lo, hi] in intervals {
            spend(&mut remaining, 4)?;
            fraction += hi - lo;
        }
        if fraction.is_positive() {
            let direction = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
            let square = dot(&direction, &direction);
            if square.is_positive() {
                squares.push(fraction.pow(2) * square);
            }
        }
    }
    let length_bounds_mm = bound_root_sum(squares, tolerance, &mut remaining)?;
    Ok(BoundedPolyhedralPathMaterialLength {
        length_bounds_mm,
        exact_work: max_exact_work - remaining,
    })
}

/// A connected interval of exterior parameters within a single path span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralExteriorInterval {
    pub parameters: [Q; 2],
    /// Whether the start and end parameters, respectively, are exterior.
    pub endpoints_included: [bool; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathExteriorClip {
    /// Exterior intervals for each path span, ordered by local parameter.
    pub span_intervals: Vec<Vec<PolyhedralExteriorInterval>>,
    pub exact_work: u64,
}

/// Clip a spatial polyline to the exterior of a qualified polyhedral solid.
/// Boundary points are excluded, so a tangency splits an exterior interval.
pub fn exact_polyhedral_path_exterior_clip(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathExteriorClip> {
    let material = exact_polyhedral_path_material_clip(solid, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - material.exact_work;
    let mut span_intervals = Vec::with_capacity(material.span_intervals.len());
    for intervals in material.span_intervals {
        spend(&mut remaining, 4)?;
        let mut exterior = Vec::new();
        let mut start = Q::zero();
        let mut include_start = true;
        for [lo, hi] in intervals {
            spend(&mut remaining, 4)?;
            if start < lo {
                exterior.push(PolyhedralExteriorInterval {
                    parameters: [start, lo],
                    endpoints_included: [include_start, false],
                });
            }
            start = hi;
            include_start = false;
        }
        if start < Q::one() {
            exterior.push(PolyhedralExteriorInterval {
                parameters: [start, Q::one()],
                endpoints_included: [include_start, true],
            });
        }
        span_intervals.push(exterior);
    }
    Ok(ExactPolyhedralPathExteriorClip {
        span_intervals,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathBoundaryEvent {
    /// Closed range of global parameters, measured as span index plus local parameter.
    /// A single parameter denotes an isolated contact.
    pub parameters: [Q; 2],
    /// Interior or exterior immediately before contact. None at path start.
    pub before: Option<PolyhedralPathLocation>,
    /// Interior or exterior immediately after contact. None at path end.
    pub after: Option<PolyhedralPathLocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathBoundaryEvents {
    pub events: Vec<PolyhedralPathBoundaryEvent>,
    pub exact_work: u64,
}

/// Report connected contacts with the boundary along an ordered polyline.
/// Boundary ranges meeting at a shared path vertex form a single event.
pub fn exact_polyhedral_path_boundary_events(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathBoundaryEvents> {
    let partition = exact_polyhedral_path_partition(solid, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - partition.exact_work;
    let mut events = Vec::new();
    let mut previous = None;
    let mut pending: Option<PolyhedralPathBoundaryEvent> = None;
    for (span, parts) in partition.spans.into_iter().enumerate() {
        let origin = Q::from_integer(span.into());
        for part in parts {
            spend(&mut remaining, 8)?;
            if part.location == PolyhedralPathLocation::Boundary {
                let [lo, hi] = part.parameters;
                let end = &origin + hi;
                if let Some(event) = &mut pending {
                    event.parameters[1] = end;
                } else {
                    pending = Some(PolyhedralPathBoundaryEvent {
                        parameters: [&origin + lo, end],
                        before: previous,
                        after: None,
                    });
                }
            } else {
                previous = Some(part.location);
                if let Some(mut event) = pending.take() {
                    event.after = previous;
                    events.push(event);
                }
            }
        }
    }
    events.extend(pending);
    Ok(ExactPolyhedralPathBoundaryEvents {
        events,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedPolyhedralPathLengthBreakdown {
    pub interior_bounds_mm: [Q; 2],
    pub boundary_bounds_mm: [Q; 2],
    pub exterior_bounds_mm: [Q; 2],
    pub exact_work: u64,
}

/// Enclose the distance traveled in each location. The requested absolute
/// tolerance bounds the width of each enclosure independently.
pub fn bounded_polyhedral_path_length_breakdown(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    tolerance_mm: f64,
    max_exact_work: u64,
) -> Result<BoundedPolyhedralPathLengthBreakdown> {
    let tolerance = enclosure_width(tolerance_mm)?;
    let partition = exact_polyhedral_path_partition(solid, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - partition.exact_work;
    let [mut interior, mut boundary, mut exterior] = [Vec::new(), Vec::new(), Vec::new()];
    for (pair, parts) in points_mm.windows(2).zip(partition.spans) {
        spend(&mut remaining, 12)?;
        let mut fractions = [Q::zero(), Q::zero(), Q::zero()];
        for part in parts {
            spend(&mut remaining, 4)?;
            let [lo, hi] = part.parameters;
            let index = match part.location {
                PolyhedralPathLocation::Interior => 0,
                PolyhedralPathLocation::Boundary => 1,
                PolyhedralPathLocation::Exterior => 2,
            };
            fractions[index] += hi - lo;
        }
        let direction = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        let length_squared = dot(&direction, &direction);
        if length_squared.is_zero() {
            continue;
        }
        for (fraction, squares) in
            fractions
                .into_iter()
                .zip([&mut interior, &mut boundary, &mut exterior])
        {
            if fraction.is_positive() {
                spend(&mut remaining, 4)?;
                squares.push(fraction.pow(2) * &length_squared);
            }
        }
    }
    Ok(BoundedPolyhedralPathLengthBreakdown {
        interior_bounds_mm: bound_root_sum(interior, tolerance.clone(), &mut remaining)?,
        boundary_bounds_mm: bound_root_sum(boundary, tolerance.clone(), &mut remaining)?,
        exterior_bounds_mm: bound_root_sum(exterior, tolerance, &mut remaining)?,
        exact_work: max_exact_work - remaining,
    })
}
