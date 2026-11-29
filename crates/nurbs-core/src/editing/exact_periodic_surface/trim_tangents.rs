use super::*;

#[derive(Clone, Debug)]
pub struct PeriodicTrimInputPoint {
    /// Exact world coordinates. Absent for an unmatched query or refusal.
    pub point: Option<[BigRational; 3]>,
    pub work_used: u64,
    pub refusal: Option<ExactRefusal>,
}

/// Exact Cartesian derivatives in increasing original segment parameter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeriodicTrimInputTangents {
    pub before: Option<[BigRational; 3]>,
    pub after: Option<[BigRational; 3]>,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimTangentReport {
    pub tangents: Option<PeriodicTrimInputTangents>,
    pub work_used: u64,
    pub refusal: Option<ExactRefusal>,
}

/// Exact first-order classification in the original contour parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicTrimTangentJoin {
    OneSided,
    Stationary,
    C1,
    G1,
    Reversal,
    Corner,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimTangentJoinReport {
    pub join: Option<PeriodicTrimTangentJoin>,
    pub work_used: u64,
    pub refusal: Option<ExactRefusal>,
}

/// A join in original contour order. Parameter zero denotes an original vertex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicTrimContourJoin {
    pub segment: usize,
    pub parameter: BigRational,
    pub join: PeriodicTrimTangentJoin,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimContourJoinReport {
    pub joins: Option<Vec<PeriodicTrimContourJoin>>,
    pub work_used: u64,
    pub refusal: Option<ExactRefusal>,
}

#[derive(Default)]
struct PeriodicTrimInputSample {
    point: Option<[BigRational; 3]>,
    tangents: PeriodicTrimInputTangents,
}

impl PeriodicTrimInputEdges {
    /// Evaluate an original contour segment at a rational parameter, and
    /// require the exact 3D values of all incident pieces to agree.
    pub fn evaluate_input_point(
        &self,
        contour: usize,
        segment: usize,
        parameter: &BigRational,
        max_work: u64,
    ) -> Result<PeriodicTrimInputPoint> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim point work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let result = self.evaluate_input_sample(contour, segment, parameter, false, &mut work);
        let (point, refusal) = match result {
            Ok(sample) => (sample.point, None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimInputPoint {
            point,
            work_used: work.used,
            refusal,
        })
    }

    /// Evaluate both one-sided tangents, retaining geometric creases at splits.
    /// At an original segment endpoint only the side within that segment is present.
    pub fn evaluate_input_tangents(
        &self,
        contour: usize,
        segment: usize,
        parameter: &BigRational,
        max_work: u64,
    ) -> Result<PeriodicTrimTangentReport> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim tangent work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let result = self.evaluate_input_sample(contour, segment, parameter, true, &mut work);
        let (tangents, refusal) = match result {
            Ok(sample) => (sample.point.map(|_| sample.tangents), None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimTangentReport {
            tangents,
            work_used: work.used,
            refusal,
        })
    }

    /// Classify the exact first-order join at a source segment parameter.
    /// A missing sample or a refusal leaves the classification absent.
    pub fn classify_input_tangent_join(
        &self,
        contour: usize,
        segment: usize,
        parameter: &BigRational,
        max_work: u64,
    ) -> Result<PeriodicTrimTangentJoinReport> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim tangent join work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let result = self
            .evaluate_input_sample(contour, segment, parameter, true, &mut work)
            .and_then(|sample| {
                sample
                    .point
                    .map(|_| classify_trim_tangent_pair(&sample.tangents, &mut work))
                    .transpose()
            });
        let (join, refusal) = match result {
            Ok(join) => (join, None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimTangentJoinReport {
            join,
            work_used: work.used,
            refusal,
        })
    }

