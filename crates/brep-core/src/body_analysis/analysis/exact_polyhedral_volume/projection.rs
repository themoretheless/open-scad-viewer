use super::*;

#[derive(Clone, Debug)]
pub struct ExactPolyhedralProjection {
    /// Minimum and maximum of the unnormalized dot product with the direction.
    pub dot_bounds: [Q; 2],
    /// Points on the material boundary attaining the corresponding extrema.
    pub witnesses_mm: [[Q; 3]; 2],
    pub exact_work: u64,
}

/// Find the exact directional range of a qualified planar solid with full
/// piecewise-linear edges. A linear functional on each retained planar
/// region attains its extrema on the polygonal boundary.
pub fn exact_polyhedral_projection(
    solid: &QualifiedClosedSolid,
    direction: [f64; 3],
    max_exact_work: u64,
) -> Result<ExactPolyhedralProjection> {
    if !direction.iter().all(|value| value.is_finite()) || direction == [0.; 3] {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Projection needs a finite nonzero direction",
        ));
    }
    let ([axis], exact_work) = project_polyhedral_boundary(
        solid,
        [lift(&direction)],
        std::array::from_fn(|_| Q::zero()),
        max_exact_work,
    )?;
    Ok(ExactPolyhedralProjection {
        dot_bounds: axis.bounds,
        witnesses_mm: axis.witnesses_mm,
        exact_work,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolyhedralPlaneRelation {
    Negative,
    TouchesFromNegative,
    Crosses,
    TouchesFromPositive,
    Positive,
}

#[derive(Clone, Debug)]
pub struct ExactPolyhedralPlaneRelation {
    pub relation: PolyhedralPlaneRelation,
    /// Exact extrema of `normal · point - offset`.
    pub residual_bounds: [Q; 2],
    /// Boundary points attaining the two residual bounds.
    pub witnesses_mm: [[Q; 3]; 2],
    /// Exact square of the minimum distance to the plane.
    pub distance_squared_mm2: Q,
    pub exact_work: u64,
}

/// Classify a single qualified polyhedral body against a plane given by
/// `normal · point = offset`. Restricting this operation to one body ensures
/// opposite-side extrema witness a crossing of a connected outer boundary.
pub fn exact_polyhedral_plane_relation(
    solid: &QualifiedClosedSolid,
    normal: [f64; 3],
    offset: f64,
    max_exact_work: u64,
) -> Result<ExactPolyhedralPlaneRelation> {
    validate_work(max_exact_work)?;
    let offset = Q::from_float(offset)
        .ok_or_else(|| Error::new("BREP_INVALID_INPUT", "Section plane offset must be finite"))?;
    if solid.model().bodies.len() != 1 {
        return Err(refuse(
            "Plane relation requires one connected material body",
        ));
    }
    let mut remaining = max_exact_work;
    spend(&mut remaining, 20)?;
    if remaining == 0 {
        return Err(work_exhausted());
    }
    let projection = exact_polyhedral_projection(solid, normal, remaining)?;
    let residual_bounds = projection.dot_bounds.map(|bound| bound - &offset);
    let [lo, hi] = &residual_bounds;
    let (relation, gap) = if hi.is_negative() {
        (PolyhedralPlaneRelation::Negative, Some(hi))
    } else if lo.is_positive() {
        (PolyhedralPlaneRelation::Positive, Some(lo))
    } else if hi.is_zero() {
        (PolyhedralPlaneRelation::TouchesFromNegative, None)
    } else if lo.is_zero() {
        (PolyhedralPlaneRelation::TouchesFromPositive, None)
    } else {
        (PolyhedralPlaneRelation::Crosses, None)
    };
    let distance_squared_mm2 = gap.map_or_else(Q::zero, |value| {
        let norm_squared: Q = lift(&normal).iter().map(|x| x * x).sum();
        value.pow(2) / norm_squared
    });
    Ok(ExactPolyhedralPlaneRelation {
        relation,
        residual_bounds,
        witnesses_mm: projection.witnesses_mm,
        distance_squared_mm2,
        exact_work: max_exact_work - remaining + projection.exact_work,
    })
}

#[derive(Clone, Debug)]
pub struct ExactPolyhedralAxisSeparation {
    /// Positive for disjoint intervals, zero for touching intervals, and
    /// negative for overlapping intervals. Measured in dot-product units.
    pub signed_gap: Q,
    /// Squared distance between the separating support planes when disjoint
    /// or touching along the given axis. This is a lower bound on body distance.
    pub separating_plane_distance_squared_mm2: Option<Q>,
    /// The two support points in input body order.
    pub witnesses_mm: [[Q; 3]; 2],
    pub exact_work: u64,
}

/// Compare the exact projections of two qualified polyhedral bodies.
/// Projection contact or overlap on one axis does not establish 3D contact.
pub fn exact_polyhedral_axis_separation(
    first: &QualifiedClosedSolid,
    second: &QualifiedClosedSolid,
    direction: [f64; 3],
    max_exact_work: u64,
) -> Result<ExactPolyhedralAxisSeparation> {
    validate_work(max_exact_work)?;
    let mut remaining = max_exact_work;
    spend(&mut remaining, 24)?;
    if remaining == 0 {
        return Err(work_exhausted());
    }
    let a = exact_polyhedral_projection(first, direction, remaining)?;
    spend(&mut remaining, a.exact_work)?;
    if remaining == 0 {
        return Err(work_exhausted());
    }
    let b = exact_polyhedral_projection(second, direction, remaining)?;
    spend(&mut remaining, b.exact_work)?;
    let forward = &b.dot_bounds[0] - &a.dot_bounds[1];
    let backward = &a.dot_bounds[0] - &b.dot_bounds[1];
    let (signed_gap, [i, j]) = if forward >= backward {
        (forward, [1, 0])
    } else {
        (backward, [0, 1])
    };
    let separating_plane_distance_squared_mm2 = (!signed_gap.is_negative()).then(|| {
        let norm_squared: Q = lift(&direction).iter().map(|x| x * x).sum();
        signed_gap.pow(2) / norm_squared
    });
    Ok(ExactPolyhedralAxisSeparation {
        signed_gap,
        separating_plane_distance_squared_mm2,
        witnesses_mm: [a.witnesses_mm[i].clone(), b.witnesses_mm[j].clone()],
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug)]
pub struct ExactPolyhedralFrameBounds {
    /// Min/max coordinates along each basis axis in the supplied frame.
    pub bounds: [[Q; 2]; 3],
    /// World-space points attaining each axis's two extrema.
    pub witnesses_mm: [[[Q; 3]; 2]; 3],
    pub exact_work: u64,
}

/// Get the smallest coordinate box in a caller-supplied affine frame.
/// The three world-space basis vectors may be skewed or scaled.
pub fn exact_polyhedral_frame_bounds(
    solid: &QualifiedClosedSolid,
    origin_mm: [f64; 3],
    basis: [[f64; 3]; 3],
    max_exact_work: u64,
) -> Result<ExactPolyhedralFrameBounds> {
    validate_work(max_exact_work)?;
    if !origin_mm
        .iter()
        .chain(basis.iter().flatten())
        .all(|value| value.is_finite())
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Projection frame must be finite",
        ));
    }
    let mut frame_work = max_exact_work;
    spend(&mut frame_work, 64)?;
    let [a, b, c] = basis.map(|axis| lift(&axis));
    let determinant = determinant(&a, &b, &c);
    if determinant.is_zero() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Projection frame must be invertible",
        ));
    }
    let covectors = [(&b, &c), (&c, &a), (&a, &b)].map(|(u, v)| {
        [(1, 2), (2, 0), (0, 1)].map(|(j, k)| (&u[j] * &v[k] - &u[k] * &v[j]) / &determinant)
    });
    let (axes, work) = project_polyhedral_boundary(solid, covectors, lift(&origin_mm), frame_work)?;
    Ok(ExactPolyhedralFrameBounds {
        bounds: axes.each_ref().map(|axis| axis.bounds.clone()),
        witnesses_mm: axes.map(|axis| axis.witnesses_mm),
        exact_work: max_exact_work - frame_work + work,
    })
}

