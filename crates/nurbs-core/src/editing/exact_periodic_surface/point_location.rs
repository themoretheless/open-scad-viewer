use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicPathLocation {
    Outside,
    Inside,
    Boundary,
}

#[derive(Clone, Debug)]
pub struct PeriodicPathLocationReport {
    pub location: Option<PeriodicPathLocation>,
    pub work_used: u64,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Classify a native UV point against a closed shortest-step polygon lift.
/// Use even-odd fill in the lift and accept any periodic copy of the query.
/// Boundary takes precedence over interior when copies overlap.
pub fn classify_exact_periodic_surface_path_point(
    source: &Surface,
    native: &[[f64; 2]],
    query: [f64; 2],
    max_work: u64,
) -> Result<PeriodicPathLocationReport> {
    let batch = classify_exact_periodic_surface_path_points(source, native, &[query], max_work)?;
    Ok(PeriodicPathLocationReport {
        location: batch.locations.and_then(|mut locations| locations.pop()),
        work_used: batch.work_used,
        refusal: batch.refusal,
    })
}

#[derive(Clone, Debug)]
pub struct PeriodicPathLocationBatchReport {
    pub locations: Option<Vec<PeriodicPathLocation>>,
    pub work_used: u64,
    pub refused_query: Option<usize>,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Classify up to 4096 native UV points against one exact lifted polygon.
/// A failure withholds the entire result and identifies the query when
/// the failure occurs after the contour has been prepared.
pub fn classify_exact_periodic_surface_path_points(
    source: &Surface,
    native: &[[f64; 2]],
    queries: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathLocationBatchReport> {
    use PeriodicPathAreaRefusal as Failure;

    crate::check(
        native.len() >= 4 && native.first() == native.last(),
        "Periodic point classification needs a closed polygon",
    )?;
    crate::check(
        queries.len() <= 4096,
        "Periodic classification supports at most 4096 queries",
    )?;
    let lift = lift_exact_periodic_surface_path(source, native, max_work)?;
    let refused = |reason, work_used, refused_query| PeriodicPathLocationBatchReport {
        locations: None,
        refused_query,
        work_used,
        refusal: Some(reason),
    };
    let Some(points) = lift.parameters else {
        let reason = lift
            .refusal
            .unwrap_or(PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput));
        return Ok(refused(Failure::Lift(reason), lift.work_used, None));
    };
    if points.first() != points.last() {
        return Ok(refused(Failure::NonzeroWinding, lift.work_used, None));
    }
    let mut work = Work {
        used: lift.work_used,
        limit: max_work,
    };
    let mut domains = [None; 2];
    for (i, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let reference = row(source, axis, 0);
        let [lo, hi] = reference.domain();
        for query in queries {
            crate::check(
                lo <= query[i] && (query[i] < hi || !reference.periodic && query[i] == hi),
                "Query must lie inside the native domain (half-open on periodic axes)",
            )?;
        }
        if reference.periodic {
            domains[i] = Some([lo, hi]);
        }
    }
    let polygon = match prepare_lifted_polygon(&points, domains, &mut work) {
        Ok(polygon) => polygon,
        Err(reason) => return Ok(refused(Failure::Arithmetic(reason), work.used, None)),
    };
    let mut locations = Vec::with_capacity(queries.len());
    for (index, &query) in queries.iter().enumerate() {
        match classify_lifted_polygon(&polygon, query, &mut work) {
            Ok(location) => locations.push(location),
            Err(reason) => return Ok(refused(Failure::Arithmetic(reason), work.used, Some(index))),
        }
    }
    Ok(PeriodicPathLocationBatchReport {
        locations: Some(locations),
        work_used: work.used,
        refused_query: None,
        refusal: None,
    })
}

pub(super) struct LiftedPolygon {
    pub(super) points: Vec<[BigRational; 2]>,
    pub(super) periods: [Option<BigRational>; 2],
    bounds: [[BigRational; 2]; 2],
}

pub(super) fn prepare_lifted_polygon(
    points: &[[f64; 2]],
    domains: [Option<[f64; 2]>; 2],
    work: &mut Work,
) -> std::result::Result<LiftedPolygon, ExactRefusal> {
    let points = points
        .iter()
        .map(|&[x, y]| Ok([work.lift(x)?, work.lift(y)?]))
        .collect::<std::result::Result<Vec<_>, ExactRefusal>>()?;
    let mut periods = [None, None];
    let mut bounds = std::array::from_fn(|_| [BigRational::default(), BigRational::default()]);
    for (i, domain) in domains.into_iter().enumerate() {
        if let Some([lo, hi]) = domain {
            let lo = work.lift(lo)?;
            let hi = work.lift(hi)?;
            periods[i] = Some(work.op(&hi, &lo, |a, b| a - b)?);
        }
        let min = points
            .iter()
            .map(|p| &p[i])
            .min()
            .ok_or(ExactRefusal::InvalidOutput)?;
        let max = points
            .iter()
            .map(|p| &p[i])
            .max()
            .ok_or(ExactRefusal::InvalidOutput)?;
        bounds[i] = [min.clone(), max.clone()];
    }
    Ok(LiftedPolygon {
        points,
        periods,
        bounds,
    })
}

pub(super) fn classify_lifted_polygon(
    polygon: &LiftedPolygon,
    query: [f64; 2],
    work: &mut Work,
) -> std::result::Result<PeriodicPathLocation, ExactRefusal> {
    Ok(classify_lifted_polygon_with_shift(polygon, query, work)?.0)
}

pub(super) fn classify_lifted_polygon_with_shift(
    polygon: &LiftedPolygon,
    query: [f64; 2],
    work: &mut Work,
) -> std::result::Result<(PeriodicPathLocation, [i64; 2]), ExactRefusal> {
    use PeriodicPathLocation as Location;
    use num_traits::ToPrimitive;

    let query = [work.lift(query[0])?, work.lift(query[1])?];
    let mut ranges = [(0, 0); 2];
    for (i, [min, max]) in polygon.bounds.iter().enumerate() {
        if let Some(period) = &polygon.periods[i] {
            let lo = work.op(min, &query[i], |a, b| a - b)?;
            let hi = work.op(max, &query[i], |a, b| a - b)?;
            ranges[i] = (
                work.op(&lo, period, |a, b| (a / b).ceil())?
                    .to_integer()
                    .to_i64()
                    .ok_or(ExactRefusal::ResourceLimit)?,
                work.op(&hi, period, |a, b| (a / b).floor())?
                    .to_integer()
                    .to_i64()
                    .ok_or(ExactRefusal::ResourceLimit)?,
            );
        } else if &query[i] < min || &query[i] > max {
            return Ok((Location::Outside, [0; 2]));
        }
    }
    let mut location = (Location::Outside, [0; 2]);
    for u in ranges[0].0..=ranges[0].1 {
        for v in ranges[1].0..=ranges[1].1 {
            let shift = |i: usize, turns: i64, work: &mut Work| {
                let Some(period) = &polygon.periods[i] else {
                    return Ok(query[i].clone());
                };
                let delta = work.op(period, &BigRational::from_integer(turns.into()), |a, b| {
                    a * b
                })?;
                work.op(&query[i], &delta, |a, b| a + b)
            };
            let p = [shift(0, u, work)?, shift(1, v, work)?];
            match classify_polygon_copy(&polygon.points, &p, work)? {
                Location::Boundary => return Ok((Location::Boundary, [u, v])),
                Location::Inside => location = (Location::Inside, [u, v]),
                Location::Outside => {}
            }
        }
    }
    Ok(location)
}

fn classify_polygon_copy(
    points: &[[BigRational; 2]],
    p: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<PeriodicPathLocation, ExactRefusal> {
    use PeriodicPathLocation as Location;
    use num_traits::{Signed, Zero};

    let mut inside = false;
    for edge in points.windows(2) {
        let a = &edge[0];
        let b = &edge[1];
        let dx = work.op(&b[0], &a[0], |b, a| b - a)?;
        let dy = work.op(&b[1], &a[1], |b, a| b - a)?;
        let x = work.op(&p[0], &a[0], |p, a| p - a)?;
        let y = work.op(&p[1], &a[1], |p, a| p - a)?;
        let left = work.op(&dx, &y, |a, b| a * b)?;
        let right = work.op(&dy, &x, |a, b| a * b)?;
        let cross = work.op(&left, &right, |a, b| a - b)?;
        if cross.is_zero()
            && (0..2).all(|i| {
                let lo = (&a[i]).min(&b[i]);
                let hi = (&a[i]).max(&b[i]);
                lo <= &p[i] && &p[i] <= hi
            })
        {
            return Ok(Location::Boundary);
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && cross.is_positive() == dy.is_positive() {
            inside = !inside;
        }
    }
    Ok(if inside {
        Location::Inside
    } else {
        Location::Outside
    })
}

#[derive(Clone, Debug)]
pub struct PeriodicRegionLocationReport {
    pub locations: Option<Vec<PeriodicPathLocation>>,
    pub work_used: u64,
    pub refused_loop: Option<usize>,
    pub refused_query: Option<usize>,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Classify native UV queries against a family of closed periodic polygons.
/// Toggle membership for each projected contour that contains the point,
/// so nested contours define holes regardless of orientation. A point on
/// any contour is on the boundary. One budget covers all loops and queries.
pub fn classify_exact_periodic_surface_region_points(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    queries: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicRegionLocationReport> {
    use PeriodicPathLocation as Location;

    crate::check(
        (1..=256).contains(&contours.len()),
        "Periodic classification needs 1..=256 contours",
    )?;
    crate::check(
        queries.len() <= 4096,
        "Periodic classification supports at most 4096 queries",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic region work must be in 1..=1000000",
    )?;
    let mut locations = vec![Location::Outside; queries.len()];
    let mut work_used = 0;
    for (index, contour) in contours.iter().enumerate() {
        let remaining = max_work - work_used;
        if remaining == 0 {
            return Ok(PeriodicRegionLocationReport {
                locations: None,
                work_used,
                refused_loop: Some(index),
                refused_query: None,
                refusal: Some(PeriodicPathAreaRefusal::Arithmetic(
                    ExactRefusal::ResourceLimit,
                )),
            });
        }
        let report =
            classify_exact_periodic_surface_path_points(source, contour, queries, remaining)?;
        work_used += report.work_used;
        let Some(classified) = report.locations else {
            return Ok(PeriodicRegionLocationReport {
                locations: None,
                work_used,
                refused_loop: Some(index),
                refused_query: report.refused_query,
                refusal: report.refusal,
            });
        };
        for (location, next) in locations.iter_mut().zip(classified) {
            *location = match (*location, next) {
                (Location::Boundary, _) | (_, Location::Boundary) => Location::Boundary,
                (Location::Inside, Location::Inside) => Location::Outside,
                (Location::Inside, Location::Outside) | (Location::Outside, Location::Inside) => {
                    Location::Inside
                }
                (Location::Outside, Location::Outside) => Location::Outside,
            };
        }
    }
    Ok(PeriodicRegionLocationReport {
        locations: Some(locations),
        work_used,
        refused_loop: None,
        refused_query: None,
        refusal: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicPathContact {
    /// Edge indices in the original sample order.
    pub edges: [usize; 2],
    /// Translation of the second edge in periods of U and V.
    pub turns: [i64; 2],
}

#[derive(Clone, Debug)]
pub struct PeriodicPathSimplicityReport {
    /// True if all cyclic edge pairs pass the exact contact check.
    pub simple: Option<bool>,
    pub contact: Option<PeriodicPathContact>,
    pub work_used: u64,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Check whether a closed shortest-step polygon is simple on the periodic
/// chart. Detect crossings, touches and overlaps with its translated copies.
/// Adjacent edges in the original lift may share their single common vertex.
pub fn certify_exact_periodic_surface_path_simplicity(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathSimplicityReport> {
    use PeriodicPathAreaRefusal as Failure;

    crate::check(
        native.len() >= 4 && native.first() == native.last(),
        "Periodic simplicity needs a closed polygon",
    )?;
    let lift = lift_exact_periodic_surface_path(source, native, max_work)?;
    let refused = |reason, work_used| PeriodicPathSimplicityReport {
        simple: None,
        contact: None,
        work_used,
        refusal: Some(reason),
    };
    let Some(points) = lift.parameters else {
        let reason = lift
            .refusal
            .unwrap_or(PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput));
        return Ok(refused(Failure::Lift(reason), lift.work_used));
    };
    if points.first() != points.last() {
        return Ok(refused(Failure::NonzeroWinding, lift.work_used));
    }
    let domains = [Axis::U, Axis::V].map(|axis| {
        let axis = row(source, axis, 0);
        axis.periodic.then(|| axis.domain())
    });
    let mut work = Work {
        used: lift.work_used,
        limit: max_work,
    };
    let outcome = prepare_lifted_polygon(&points, domains, &mut work)
        .and_then(|polygon| find_cyclic_polygon_contact(&polygon, &mut work));
    Ok(match outcome {
        Ok(contact) => PeriodicPathSimplicityReport {
            simple: Some(contact.is_none()),
            contact,
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => refused(Failure::Arithmetic(reason), work.used),
    })
}

pub(super) fn find_cyclic_polygon_contact(
    polygon: &LiftedPolygon,
    work: &mut Work,
) -> std::result::Result<Option<PeriodicPathContact>, ExactRefusal> {
    use num_traits::ToPrimitive;
    let p = &polygon.points;
    let count = p.len() - 1;
    for (i, edge) in p.windows(2).enumerate() {
        work.charge(1)?;
        if edge[0] == edge[1] {
            return Ok(Some(PeriodicPathContact {
                edges: [i, i],
                turns: [0, 0],
            }));
        }
    }
    let mut limit = [0; 2];
    for (i, period) in polygon.periods.iter().enumerate() {
        if let Some(period) = period {
            let [lo, hi] = &polygon.bounds[i];
            let width = work.op(hi, lo, |a, b| a - b)?;
            limit[i] = work
                .op(&width, period, |a, b| (a / b).floor())?
                .to_integer()
                .to_i64()
                .ok_or(ExactRefusal::ResourceLimit)?;
        }
    }
    for u in 0..=limit[0] {
        let first_v = if u == 0 { 0 } else { -limit[1] };
        for v in first_v..=limit[1] {
            let turns = [u, v];
            let mut shift = [BigRational::default(), BigRational::default()];
            for axis in 0..2 {
                if let Some(period) = &polygon.periods[axis] {
                    shift[axis] = work.op(
                        period,
                        &BigRational::from_integer(turns[axis].into()),
                        |a, b| a * b,
                    )?;
                }
            }
            for i in 0..count {
                let first_j = if turns == [0, 0] { i + 1 } else { 0 };
                for j in first_j..count {
                    let a = &p[i];
                    let b = &p[i + 1];
                    let c = translate_polygon_vertex(&p[j], &shift, work)?;
                    let d = translate_polygon_vertex(&p[j + 1], &shift, work)?;
                    let hit = if turns == [0, 0] && j == i + 1 {
                        on_polygon_segment(a, &c, &d, work)? || on_polygon_segment(&d, a, b, work)?
                    } else if turns == [0, 0] && i == 0 && j + 1 == count {
                        on_polygon_segment(b, &c, &d, work)? || on_polygon_segment(&c, a, b, work)?
                    } else {
                        polygon_edges_contact(a, b, &c, &d, work)?
                    };
                    if hit {
                        return Ok(Some(PeriodicPathContact {
                            edges: [i, j],
                            turns,
                        }));
                    }
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn translate_polygon_vertex(
    p: &[BigRational; 2],
    shift: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<[BigRational; 2], ExactRefusal> {
    Ok([
        work.op(&p[0], &shift[0], |a, b| a + b)?,
        work.op(&p[1], &shift[1], |a, b| a + b)?,
    ])
}

fn polygon_orientation(
    a: &[BigRational; 2],
    b: &[BigRational; 2],
    p: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<std::cmp::Ordering, ExactRefusal> {
    let dx = work.op(&b[0], &a[0], |a, b| a - b)?;
    let dy = work.op(&b[1], &a[1], |a, b| a - b)?;
    let x = work.op(&p[0], &a[0], |a, b| a - b)?;
    let y = work.op(&p[1], &a[1], |a, b| a - b)?;
    let left = work.op(&dx, &y, |a, b| a * b)?;
    let right = work.op(&dy, &x, |a, b| a * b)?;
    Ok(left.cmp(&right))
}

fn in_polygon_edge_bounds(
    p: &[BigRational; 2],
    a: &[BigRational; 2],
    b: &[BigRational; 2],
) -> bool {
    (0..2).all(|i| (&a[i]).min(&b[i]) <= &p[i] && &p[i] <= (&a[i]).max(&b[i]))
}

fn on_polygon_segment(
    p: &[BigRational; 2],
    a: &[BigRational; 2],
    b: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<bool, ExactRefusal> {
    Ok(in_polygon_edge_bounds(p, a, b) && polygon_orientation(a, b, p, work)?.is_eq())
}

fn polygon_edges_contact(
    a: &[BigRational; 2],
    b: &[BigRational; 2],
    c: &[BigRational; 2],
    d: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<bool, ExactRefusal> {
    if (0..2)
        .any(|i| (&a[i]).max(&b[i]) < (&c[i]).min(&d[i]) || (&c[i]).max(&d[i]) < (&a[i]).min(&b[i]))
    {
        return Ok(false);
    }
    let abc = polygon_orientation(a, b, c, work)?;
    let abd = polygon_orientation(a, b, d, work)?;
    let cda = polygon_orientation(c, d, a, work)?;
    let cdb = polygon_orientation(c, d, b, work)?;
    Ok((abc.is_eq() && in_polygon_edge_bounds(c, a, b))
        || (abd.is_eq() && in_polygon_edge_bounds(d, a, b))
        || (cda.is_eq() && in_polygon_edge_bounds(a, c, d))
        || (cdb.is_eq() && in_polygon_edge_bounds(b, c, d))
        || ([abc, abd, cda, cdb].iter().all(|o| !o.is_eq()) && abc != abd && cda != cdb))
}

#[derive(Clone, Debug)]
pub struct PeriodicPathPairReport {
    /// Boundary disjointness, including across all relevant period translates.
    pub disjoint: Option<bool>,
    pub contact: Option<PeriodicPathContact>,
    pub work_used: u64,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Check two closed shortest-step polygon lifts for boundary contact.
/// Disjoint boundaries can still enclose nested regions. A contact reports
/// one edge from each input and the period translation of the second.
pub fn check_exact_periodic_surface_path_contact(
    source: &Surface,
    first: &[[f64; 2]],
    second: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathPairReport> {
    use PeriodicPathAreaRefusal as Failure;

    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic contact work must be in 1..=1000000",
    )?;
    let refused = |reason, work_used| PeriodicPathPairReport {
        disjoint: None,
        contact: None,
        work_used,
        refusal: Some(reason),
    };
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let [a, b] = match prepare_periodic_polygon_pair(source, first, second, &mut work)? {
        Ok(pair) => pair,
        Err(reason) => return Ok(refused(reason, work.used)),
    };
    Ok(match find_periodic_path_pair_contact(&a, &b, &mut work) {
        Ok(contact) => PeriodicPathPairReport {
            disjoint: Some(contact.is_none()),
            contact,
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => refused(Failure::Arithmetic(reason), work.used),
    })
}

pub(super) fn prepare_periodic_polygon_pair(
    source: &Surface,
    first: &[[f64; 2]],
    second: &[[f64; 2]],
    work: &mut Work,
) -> Result<std::result::Result<[LiftedPolygon; 2], PeriodicPathAreaRefusal>> {
    use PeriodicPathAreaRefusal as Failure;
    crate::check(
        [first, second]
            .iter()
            .all(|path| path.len() >= 4 && path.first() == path.last()),
        "Periodic contact needs two closed polygons",
    )?;

    let mut lift = |path: &[[f64; 2]]| -> Result<std::result::Result<Vec<[f64; 2]>, Failure>> {
        if work.used == work.limit {
            return Ok(Err(Failure::Arithmetic(ExactRefusal::ResourceLimit)));
        }
        let report = lift_exact_periodic_surface_path(source, path, work.limit - work.used)?;
        work.used += report.work_used;
        let Some(points) = report.parameters else {
            return Ok(Err(Failure::Lift(report.refusal.unwrap_or(
                PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput),
            ))));
        };
        if points.first() != points.last() {
            return Ok(Err(Failure::NonzeroWinding));
        }
        Ok(Ok(points))
    };
    let first = match lift(first)? {
        Ok(points) => points,
        Err(reason) => return Ok(Err(reason)),
    };
    let second = match lift(second)? {
        Ok(points) => points,
        Err(reason) => return Ok(Err(reason)),
    };
    let domains = [Axis::U, Axis::V].map(|axis| {
        let axis = row(source, axis, 0);
        axis.periodic.then(|| axis.domain())
    });
    let mut prepare = || -> std::result::Result<_, ExactRefusal> {
        let a = prepare_lifted_polygon(&first, domains, work)?;
        let mut b = prepare_lifted_polygon(&second, [None; 2], work)?;
        b.periods.clone_from(&a.periods);
        Ok([a, b])
    };
    Ok(prepare().map_err(Failure::Arithmetic))
}

pub(super) fn find_periodic_path_pair_contact(
    a: &LiftedPolygon,
    b: &LiftedPolygon,
    work: &mut Work,
) -> std::result::Result<Option<PeriodicPathContact>, ExactRefusal> {
    use num_traits::ToPrimitive;

    let mut turns = [[0_i64; 2]; 2];
    for (axis, limits) in turns.iter_mut().enumerate() {
        let [a_lo, a_hi] = &a.bounds[axis];
        let [b_lo, b_hi] = &b.bounds[axis];
        if let Some(period) = &a.periods[axis] {
            let start = work.op(a_lo, b_hi, |a, b| a - b)?;
            let end = work.op(a_hi, b_lo, |a, b| a - b)?;
            limits[0] = work
                .op(&start, period, |a, b| (a / b).ceil())?
                .to_integer()
                .to_i64()
                .ok_or(ExactRefusal::ResourceLimit)?;
            limits[1] = work
                .op(&end, period, |a, b| (a / b).floor())?
                .to_integer()
                .to_i64()
                .ok_or(ExactRefusal::ResourceLimit)?;
            if limits[0] > limits[1] {
                return Ok(None);
            }
        } else if a_hi < b_lo || b_hi < a_lo {
            return Ok(None);
        }
    }
    for u in turns[0][0]..=turns[0][1] {
        for v in turns[1][0]..=turns[1][1] {
            let offset = [u, v];
            let mut shift = [BigRational::default(), BigRational::default()];
            for axis in 0..2 {
                if let Some(period) = &a.periods[axis] {
                    let turns = BigRational::from_integer(offset[axis].into());
                    shift[axis] = work.op(period, &turns, |a, b| a * b)?;
                }
            }
            let translated = b
                .points
                .iter()
                .map(|p| translate_polygon_vertex(p, &shift, work))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            for (i, edge) in a.points.windows(2).enumerate() {
                for (j, other) in translated.windows(2).enumerate() {
                    work.charge(1)?;
                    if polygon_edges_contact(&edge[0], &edge[1], &other[0], &other[1], work)? {
                        return Ok(Some(PeriodicPathContact {
                            edges: [i, j],
                            turns: offset,
                        }));
                    }
                }
            }
        }
    }
    Ok(None)
}
