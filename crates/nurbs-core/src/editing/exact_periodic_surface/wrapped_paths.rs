use super::*;

#[derive(Clone, Debug)]
pub struct PeriodicPointReport {
    /// The actual parameters passed to the surface evaluator.
    pub native_uv: Option<[f64; 2]>,
    pub point: Option<[f64; 3]>,
    pub work_used: u64,
    pub refusal: Option<ExactRefusal>,
}

/// Evaluate a point using exact modulo reduction on each periodic axis.
/// The upper seam maps to the lower endpoint. Nonperiodic coordinates
/// must lie inside their domain. Refuse an unstorable reduced coordinate
/// instead of rounding it across a knot or seam.
pub fn evaluate_exact_wrapped_surface_point(
    source: &Surface,
    uv: [f64; 2],
    max_work: u64,
) -> Result<PeriodicPointReport> {
    source.validate()?;
    crate::check(
        uv.iter().all(|t| t.is_finite()),
        "Surface parameters must be finite",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact parameter wrapping work must be in 1..=1000000",
    )?;
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut native_uv = uv;
    for (i, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let reference = row(source, axis, 0);
        let [lo, hi] = reference.domain();
        if !reference.periodic {
            crate::check(
                lo <= uv[i] && uv[i] <= hi,
                "Parameter is outside the nonperiodic axis",
            )?;
            continue;
        }
        let wrapped = if crate::analysis::curve_partition_agreement::verify_periodic_source_closure(
            &reference,
        )? {
            wrap_parameter_exact(uv[i], [lo, hi], &mut work)
        } else {
            Err(ExactRefusal::InvalidOutput)
        };
        match wrapped {
            Ok(value) => native_uv[i] = value,
            Err(reason) => {
                return Ok(PeriodicPointReport {
                    native_uv: None,
                    point: None,
                    work_used: work.used,
                    refusal: Some(reason),
                });
            }
        }
    }
    let point = source.evaluate_validated(native_uv[0], native_uv[1])?.point;
    Ok(PeriodicPointReport {
        native_uv: Some(native_uv),
        point: Some(point),
        work_used: work.used,
        refusal: None,
    })
}

fn wrap_parameter_exact(
    parameter: f64,
    [lo, hi]: [f64; 2],
    work: &mut Work,
) -> std::result::Result<f64, ExactRefusal> {
    if lo <= parameter && parameter < hi {
        return Ok(parameter);
    }
    let value = work.lift(parameter)?;
    let start = work.lift(lo)?;
    let end = work.lift(hi)?;
    let period = work.op(&end, &start, |end, start| end - start)?;
    let offset = work.op(&value, &start, |value, start| value - start)?;
    let turns = work.op(&offset, &period, |offset, period| (offset / period).floor())?;
    let shift = work.op(&turns, &period, |turns, period| turns * period)?;
    let reduced = work.op(&value, &shift, |value, shift| value - shift)?;
    Ok(work.float(&reduced)?)
}

#[derive(Clone, Debug)]
pub struct PeriodicPointBatchReport {
    /// Native parameters and evaluated points in input order.
    pub samples: Option<Vec<([f64; 2], [f64; 3])>>,
    pub work_used: u64,
    /// Index of the first point whose exact reduction failed.
    pub refused_sample: Option<usize>,
    pub refusal: Option<ExactRefusal>,
}