    /// Classify the join at an original polygon vertex. Vertex zero joins
    /// the last segment to the first, as the input polygon is closed.
    pub fn classify_input_vertex_join(
        &self,
        contour: usize,
        vertex: usize,
        max_work: u64,
    ) -> Result<PeriodicTrimTangentJoinReport> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim vertex join work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let result = self.classify_input_vertex_with_work(contour, vertex, &mut work);
        let (join, refusal) = match result {
            Ok(join) => (join, None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimTangentJoinReport {
            join,
            work_used: work.used,
            refusal,
        })
    }

    fn classify_input_vertex_with_work(
        &self,
        contour: usize,
        vertex: usize,
        work: &mut Work,
    ) -> std::result::Result<Option<PeriodicTrimTangentJoin>, ExactRefusal> {
        use num_traits::{One, Zero};

        let outgoing =
            self.evaluate_input_sample(contour, vertex, &BigRational::zero(), true, work)?;
        let Some(point) = outgoing.point else {
            return Ok(None);
        };
        let previous = if vertex > 0 {
            vertex - 1
        } else {
            let mut last = 0;
            for edge in self.sources.iter().flatten().flatten() {
                work.charge(1)?;
                if edge.contour == contour {
                    last = last.max(edge.segment);
                }
            }
            last
        };
        let incoming =
            self.evaluate_input_sample(contour, previous, &BigRational::one(), true, work)?;
        let (Some(before), Some(after)) = (incoming.tangents.before, outgoing.tangents.after)
        else {
            return Err(ExactRefusal::InvalidOutput);
        };
        if incoming.point.as_ref() != Some(&point) {
            return Err(ExactRefusal::InvalidOutput);
        }
        classify_trim_tangent_pair(
            &PeriodicTrimInputTangents {
                before: Some(before),
                after: Some(after),
            },
            work,
        )
        .map(Some)
    }

    /// Audit every original vertex and every generated split of one closed contour.
    /// The complete contour must partition its original segment parameters.
    pub fn audit_input_contour_joins(
        &self,
        contour: usize,
        max_work: u64,
    ) -> Result<PeriodicTrimContourJoinReport> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim contour join work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let result = self.audit_input_contour_with_work(contour, &mut work);
        let (joins, refusal) = match result {
            Ok(joins) => (joins, None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimContourJoinReport {
            joins,
            work_used: work.used,
            refusal,
        })
    }

    fn audit_input_contour_with_work(
        &self,
        contour: usize,
        work: &mut Work,
    ) -> std::result::Result<Option<Vec<PeriodicTrimContourJoin>>, ExactRefusal> {
        use num_traits::{One, Zero};

        let Some(patches) = &self.geometry.patches else {
            return Ok(None);
        };
        if patches.len() != self.sources.len() {
            return Err(ExactRefusal::InvalidOutput);
        }
        let mut ordered = std::collections::BTreeMap::new();
        for (patch, sources) in patches.iter().zip(&self.sources) {
            if patch.loops.len() != sources.len() {
                return Err(ExactRefusal::InvalidOutput);
            }
            for (edges, sources) in patch.loops.iter().zip(sources) {
                if edges.len() != sources.len() {
                    return Err(ExactRefusal::InvalidOutput);
                }
                for (edge, source) in edges.iter().zip(sources) {
                    work.charge(1)?;
                    if source.contour != contour {
                        continue;
                    }
                    let [a, b] = &source.parameters;
                    if ordered
                        .insert((source.segment, a.min(b)), (edge, source))
                        .is_some()
                    {
                        return Err(ExactRefusal::InvalidOutput);
                    }
                }
            }
        }
        if ordered.is_empty() {
            return Ok(None);
        }
        let ordered: Vec<_> = ordered.into_values().collect();
        let mut joins = Vec::with_capacity(ordered.len());
        for (i, ((incoming, left), (outgoing, right))) in ordered
            .iter()
            .cycle()
            .skip(ordered.len() - 1)
            .zip(&ordered)
            .enumerate()
        {
            let [a, b] = &left.parameters;
            let [c, d] = &right.parameters;
            let end = a.max(b);
            let start = c.min(d);
            let valid = if i == 0 {
                right.segment == 0 && start.is_zero() && end.is_one()
            } else if left.segment == right.segment {
                end == start
            } else {
                left.segment.checked_add(1) == Some(right.segment)
                    && end.is_one()
                    && start.is_zero()
            };
            if !valid || a == b || c == d {
                return Err(ExactRefusal::InvalidOutput);
            }

            let left_width = work.op(b, a, |x, y| x - y)?;
            let right_width = work.op(d, c, |x, y| x - y)?;
            let end_fraction = if a < b {
                BigRational::one()
            } else {
                BigRational::zero()
            };
            let start_fraction = if c < d {
                BigRational::zero()
            } else {
                BigRational::one()
            };
            let (left_point, before) =
                evaluate_trim_bezier(&incoming.curve, &end_fraction, Some(&left_width), work)?;
            let (right_point, after) =
                evaluate_trim_bezier(&outgoing.curve, &start_fraction, Some(&right_width), work)?;
            if left_point != right_point || before.is_none() || after.is_none() {
                return Err(ExactRefusal::InvalidOutput);
            }
            joins.push(PeriodicTrimContourJoin {
                segment: right.segment,
                parameter: start.clone(),
                join: classify_trim_tangent_pair(
                    &PeriodicTrimInputTangents { before, after },
                    work,
                )?,
            });
        }
        Ok(Some(joins))
    }

