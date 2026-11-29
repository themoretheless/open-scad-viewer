use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactParallelProfileExtrusionOverlap {
    /// Common axial range in units of the first sweep, or none if the
    /// axial ranges are disjoint. This range is independent of the footprints.
    pub common_sweep_range: Option<[Q; 2]>,
    pub volume_mm3: Q,
    pub exact_work: u64,
}

/// Measure the common volume of two planar profile extrusions with
/// parallel supporting planes and collinear sweep vectors. Opposite sweep
/// directions are allowed. Each profile can have disjoint interior holes.
pub fn exact_parallel_planar_profile_extrusion_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    first_sweep_mm: &[Q; 3],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    second_sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<ExactParallelProfileExtrusionOverlap> {
    Ok(prepare_parallel_extrusion_overlap(
        first_outer_mm,
        first_holes_mm,
        first_sweep_mm,
        second_outer_mm,
        second_holes_mm,
        second_sweep_mm,
        max_exact_work,
    )?
    .measurement)
}

struct PreparedParallelExtrusionOverlap {
    measurement: ExactParallelProfileExtrusionOverlap,
    second_outer_mm: Vec<[Q; 3]>,
    second_holes_mm: Vec<Vec<[Q; 3]>>,
}

fn prepare_parallel_extrusion_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    first_sweep_mm: &[Q; 3],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    second_sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<PreparedParallelExtrusionOverlap> {
    super::super::validate_work(max_exact_work)?;
    validate_point(first_sweep_mm)?;
    validate_point(second_sweep_mm)?;
    let Some(axis) = first_sweep_mm.iter().position(|coord| !coord.is_zero()) else {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Extrusion requires a nonzero sweep",
        ));
    };
    let ratio = &second_sweep_mm[axis] / &first_sweep_mm[axis];
    if ratio.is_zero() || (0..3).any(|i| second_sweep_mm[i] != &ratio * &first_sweep_mm[i]) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Extrusion sweeps must be nonzero and collinear",
        ));
    }
    let support = exact_planar_spatial_polyline_area(first_outer_mm, max_exact_work)?;
    let mut remaining = max_exact_work - support.exact_work;
    spend(&mut remaining, 24)?;
    let origin = second_outer_mm.first().ok_or_else(|| {
        Error::new(
            "BREP_INVALID_INPUT",
            "Second extrusion requires a closed profile",
        )
    })?;
    validate_point(origin)?;
    let normal = &support.area_vector_mm2;
    let height = dot(normal, first_sweep_mm);
    if height.is_zero() {
        return Err(refuse("Extrusion sweep lies in the first profile plane"));
    }
    let delta = std::array::from_fn(|i| &origin[i] - &first_outer_mm[0][i]);
    let from = dot(normal, &delta) / height;
    let to = &from + ratio;
    let translation: [Q; 3] = std::array::from_fn(|i| &from * &first_sweep_mm[i]);
    let mut translate = |ring: &[[Q; 3]]| -> Result<Vec<[Q; 3]>> {
        ring.iter()
            .map(|point| {
                spend(&mut remaining, 12)?;
                validate_point(point)?;
                Ok(std::array::from_fn(|i| &point[i] - &translation[i]))
            })
            .collect()
    };
    let second_outer = translate(second_outer_mm)?;
    let second_holes = second_holes_mm
        .iter()
        .map(|ring| translate(ring))
        .collect::<Result<Vec<_>>>()?;
    let hole_slices: Vec<_> = second_holes.iter().map(Vec::as_slice).collect();
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let overlap = exact_coplanar_planar_polyline_region_overlap_area(
        first_outer_mm,
        first_holes_mm,
        &second_outer,
        &hole_slices,
        remaining,
    )?;
    remaining -= overlap.exact_work;
    spend(&mut remaining, 16)?;
    let lo = from.clone().min(to.clone()).max(Q::zero());
    let hi = from.max(to).min(Q::one());
    let common_sweep_range = (lo <= hi).then_some([lo, hi]);
    let volume_mm3 = common_sweep_range
        .as_ref()
        .map_or_else(Q::zero, |[lo, hi]| {
            dot(&overlap.area_vector_mm2, first_sweep_mm).abs() * (hi - lo)
        });
    Ok(PreparedParallelExtrusionOverlap {
        measurement: ExactParallelProfileExtrusionOverlap {
            common_sweep_range,
            volume_mm3,
            exact_work: max_exact_work - remaining,
        },
        second_outer_mm: second_outer,
        second_holes_mm: second_holes,
    })
}