struct ProjectionAxisBounds {
    bounds: [Q; 2],
    witnesses_mm: [[Q; 3]; 2],
}

fn project_polyhedral_boundary<const N: usize>(
    solid: &QualifiedClosedSolid,
    directions: [[Q; 3]; N],
    origin: [Q; 3],
    max_exact_work: u64,
) -> Result<([ProjectionAxisBounds; N], u64)> {
    let mut ranges: [Option<ProjectionAxisBounds>; N] = std::array::from_fn(|_| None);
    let mut remaining = max_exact_work;
    visit_polyhedral_boundary(solid, &mut remaining, |_, _, a, b, _, remaining| {
        for point in [a, b] {
            spend(remaining, 3 + 7 * N as u64)?;
            let local: [Q; 3] = std::array::from_fn(|i| &point[i] - &origin[i]);
            for (direction, range) in directions.iter().zip(&mut ranges) {
                let value: Q = direction.iter().zip(&local).map(|(d, p)| d * p).sum();
                if let Some(range) = range {
                    if value < range.bounds[0] {
                        range.bounds[0] = value;
                        range.witnesses_mm[0] = point.clone();
                    } else if value > range.bounds[1] {
                        range.bounds[1] = value;
                        range.witnesses_mm[1] = point.clone();
                    }
                } else {
                    *range = Some(ProjectionAxisBounds {
                        bounds: [value.clone(), value],
                        witnesses_mm: [point.clone(), point.clone()],
                    });
                }
            }
        }
        Ok(())
    })?;
    if ranges.iter().any(Option::is_none) {
        return Err(refuse("Exact projection requires material boundary edges"));
    }
    Ok((ranges.map(Option::unwrap), max_exact_work - remaining))
}