    fn evaluate_input_sample(
        &self,
        contour: usize,
        segment: usize,
        parameter: &BigRational,
        with_tangent: bool,
        work: &mut Work,
    ) -> std::result::Result<PeriodicTrimInputSample, ExactRefusal> {
        let Some(patches) = &self.geometry.patches else {
            return Ok(PeriodicTrimInputSample::default());
        };
        if patches.len() != self.sources.len() {
            return Err(ExactRefusal::InvalidOutput);
        }
        let mut sample = PeriodicTrimInputSample::default();
        for (patch, sources) in patches.iter().zip(&self.sources) {
            if patch.loops.len() != sources.len() {
                return Err(ExactRefusal::InvalidOutput);
            }
            for (edges, sources) in patch.loops.iter().zip(sources) {
                if edges.len() != sources.len() {
                    return Err(ExactRefusal::InvalidOutput);
                }
                for (edge, source) in edges.iter().zip(sources) {
                    work.charge(1)?;
                    if source.contour != contour || source.segment != segment {
                        continue;
                    }
                    let [start, end] = &source.parameters;
                    if parameter < start.min(end) || parameter > start.max(end) {
                        continue;
                    }
                    if start == end {
                        return Err(ExactRefusal::InvalidOutput);
                    }
                    let offset = work.op(parameter, start, |a, b| a - b)?;
                    let width = work.op(end, start, |a, b| a - b)?;
                    let fraction = work.op(&offset, &width, |a, b| a / b)?;
                    let (candidate, tangent) = evaluate_trim_bezier(
                        &edge.curve,
                        &fraction,
                        with_tangent.then_some(&width),
                        work,
                    )?;
                    if sample
                        .point
                        .as_ref()
                        .is_some_and(|previous| previous != &candidate)
                    {
                        return Err(ExactRefusal::InvalidOutput);
                    }
                    sample.point = Some(candidate);
                    if let Some(tangent) = tangent {
                        for (include, side) in [
                            (parameter > start.min(end), &mut sample.tangents.before),
                            (parameter < start.max(end), &mut sample.tangents.after),
                        ] {
                            if include {
                                if side.as_ref().is_some_and(|previous| previous != &tangent) {
                                    return Err(ExactRefusal::InvalidOutput);
                                }
                                *side = Some(tangent.clone());
                            }
                        }
                    }
                }
            }
        }
        Ok(sample)
    }
}