/// Evaluate a batch after exact periodic parameter reduction. Validate
/// the surface and prove its periodic axes once, then reuse one evaluator
/// and one reduction budget. No prefix is returned after a refusal.
pub fn evaluate_exact_wrapped_surface_points(
    source: &Surface,
    parameters: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPointBatchReport> {
    use crate::surface::SurfaceEvaluator;

    crate::check(
        parameters.len() <= 4096,
        "Periodic surface batch supports at most 4096 points",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact parameter wrapping work must be in 1..=1000000",
    )?;
    let mut evaluator = SurfaceEvaluator::new(source)?;
    let mut axes = [([0., 0.], false); 2];
    for (i, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let reference = row(source, axis, 0);
        if reference.periodic
            && !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(
                &reference,
            )?
        {
            return Ok(PeriodicPointBatchReport {
                samples: None,
                work_used: 0,
                refused_sample: None,
                refusal: Some(ExactRefusal::InvalidOutput),
            });
        }
        axes[i] = (reference.domain(), reference.periodic);
    }
    for uv in parameters {
        for (&value, ([lo, hi], periodic)) in uv.iter().zip(axes) {
            crate::check(value.is_finite(), "Surface parameters must be finite")?;
            crate::check(
                periodic || (lo <= value && value <= hi),
                "Parameter is outside the nonperiodic axis",
            )?;
        }
    }

    let mut samples = Vec::with_capacity(parameters.len());
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    for (index, &uv) in parameters.iter().enumerate() {
        let mut reduce = || -> std::result::Result<[f64; 2], ExactRefusal> {
            work.charge(1)?;
            let mut native = uv;
            for (value, (domain, periodic)) in native.iter_mut().zip(axes) {
                if periodic {
                    *value = wrap_parameter_exact(*value, domain, &mut work)?;
                }
            }
            Ok(native)
        };
        let native = match reduce() {
            Ok(native) => native,
            Err(reason) => {
                return Ok(PeriodicPointBatchReport {
                    samples: None,
                    work_used: work.used,
                    refused_sample: Some(index),
                    refusal: Some(reason),
                });
            }
        };
        samples.push((native, evaluator.evaluate(native[0], native[1])?.point));
    }
    Ok(PeriodicPointBatchReport {
        samples: Some(samples),
        work_used: work.used,
        refused_sample: None,
        refusal: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicLiftRefusal {
    Arithmetic(ExactRefusal),
    AmbiguousHalfTurn,
}

#[derive(Clone, Debug)]
pub struct PeriodicLiftReport {
    pub parameters: Option<Vec<[f64; 2]>>,
    pub work_used: u64,
    /// Zero-based sample and axis indices, when a sample could not be lifted.
    pub refused_coordinate: Option<[usize; 2]>,
    pub refusal: Option<PeriodicLiftRefusal>,
}

/// Lift a sampled path from native UV by choosing the shortest signed
/// step independently on each periodic axis. This convention requires
/// sampling densely enough for the intended step to be shorter than half
/// the period. An exact half-turn or an unstorable lift is refused.
pub fn lift_exact_periodic_surface_path(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicLiftReport> {
    source.validate()?;
    crate::check(
        native.len() <= 4096,
        "Periodic path supports at most 4096 samples",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic path work must be in 1..=1000000",
    )?;
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let refused = |coordinate, reason, work_used| PeriodicLiftReport {
        parameters: None,
        work_used,
        refused_coordinate: coordinate,
        refusal: Some(reason),
    };
    let mut output = native.to_vec();
    for (axis_index, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let reference = row(source, axis, 0);
        let [lo, hi] = reference.domain();
        for uv in native {
            let t = uv[axis_index];
            crate::check(
                t.is_finite() && lo <= t && (t < hi || !reference.periodic && t == hi),
                "Path parameters must lie inside the native domain (half-open on periodic axes)",
            )?;
        }
        if !reference.periodic {
            continue;
        }
        if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)?
        {
            return Ok(refused(
                None,
                PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput),
                work.used,
            ));
        }
        if let Err((index, reason)) =
            lift_periodic_axis(native, &mut output, axis_index, [lo, hi], &mut work)
        {
            return Ok(refused(Some([index, axis_index]), reason, work.used));
        }
    }
    Ok(PeriodicLiftReport {
        parameters: Some(output),
        work_used: work.used,
        refused_coordinate: None,
        refusal: None,
    })
}

impl From<crate::core::bounded_rational::Error> for PeriodicLiftRefusal {
    fn from(error: crate::core::bounded_rational::Error) -> Self {
        Self::Arithmetic(error.into())
    }
}

fn lift_periodic_axis(
    native: &[[f64; 2]],
    out: &mut [[f64; 2]],
    axis: usize,
    [lo, hi]: [f64; 2],
    work: &mut Work,
) -> std::result::Result<(), (usize, PeriodicLiftRefusal)> {
    use num_traits::Zero;

    let mut index = 0;
    let mut lift = || -> std::result::Result<(), PeriodicLiftRefusal> {
        let Some(first) = native.first() else {
            return Ok(());
        };
        let lo = work.lift(lo)?;
        let hi = work.lift(hi)?;
        let period = work.op(&hi, &lo, |hi, lo| hi - lo)?;
        let half = work.op(&period, &BigRational::from_integer(2.into()), |a, b| a / b)?;
        let mut previous = work.lift(first[axis])?;
        let mut shift = BigRational::zero();
        for (i, uv) in native.iter().enumerate().skip(1) {
            index = i;
            let value = work.lift(uv[axis])?;
            let change = shortest_step_turn(&value, &previous, &half, work)?;
            if change != 0 {
                shift = work.op(
                    &shift,
                    &period,
                    |a, b| {
                        if change > 0 { a + b } else { a - b }
                    },
                )?;
            }
            let lifted = work.op(&value, &shift, |value, shift| value + shift)?;
            out[i][axis] = work.float(&lifted)?;
            previous = value;
        }
        Ok(())
    };
    lift().map_err(|reason| (index, reason))
}

fn shortest_step_turn(
    value: &BigRational,
    previous: &BigRational,
    half: &BigRational,
    work: &mut Work,
) -> std::result::Result<i32, PeriodicLiftRefusal> {
    use num_traits::Signed;
    use std::cmp::Ordering;
    let step = work.op(value, previous, |a, b| a - b)?;
    match step.abs().cmp(half) {
        Ordering::Equal => Err(PeriodicLiftRefusal::AmbiguousHalfTurn),
        Ordering::Greater => Ok(if step.is_positive() { -1 } else { 1 }),
        Ordering::Less => Ok(0),
    }
}

#[derive(Clone, Debug)]
pub struct PeriodicPathWindingReport {
    /// Signed winding along U and V. Nonperiodic axes always contribute zero.
    pub winding: Option<[i32; 2]>,
    pub work_used: u64,
    pub refused_coordinate: Option<[usize; 2]>,
    pub refusal: Option<PeriodicLiftRefusal>,
}

/// Count exact signed turns in a closed sequence of native UV samples.
/// Successive samples follow the shortest-step convention on each axis.
/// The first and last native samples must coincide; half-turns are ambiguous.
pub fn exact_periodic_surface_path_winding(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathWindingReport> {
    source.validate()?;
    crate::check(
        (2..=4096).contains(&native.len()) && native.first() == native.last(),
        "Periodic winding needs a closed path of 2..=4096 samples",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic winding work must be in 1..=1000000",
    )?;
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut winding = [0; 2];
    let refused = |coordinate, reason, work_used| PeriodicPathWindingReport {
        winding: None,
        work_used,
        refused_coordinate: coordinate,
        refusal: Some(reason),
    };
    for (i, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let reference = row(source, axis, 0);
        let [lo, hi] = reference.domain();
        crate::check(
            native.iter().all(|uv| {
                let t = uv[i];
                lo <= t && (t < hi || !reference.periodic && t == hi)
            }),
            "Path parameters must lie inside the native domain (half-open on periodic axes)",
        )?;
        if !reference.periodic {
            continue;
        }
        if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)?
        {
            return Ok(refused(
                None,
                PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput),
                work.used,
            ));
        }
        let mut index = 0;
        let mut count = || -> std::result::Result<i32, PeriodicLiftRefusal> {
            let lo = work.lift(lo)?;
            let hi = work.lift(hi)?;
            let half = work.op(&hi, &lo, |a, b| {
                (a - b) / BigRational::from_integer(2.into())
            })?;
            let mut previous = work.lift(native[0][i])?;
            let mut turns = 0;
            for (sample, uv) in native.iter().enumerate().skip(1) {
                index = sample;
                let value = work.lift(uv[i])?;
                turns += shortest_step_turn(&value, &previous, &half, &mut work)?;
                previous = value;
            }
            Ok(turns)
        };
        match count() {
            Ok(turns) => winding[i] = turns,
            Err(reason) => return Ok(refused(Some([index, i]), reason, work.used)),
        }
    }
    Ok(PeriodicPathWindingReport {
        winding: Some(winding),
        work_used: work.used,
        refused_coordinate: None,
        refusal: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicPathAreaRefusal {
    Lift(PeriodicLiftRefusal),
    NonzeroWinding,
    Arithmetic(ExactRefusal),
}

#[derive(Clone, Debug)]
pub struct PeriodicPathAreaReport {
    /// Algebraic area of the lifted UV polygon, in squared parameter units.
    pub signed_area: Option<BigRational>,
    pub work_used: u64,
    pub refused_coordinate: Option<[usize; 2]>,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Compute exact algebraic area for a closed native UV sample sequence
/// whose shortest-step lift is representable and closes in the plane.
/// Self-intersecting polygons contribute signed area with multiplicity.
pub fn exact_periodic_surface_path_signed_area(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathAreaReport> {
    let moments = periodic_path_moments(source, native, max_work, 0)?.0;
    Ok(PeriodicPathAreaReport {
        signed_area: moments.signed_area,
        work_used: moments.work_used,
        refused_coordinate: moments.refused_coordinate,
        refusal: moments.refusal,
    })
}

#[derive(Clone, Debug)]
pub struct PeriodicPathCentroidReport {
    pub signed_area: Option<BigRational>,
    /// Centroid in the lifted UV chart. Undefined when the signed area is zero.
    pub centroid: Option<[BigRational; 2]>,
    pub work_used: u64,
    pub refused_coordinate: Option<[usize; 2]>,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Compute the algebraic area and exact UV centroid of a closed lifted
/// polygon. The centroid is relative to the lift anchored at the first
/// sample, and uses signed weighting for self-intersecting paths.
pub fn exact_periodic_surface_path_centroid(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathCentroidReport> {
    Ok(periodic_path_moments(source, native, max_work, 1)?.0)
}

#[derive(Clone, Debug)]
pub struct PeriodicPathInertiaReport {
    pub geometry: PeriodicPathCentroidReport,
    /// Signed integrals of centered U², U·V and V², in that order.
    /// Undefined when the centroid is undefined.
    pub central_moments: Option<[BigRational; 3]>,
}

/// Compute exact signed second moments of a lifted UV polygon about its
/// centroid. Reversing the contour reverses the sign of every integral.
pub fn exact_periodic_surface_path_inertia(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathInertiaReport> {
    let (geometry, central_moments) = periodic_path_moments(source, native, max_work, 2)?;
    Ok(PeriodicPathInertiaReport {
        geometry,
        central_moments,
    })
}

pub(super) fn periodic_path_moments(
    source: &Surface,
    native: &[[f64; 2]],
    max_work: u64,
    order: usize,
) -> Result<(PeriodicPathCentroidReport, Option<[BigRational; 3]>)> {
    use PeriodicPathAreaRefusal as Failure;
    use num_traits::Zero;
    crate::check(
        native.len() >= 4 && native.first() == native.last(),
        "Periodic path area needs a closed polygon with at least three edges",
    )?;
    let lift = lift_exact_periodic_surface_path(source, native, max_work)?;
    let refused = |reason, work_used, refused_coordinate| {
        (
            PeriodicPathCentroidReport {
                signed_area: None,
                centroid: None,
                work_used,
                refused_coordinate,
                refusal: Some(reason),
            },
            None,
        )
    };
    let Some(points) = lift.parameters else {
        let reason = lift
            .refusal
            .unwrap_or(PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput));
        return Ok(refused(
            Failure::Lift(reason),
            lift.work_used,
            lift.refused_coordinate,
        ));
    };
    if points.first() != points.last() {
        return Ok(refused(Failure::NonzeroWinding, lift.work_used, None));
    }
    let mut work = Work {
        used: lift.work_used,
        limit: max_work,
    };
    let mut integrate = || -> std::result::Result<_, ExactRefusal> {
        let mut moment: [BigRational; 2] = std::array::from_fn(|_| BigRational::zero());
        let axes = [(0, 0), (0, 1), (1, 1)];
        let mut second = axes.map(|_| BigRational::zero());
        let mut twice_area = BigRational::from_integer(0.into());
        let [x, y] = points[0];
        let mut previous = [work.lift(x)?, work.lift(y)?];
        for &[x, y] in &points[1..] {
            let current = [work.lift(x)?, work.lift(y)?];
            let forward = work.op(&previous[0], &current[1], |a, b| a * b)?;
            let backward = work.op(&previous[1], &current[0], |a, b| a * b)?;
            let cross = work.op(&forward, &backward, |a, b| a - b)?;
            twice_area = work.op(&twice_area, &cross, |a, b| a + b)?;
            if order >= 1 {
                for axis in 0..2 {
                    let sum = work.op(&previous[axis], &current[axis], |a, b| a + b)?;
                    let term = work.op(&sum, &cross, |a, b| a * b)?;
                    moment[axis] = work.op(&moment[axis], &term, |a, b| a + b)?;
                }
            }
            if order >= 2 {
                for (sum, (i, j)) in second.iter_mut().zip(axes) {
                    let a = work.op(&previous[i], &current[i], |a, b| a + b)?;
                    let b = work.op(&previous[j], &current[j], |a, b| a + b)?;
                    let mixed = work.op(&a, &b, |a, b| a * b)?;
                    let start = work.op(&previous[i], &previous[j], |a, b| a * b)?;
                    let end = work.op(&current[i], &current[j], |a, b| a * b)?;
                    let same = work.op(&start, &end, |a, b| a + b)?;
                    let factor = work.op(&mixed, &same, |a, b| a + b)?;
                    let term = work.op(&cross, &factor, |a, b| a * b)?;
                    *sum = work.op(sum, &term, |a, b| a + b)?;
                }
            }
            previous = current;
        }
        let area = work.op(&twice_area, &BigRational::from_integer(2.into()), |a, b| {
            a / b
        })?;
        let centroid = if order >= 1 && !twice_area.is_zero() {
            let divisor = work.op(&twice_area, &BigRational::from_integer(3.into()), |a, b| {
                a * b
            })?;
            Some([
                work.op(&moment[0], &divisor, |a, b| a / b)?,
                work.op(&moment[1], &divisor, |a, b| a / b)?,
            ])
        } else {
            None
        };
        let central = if let (true, Some(center)) = (order >= 2, &centroid) {
            let divisor = BigRational::from_integer(24.into());
            for (sum, (i, j)) in second.iter_mut().zip(axes) {
                let raw = work.op(sum, &divisor, |a, b| a / b)?;
                let product = work.op(&center[i], &center[j], |a, b| a * b)?;
                let translation = work.op(&area, &product, |a, b| a * b)?;
                *sum = work.op(&raw, &translation, |a, b| a - b)?;
            }
            Some(second)
        } else {
            None
        };
        Ok((area, centroid, central))
    };
    Ok(match integrate() {
        Ok((area, centroid, central)) => (
            PeriodicPathCentroidReport {
                signed_area: Some(area),
                centroid,
                work_used: work.used,
                refused_coordinate: None,
                refusal: None,
            },
            central,
        ),
        Err(reason) => refused(Failure::Arithmetic(reason), work.used, None),
    })
}