/// Construct the positive-volume intersection of two collinear profile
/// extrusions as an exact outward triangle shell. Zero-volume contact
/// gives an empty mesh; pinched volumetric boundaries are rejected.
pub fn mesh_exact_parallel_planar_profile_extrusion_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    first_sweep_mm: &[Q; 3],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    second_sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanExtrusion> {
    let prepared = prepare_parallel_extrusion_overlap(
        first_outer_mm,
        first_holes_mm,
        first_sweep_mm,
        second_outer_mm,
        second_holes_mm,
        second_sweep_mm,
        max_exact_work,
    )?;
    let measurement = prepared.measurement;
    if measurement.volume_mm3.is_zero() {
        return Ok(ExactCoplanarPolylineBooleanExtrusion {
            vertices_mm: Vec::new(),
            triangles: Vec::new(),
            volume_mm3: Q::zero(),
            exact_work: measurement.exact_work,
        });
    }
    let Some([lo, hi]) = measurement.common_sweep_range else {
        return Err(refuse(
            "Positive intersection volume requires an axial interval",
        ));
    };
    let mut remaining = max_exact_work - measurement.exact_work;
    spend(&mut remaining, 24)?;
    let shift: [Q; 3] = first_sweep_mm.each_ref().map(|coordinate| coordinate * &lo);
    let sweep = first_sweep_mm
        .each_ref()
        .map(|coordinate| coordinate * (&hi - &lo));
    let holes: Vec<_> = prepared.second_holes_mm.iter().map(Vec::as_slice).collect();
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let mut mesh = extrude_exact_coplanar_planar_polyline_region_boolean(
        first_outer_mm,
        first_holes_mm,
        &prepared.second_outer_mm,
        &holes,
        CoplanarPolylineBoolean::Intersection,
        &sweep,
        remaining,
    )?;
    remaining -= mesh.exact_work;
    if mesh.volume_mm3 != measurement.volume_mm3 {
        return Err(refuse(
            "Intersection shell does not match the exact overlap volume",
        ));
    }
    for vertex in &mut mesh.vertices_mm {
        spend(&mut remaining, 8)?;
        for (coordinate, delta) in vertex.iter_mut().zip(&shift) {
            *coordinate += delta;
        }
    }
    mesh.exact_work = max_exact_work - remaining;
    Ok(mesh)
}

pub struct ExactParallelProfileExtrusionOverlapBrep {
    /// Absent for intersections with zero volume.
    pub solid: Option<QualifiedClosedSolid>,
    pub volume_mm3: Q,
    pub exact_work: u64,
}

/// Author and qualify a compact B-rep of the positive-volume intersection
/// of two collinear planar profile extrusions. Result vertices must be
/// exactly representable in the B-rep coordinate format.
pub fn brep_exact_parallel_planar_profile_extrusion_overlap(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    first_sweep_mm: &[Q; 3],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    second_sweep_mm: &[Q; 3],
    tolerance_mm: f64,
    policy: crate::closed_solid::AdmissionPolicy,
    max_exact_work: u64,
) -> Result<ExactParallelProfileExtrusionOverlapBrep> {
    if !tolerance_mm.is_finite() || tolerance_mm <= 0.0 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "B-rep tolerance must be finite and positive",
        ));
    }
    let prepared = prepare_parallel_extrusion_overlap(
        first_outer_mm,
        first_holes_mm,
        first_sweep_mm,
        second_outer_mm,
        second_holes_mm,
        second_sweep_mm,
        max_exact_work,
    )?;
    let measurement = prepared.measurement;
    if measurement.volume_mm3.is_zero() {
        return Ok(ExactParallelProfileExtrusionOverlapBrep {
            solid: None,
            volume_mm3: Q::zero(),
            exact_work: measurement.exact_work,
        });
    }
    let Some([lo, hi]) = measurement.common_sweep_range else {
        return Err(refuse(
            "Positive intersection volume requires an axial interval",
        ));
    };
    let mut remaining = max_exact_work - measurement.exact_work;
    spend(&mut remaining, 24)?;
    let shift: [Q; 3] = first_sweep_mm.each_ref().map(|coordinate| coordinate * &lo);
    let sweep = first_sweep_mm
        .each_ref()
        .map(|coordinate| coordinate * (&hi - &lo));
    let mut translate = |ring: &[[Q; 3]]| {
        ring.iter()
            .map(|point| {
                spend(&mut remaining, 8)?;
                Ok(std::array::from_fn(|i| &point[i] + &shift[i]))
            })
            .collect::<Result<Vec<_>>>()
    };
    let outer_a = translate(first_outer_mm)?;
    let outer_b = translate(&prepared.second_outer_mm)?;
    let holes_a = first_holes_mm
        .iter()
        .map(|ring| translate(ring))
        .collect::<Result<Vec<_>>>()?;
    let holes_b = prepared
        .second_holes_mm
        .iter()
        .map(|ring| translate(ring))
        .collect::<Result<Vec<_>>>()?;
    let holes_a: Vec<_> = holes_a.iter().map(Vec::as_slice).collect();
    let holes_b: Vec<_> = holes_b.iter().map(Vec::as_slice).collect();
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let result = extrude_exact_coplanar_polyline_boolean_brep(
        &outer_a,
        &holes_a,
        &outer_b,
        &holes_b,
        CoplanarPolylineBoolean::Intersection,
        &sweep,
        tolerance_mm,
        policy,
        remaining,
    )?;
    remaining -= result.exact_work;
    if result.volume_mm3 != measurement.volume_mm3 {
        return Err(refuse(
            "Intersection B-rep does not match the exact overlap volume",
        ));
    }
    Ok(ExactParallelProfileExtrusionOverlapBrep {
        solid: Some(result.solid),
        volume_mm3: result.volume_mm3,
        exact_work: max_exact_work - remaining,
    })
}