fn classify_trim_tangent_pair(
    tangents: &PeriodicTrimInputTangents,
    work: &mut Work,
) -> std::result::Result<PeriodicTrimTangentJoin, ExactRefusal> {
    use PeriodicTrimTangentJoin::*;
    use num_traits::{Signed, Zero};

    let (Some(before), Some(after)) = (&tangents.before, &tangents.after) else {
        return Ok(OneSided);
    };
    let Some(axis) = before.iter().position(|component| !component.is_zero()) else {
        return Ok(Stationary);
    };
    if after.iter().all(Zero::is_zero) {
        return Ok(Stationary);
    }
    if before == after {
        return Ok(C1);
    }
    for (a, b) in before.iter().zip(after) {
        let left = work.op(a, &after[axis], |x, y| x * y)?;
        let right = work.op(b, &before[axis], |x, y| x * y)?;
        if left != right {
            return Ok(Corner);
        }
    }
    if before[axis].is_positive() == after[axis].is_positive() {
        Ok(G1)
    } else {
        Ok(Reversal)
    }
}

type TrimBezierSample = ([BigRational; 3], Option<[BigRational; 3]>);

fn evaluate_trim_bezier(
    curve: &Curve,
    fraction: &BigRational,
    input_width: Option<&BigRational>,
    work: &mut Work,
) -> std::result::Result<TrimBezierSample, ExactRefusal> {
    use num_traits::{One, Zero};

    curve.validate().map_err(|_| ExactRefusal::InvalidOutput)?;
    let count = curve.control_points.len();
    if curve.periodic || count != curve.degree + 1 || curve.control_points[0].len() != 3 {
        return Err(ExactRefusal::InvalidOutput);
    }
    let [start, end] = curve.domain();
    if curve.knots[..count].iter().any(|&t| t != start)
        || curve.knots[count..].iter().any(|&t| t != end)
    {
        return Err(ExactRefusal::InvalidOutput);
    }
    let complement = work.op(&BigRational::one(), fraction, |a, b| a - b)?;
    let mut net = Vec::with_capacity(count);
    for (point, &weight) in curve.control_points.iter().zip(&curve.weights) {
        let weight = work.lift(weight)?;
        let mut pole = [
            BigRational::zero(),
            BigRational::zero(),
            BigRational::zero(),
            BigRational::zero(),
        ];
        for (coordinate, &value) in pole.iter_mut().zip(point) {
            let value = work.lift(value)?;
            *coordinate = work.op(&value, &weight, |a, b| a * b)?;
        }
        pole[3] = weight;
        net.push(pole);
    }
    let mut derivative = None;
    for width in (1..count).rev() {
        if width == 1 && input_width.is_some() {
            let degree = BigRational::from_integer(curve.degree.into());
            let mut values = net[0].clone();
            for (axis, value) in values.iter_mut().enumerate() {
                let delta = work.op(&net[1][axis], &net[0][axis], |a, b| a - b)?;
                *value = work.op(&degree, &delta, |a, b| a * b)?;
            }
            derivative = Some(values);
        }
        for i in 0..width {
            for axis in 0..4 {
                let left = work.op(&net[i][axis], &complement, |a, b| a * b)?;
                let right = work.op(&net[i + 1][axis], fraction, |a, b| a * b)?;
                net[i][axis] = work.op(&left, &right, |a, b| a + b)?;
            }
        }
    }
    let [x, y, z, w] = net.swap_remove(0);
    if w.is_zero() {
        return Err(ExactRefusal::InvalidOutput);
    }
    let point = [
        work.op(&x, &w, |a, b| a / b)?,
        work.op(&y, &w, |a, b| a / b)?,
        work.op(&z, &w, |a, b| a / b)?,
    ];
    let tangent = if let (Some([dx, dy, dz, dw]), Some(width)) = (derivative, input_width) {
        let divisor = work.op(&w, width, |a, b| a * b)?;
        let mut tangent = [dx, dy, dz];
        for (value, point) in tangent.iter_mut().zip(&point) {
            let weight_term = work.op(point, &dw, |a, b| a * b)?;
            let numerator = work.op(value, &weight_term, |a, b| a - b)?;
            *value = work.op(&numerator, &divisor, |a, b| a / b)?;
        }
        Some(tangent)
    } else {
        None
    };
    Ok((point, tangent))
}
