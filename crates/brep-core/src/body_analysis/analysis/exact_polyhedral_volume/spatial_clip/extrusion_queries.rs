use super::*;

/// Compute exact centroidal inertia at unit volumetric density for an
/// extruded planar Boolean region. Rational mesh coordinates are retained
/// through signed tetrahedral integration.
pub fn exact_coplanar_polyline_boolean_extrusion_inertia(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<super::super::ExactPolyhedralInertia> {
    let extrusion = extrude_exact_coplanar_planar_polyline_region_boolean(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        sweep_mm,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - extrusion.exact_work;
    let mut six_volume = Q::zero();
    let mut first = std::array::from_fn(|_| Q::zero());
    let mut second = std::array::from_fn(|_| std::array::from_fn(|_| Q::zero()));
    for indices in extrusion.triangles {
        spend(&mut remaining, 96)?;
        let [a, b, c] = indices.map(|i| &extrusion.vertices_mm[i]);
        let signed = super::super::determinant(a, b, c);
        super::super::accumulate_tetrahedron_moments(&mut first, &mut second, [a, b, c], &signed);
        six_volume += signed;
    }
    spend(&mut remaining, 48)?;
    if !six_volume.is_positive() || six_volume != extrusion.volume_mm3 * Q::from_integer(6.into()) {
        return Err(refuse(
            "Extrusion inertia requires matching positive swept volume",
        ));
    }
    Ok(super::super::finish_polyhedral_inertia(
        first,
        second,
        six_volume,
        max_exact_work - remaining,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineBooleanExtrusionLocations {
    /// Locations in the same order as the queries.
    pub locations: Vec<PolyhedralPathLocation>,
    pub exact_work: u64,
}

/// Classify points against an exact Boolean profile swept along a rational
/// vector. Recover the base point by inverting the sweep and use only
/// exterior and hole edges, so the internal cell seams are transparent.
pub fn locate_points_in_exact_coplanar_polyline_boolean_extrusion(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    queries_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanExtrusionLocations> {
    let (footprint, mut remaining) = prepare_boolean_extrusion_queries(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        sweep_mm,
        max_exact_work,
    )?;
    let origin = &first_outer_mm[0];
    let mut locations = Vec::new();
    for query in queries_mm {
        spend(&mut remaining, 28)?;
        validate_point(query)?;
        let mut location = PolyhedralPathLocation::Exterior;
        if !footprint.edges.is_empty() {
            let t = footprint.parameter(query, origin);
            if !t.is_negative() && t <= Q::one() {
                let base = std::array::from_fn(|i| &query[i] - &t * &sweep_mm[i]);
                location =
                    match point_in_face(&footprint.edges, &base, footprint.axes, &mut remaining)? {
                        FaceLocation::Outside => PolyhedralPathLocation::Exterior,
                        FaceLocation::Boundary => PolyhedralPathLocation::Boundary,
                        FaceLocation::Inside if t.is_zero() || t.is_one() => {
                            PolyhedralPathLocation::Boundary
                        }
                        FaceLocation::Inside => PolyhedralPathLocation::Interior,
                    };
            }
        }
        locations.push(location);
    }
    Ok(ExactCoplanarPolylineBooleanExtrusionLocations {
        locations,
        exact_work: max_exact_work - remaining,
    })
}

struct BooleanExtrusionFootprint {
    edges: Vec<[[Q; 3]; 2]>,
    axes: [usize; 2],
    normal: [Q; 3],
    height: Q,
}

impl BooleanExtrusionFootprint {
    fn parameter(&self, point: &[Q; 3], origin: &[Q; 3]) -> Q {
        let offset = std::array::from_fn(|i| &point[i] - &origin[i]);
        dot(&self.normal, &offset) / &self.height
    }
}

fn prepare_boolean_extrusion_queries(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<(BooleanExtrusionFootprint, u64)> {
    validate_point(sweep_mm)?;
    if sweep_mm.iter().all(Zero::is_zero) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Extrusion requires a nonzero vector",
        ));
    }
    let (report, axes) = planar_profile_boolean_boundary(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    let origin = &first_outer_mm[0];
    let mut normal = [Q::zero(), Q::zero(), Q::zero()];
    for [a, b] in &report.edges_mm {
        spend(&mut remaining, 20)?;
        let a: [Q; 3] = std::array::from_fn(|i| &a[i] - &origin[i]);
        let b: [Q; 3] = std::array::from_fn(|i| &b[i] - &origin[i]);
        for (k, (i, j)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
            normal[k] += &a[i] * &b[j] - &a[j] * &b[i];
        }
    }
    spend(&mut remaining, 8)?;
    let height = dot(&normal, sweep_mm);
    if height.is_zero() && !report.edges_mm.is_empty() {
        return Err(refuse("Extrusion vector lies in the profile plane"));
    }
    Ok((
        BooleanExtrusionFootprint {
            edges: report.edges_mm,
            axes,
            normal,
            height,
        },
        remaining,
    ))
}

/// Clip each span to the closed material of a rational extrusion. The
/// result retains cap and wall contacts, including isolated contacts.
pub fn clip_path_to_exact_coplanar_polyline_boolean_extrusion(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    path_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathMaterialClip> {
    use super::super::section_loops::clip::clip_planar_segment;

    if path_mm.len() < 2 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Clip path requires at least two vertices",
        ));
    }
    let (footprint, mut remaining) = prepare_boolean_extrusion_queries(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        sweep_mm,
        max_exact_work,
    )?;
    let origin = &first_outer_mm[0];
    let mut projected = Vec::new();
    for point in path_mm {
        spend(&mut remaining, 28)?;
        validate_point(point)?;
        if !footprint.edges.is_empty() {
            let t = footprint.parameter(point, origin);
            let base: [Q; 3] = std::array::from_fn(|i| &point[i] - &t * &sweep_mm[i]);
            projected.push((t, base));
        }
    }
    let mut span_intervals = Vec::new();
    if footprint.edges.is_empty() {
        span_intervals.resize_with(path_mm.len() - 1, Vec::new);
    }
    for pair in projected.windows(2) {
        spend(&mut remaining, 16)?;
        let (start_t, start) = &pair[0];
        let (end_t, end) = &pair[1];
        let delta = end_t - start_t;
        let unit = Q::zero()..=Q::one();
        let axial = if delta.is_zero() {
            if !unit.contains(start_t) {
                span_intervals.push(Vec::new());
                continue;
            }
            [Q::zero(), Q::one()]
        } else {
            let at_bottom = -start_t / &delta;
            let at_top = (Q::one() - start_t) / delta;
            [
                at_bottom.clone().min(at_top.clone()).max(Q::zero()),
                at_bottom.max(at_top).min(Q::one()),
            ]
        };
        if axial[0] > axial[1] {
            span_intervals.push(Vec::new());
            continue;
        }
        let planar = clip_planar_segment(
            footprint.edges.iter().map(|[a, b]| (a, b)),
            footprint.axes,
            start,
            end,
            &mut remaining,
            |point, remaining| {
                Ok(
                    point_in_face(&footprint.edges, point, footprint.axes, remaining)?
                        != FaceLocation::Outside,
                )
            },
        )?;
        span_intervals.push(intersect_closed_intervals(
            &planar,
            &[axial],
            &mut remaining,
        )?);
    }
    Ok(ExactPolyhedralPathMaterialClip {
        span_intervals,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedCoplanarPolylineBooleanExtrusionArea {
    pub cap_bounds_mm2: [Q; 2],
    pub wall_bounds_mm2: [Q; 2],
    pub total_bounds_mm2: [Q; 2],
    pub exact_work: u64,
}

/// Enclose the surface area of a rational Boolean extrusion. The total
/// enclosure has width at most the requested tolerance.
pub fn bounded_coplanar_polyline_boolean_extrusion_area(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    tolerance_mm2: f64,
    max_exact_work: u64,
) -> Result<BoundedCoplanarPolylineBooleanExtrusionArea> {
    let tolerance = enclosure_width(tolerance_mm2)? / Q::from_integer(2.into());
    let (footprint, mut remaining) = prepare_boolean_extrusion_queries(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        sweep_mm,
        max_exact_work,
    )?;
    spend(&mut remaining, 12)?;
    // The footprint normal is the sum of edge cross products and hence
    // already has length equal to the combined area of the two caps.
    let cap = dot(&footprint.normal, &footprint.normal);
    let mut walls = Vec::new();
    for [a, b] in footprint.edges {
        spend(&mut remaining, 24)?;
        let edge: [Q; 3] = std::array::from_fn(|i| &b[i] - &a[i]);
        let cross = [(1, 2), (2, 0), (0, 1)]
            .map(|(i, j)| &edge[i] * &sweep_mm[j] - &edge[j] * &sweep_mm[i]);
        walls.push(dot(&cross, &cross));
    }
    let cap_bounds_mm2 = bound_root_sum(vec![cap], tolerance.clone(), &mut remaining)?;
    let wall_bounds_mm2 = bound_root_sum(walls, tolerance, &mut remaining)?;
    let total_bounds_mm2 = std::array::from_fn(|i| &cap_bounds_mm2[i] + &wall_bounds_mm2[i]);
    Ok(BoundedCoplanarPolylineBooleanExtrusionArea {
        cap_bounds_mm2,
        wall_bounds_mm2,
        total_bounds_mm2,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactBooleanExtrusionSection {
    /// Positive-area convex section cells, oriented by the supplied normal.
    pub cells_mm: Vec<Vec<[Q; 3]>>,
    pub exact_work: u64,
}

/// Slice a rational Boolean extrusion by the plane `normal · point = offset`.
/// The plane must be transverse to the sweep vector. Cells represent the
/// closure of the positive-area section, including a coincident cap.
pub fn section_exact_coplanar_polyline_boolean_extrusion(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    normal: &[Q; 3],
    offset: &Q,
    max_exact_work: u64,
) -> Result<ExactBooleanExtrusionSection> {
    super::super::validate_work(max_exact_work)?;
    validate_point(sweep_mm)?;
    validate_point(normal)?;
    if offset.numer().bits().max(offset.denom().bits()) > 8192 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Section plane offset exceeds the exact bit limit",
        ));
    }
    let height = dot(normal, sweep_mm);
    if height.is_zero() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Section plane must be transverse to the sweep vector",
        ));
    }
    let (report, _) = planar_profile_boolean_cells(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    if let Some(cell) = report.cells_mm.first() {
        spend(&mut remaining, 24)?;
        let a = std::array::from_fn(|i| &cell[1][i] - &cell[0][i]);
        let b = std::array::from_fn(|i| &cell[2][i] - &cell[0][i]);
        if super::super::determinant(&a, &b, sweep_mm).is_zero() {
            return Err(refuse("Extrusion vector lies in the profile plane"));
        }
    }
    let [s, t] = plane_axes(normal);
    let positive = normal[3 - s - t].is_positive();
    let mut cells_mm = Vec::new();
    for cell in report.cells_mm {
        let mut projected = Vec::new();
        for point in cell {
            spend(&mut remaining, 16)?;
            let parameter = (offset - dot(normal, &point)) / &height;
            projected.push((point, parameter));
        }
        let clipped = clip_section_cell_parameter(projected, Q::zero(), true, &mut remaining)?;
        let clipped = clip_section_cell_parameter(clipped, Q::one(), false, &mut remaining)?;
        let mut lifted = Vec::new();
        for (point, alpha) in clipped {
            spend(&mut remaining, 12)?;
            lifted.push(std::array::from_fn(|i| &point[i] + &alpha * &sweep_mm[i]));
        }
        lifted.dedup();
        if lifted.len() > 1 && lifted.first() == lifted.last() {
            lifted.pop();
        }
        if lifted.len() < 3 {
            continue;
        }
        spend(&mut remaining, 8 * lifted.len() as u64)?;
        let twice_area: Q = lifted
            .iter()
            .zip(lifted.iter().cycle().skip(1))
            .map(|(a, b): (&[Q; 3], &[Q; 3])| &a[s] * &b[t] - &a[t] * &b[s])
            .sum();
        if twice_area.is_zero() {
            continue;
        }
        if twice_area.is_positive() != positive {
            lifted.reverse();
        }
        cells_mm.push(lifted);
    }
    Ok(ExactBooleanExtrusionSection {
        cells_mm,
        exact_work: max_exact_work - remaining,
    })
}

fn clip_section_cell_parameter(
    polygon: Vec<([Q; 3], Q)>,
    limit: Q,
    keep_above: bool,
    remaining: &mut u64,
) -> Result<Vec<([Q; 3], Q)>> {
    let Some(mut prior) = polygon.last() else {
        return Ok(Vec::new());
    };
    let inside = |parameter: &Q| {
        if keep_above {
            parameter >= &limit
        } else {
            parameter <= &limit
        }
    };
    let mut result = Vec::new();
    for next in &polygon {
        spend(remaining, 8)?;
        if inside(&prior.1) != inside(&next.1) && prior.1 != limit && next.1 != limit {
            spend(remaining, 20)?;
            let fraction = (&limit - &prior.1) / (&next.1 - &prior.1);
            let point =
                std::array::from_fn(|i| &prior.0[i] + &fraction * (&next.0[i] - &prior.0[i]));
            result.push((point, limit.clone()));
        }
        if inside(&next.1) {
            result.push(next.clone());
        }
        prior = next;
    }
    Ok(result)
}

pub(super) fn planar_support_intersection_line(
    na: &[Q; 3],
    da: &Q,
    nb: &[Q; 3],
    db: &Q,
) -> Option<(usize, [Q; 3], [Q; 3])> {
    let cross = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| &na[i] * &nb[j] - &na[j] * &nb[i]);
    let axis = cross.iter().position(|c| !c.is_zero())?;
    let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
    let mut base = [Q::zero(), Q::zero(), Q::zero()];
    base[u] = (da * &nb[v] - db * &na[v]) / &cross[axis];
    base[v] = (&na[u] * db - &nb[u] * da) / &cross[axis];
    let direction = cross.each_ref().map(|c| c / &cross[axis]);
    Some((axis, base, direction))
}

/// Slice a rational extrusion by a plane containing the sweep direction.
/// Positive-length footprint intervals become exact parallelograms.
pub fn section_parallel_exact_coplanar_polyline_boolean_extrusion(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    normal: &[Q; 3],
    offset: &Q,
    max_exact_work: u64,
) -> Result<ExactBooleanExtrusionSection> {
    use super::super::section_loops::clip::clip_planar_segment;

    validate_point(normal)?;
    validate_point(sweep_mm)?;
    if normal.iter().all(Zero::is_zero)
        || !dot(normal, sweep_mm).is_zero()
        || offset.numer().bits().max(offset.denom().bits()) > 8192
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Expected a bounded section plane parallel to the sweep",
        ));
    }
    let (footprint, mut remaining) = prepare_boolean_extrusion_queries(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        sweep_mm,
        max_exact_work,
    )?;
    let mut cells_mm = Vec::new();
    if !footprint.edges.is_empty() {
        spend(&mut remaining, 80)?;
        let origin = &first_outer_mm[0];
        let (axis, base, direction) = planar_support_intersection_line(
            &footprint.normal,
            &dot(&footprint.normal, origin),
            normal,
            offset,
        )
        .ok_or_else(|| refuse("Section plane and extrusion base have parallel supports"))?;
        spend(&mut remaining, 8 * footprint.edges.len() as u64)?;
        let coordinates = footprint.edges.iter().flatten().map(|point| &point[axis]);
        let lo = coordinates.clone().min().expect("nonempty footprint");
        let hi = coordinates.max().expect("nonempty footprint");
        let [start, end] = [lo, hi].map(|t| std::array::from_fn(|i| &base[i] + t * &direction[i]));
        let intervals = clip_planar_segment(
            footprint.edges.iter().map(|[a, b]| (a, b)),
            footprint.axes,
            &start,
            &end,
            &mut remaining,
            |point, remaining| {
                Ok(
                    point_in_face(&footprint.edges, point, footprint.axes, remaining)?
                        != FaceLocation::Outside,
                )
            },
        )?;
        let positive = super::super::determinant(&direction, sweep_mm, normal).is_positive();
        for [lo, hi] in intervals {
            spend(&mut remaining, 24)?;
            if lo == hi {
                continue;
            }
            let [a, b] =
                [lo, hi].map(|t| std::array::from_fn(|i| &start[i] + &t * (&end[i] - &start[i])));
            let up_a = std::array::from_fn(|i| &a[i] + &sweep_mm[i]);
            let up_b = std::array::from_fn(|i| &b[i] + &sweep_mm[i]);
            let mut cell = vec![a, b, up_b, up_a];
            if !positive {
                cell.reverse();
            }
            cells_mm.push(cell);
        }
    }
    Ok(ExactBooleanExtrusionSection {
        cells_mm,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactBooleanExtrusionVolumeSplit {
    /// Material volumes in the two half spaces, ordered by `normal · point`.
    pub below_mm3: Q,
    pub above_mm3: Q,
    pub total_mm3: Q,
    pub exact_work: u64,
}

/// Integrate the exact swept volume below and above an arbitrary plane.
/// The plane itself contributes zero volume.
pub fn split_volume_of_exact_coplanar_polyline_boolean_extrusion(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    normal: &[Q; 3],
    offset: &Q,
    max_exact_work: u64,
) -> Result<ExactBooleanExtrusionVolumeSplit> {
    super::super::validate_work(max_exact_work)?;
    validate_point(sweep_mm)?;
    validate_point(normal)?;
    if sweep_mm.iter().all(Zero::is_zero)
        || normal.iter().all(Zero::is_zero)
        || offset.numer().bits().max(offset.denom().bits()) > 8192
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Expected a nonzero sweep and a bounded nonzero plane",
        ));
    }
    let (report, _) = planar_profile_boolean_cells(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    spend(&mut remaining, 8)?;
    let height = dot(normal, sweep_mm);
    let nonempty = !report.cells_mm.is_empty();
    let mut total = Q::zero();
    let mut below = Q::zero();
    for cell in report.cells_mm {
        let mut polygon = Vec::new();
        for point in cell {
            spend(&mut remaining, 16)?;
            let signed = offset - dot(normal, &point);
            let parameter = if height.is_zero() {
                signed
            } else {
                signed / &height
            };
            polygon.push((point, parameter));
        }
        let full = integrate_swept_cell(&polygon, sweep_mm, |_| Q::one(), &mut remaining)?;
        total += &full;
        if height.is_zero() {
            let kept = clip_section_cell_parameter(polygon, Q::zero(), true, &mut remaining)?;
            below += integrate_swept_cell(&kept, sweep_mm, |_| Q::one(), &mut remaining)?;
        } else {
            // clamp(t,0,1) = max(t,0) - max(t-1,0). This is
            // valid also when the section coincides with either cap.
            spend(&mut remaining, 4 * polygon.len() as u64)?;
            let positive =
                clip_section_cell_parameter(polygon.clone(), Q::zero(), true, &mut remaining)?;
            let saturated = clip_section_cell_parameter(polygon, Q::one(), true, &mut remaining)?;
            let portion = integrate_swept_cell(&positive, sweep_mm, Q::clone, &mut remaining)?
                - integrate_swept_cell(
                    &saturated,
                    sweep_mm,
                    |value| value - Q::one(),
                    &mut remaining,
                )?;
            below += if height.is_positive() {
                portion
            } else {
                full - portion
            };
        }
    }
    if nonempty && total.is_zero() {
        return Err(refuse("Extrusion vector lies in the profile plane"));
    }
    spend(&mut remaining, 12)?;
    let six = Q::from_integer(6.into());
    Ok(ExactBooleanExtrusionVolumeSplit {
        above_mm3: (&total - &below) / &six,
        below_mm3: below / &six,
        total_mm3: total / six,
        exact_work: max_exact_work - remaining,
    })
}

// Triangle area times sweep height, scaled by six after integrating an
// affine fraction equal to its mean at the three vertices.
fn integrate_swept_cell(
    polygon: &[([Q; 3], Q)],
    sweep: &[Q; 3],
    fraction: impl Fn(&Q) -> Q,
    remaining: &mut u64,
) -> Result<Q> {
    let mut six_volume = Q::zero();
    if let Some((origin, parameter)) = polygon.first() {
        for pair in polygon[1..].windows(2) {
            spend(remaining, 32)?;
            let a = std::array::from_fn(|i| &pair[0].0[i] - &origin[i]);
            let b = std::array::from_fn(|i| &pair[1].0[i] - &origin[i]);
            six_volume += super::super::determinant(&a, &b, sweep).abs()
                * (fraction(parameter) + fraction(&pair[0].1) + fraction(&pair[1].1));
        }
    }
    Ok(six_volume)
}
