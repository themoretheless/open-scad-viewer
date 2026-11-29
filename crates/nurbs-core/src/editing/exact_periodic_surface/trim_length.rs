use super::*;

/// Certified length enclosure for a complete source contour. An absent
/// enclosure means the contour was unavailable or its minimum cell budget
/// could not be met.
#[derive(Clone, Debug)]
pub struct PeriodicTrimContourLength {
    pub length: Option<crate::analysis::curve_measure::LengthReport>,
    pub minimum_cells: usize,
}

impl PeriodicTrimInputEdges {
    /// Enclose the world-space arc length of every piece of a source contour.
    /// One cell budget covers the entire contour, including all seam pieces.
    pub fn measure_input_contour_length(
        &self,
        contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimContourLength> {
        let mut curves = Vec::new();
        for patch in self.geometry.patches.iter().flatten() {
            crate::check(
                patch.patch.trim.contours.len() == patch.loops.len(),
                "Periodic trim length contour and loop counts differ",
            )?;
            for (&source, path) in patch.patch.trim.contours.iter().zip(&patch.loops) {
                if source == contour {
                    curves.extend(path.iter().map(|edge| (&edge.curve, None)));
                }
            }
        }
        measure_periodic_trim_curves(curves, tolerance, max_cells)
    }

    /// Enclose a single original segment, summing every generated piece once.
    /// The source bindings must cover the entire segment without gaps or overlaps.
    pub fn measure_input_segment_length(
        &self,
        contour: usize,
        segment: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimContourLength> {
        measure_periodic_trim_curves(
            self.input_segment_pieces(contour, segment)?
                .into_iter()
                .map(|(curve, _)| (curve, None))
                .collect(),
            tolerance,
            max_cells,
        )
    }

    /// Enclose the length between two normalized input segment parameters.
    /// Either direction is accepted. A cut must map to an exact binary64 edge clock.
    pub fn measure_input_segment_range_length(
        &self,
        contour: usize,
        segment: usize,
        range: [f64; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimContourLength> {
        use num_traits::ToPrimitive;
        let [a, b] = range;
        crate::check(
            range.iter().all(|t| (0. ..=1.).contains(t)) && a != b,
            "Periodic trim length range needs distinct parameters in [0,1]",
        )?;
        let low = BigRational::from_float(a.min(b)).unwrap();
        let high = BigRational::from_float(a.max(b)).unwrap();
        let mut curves = Vec::new();
        for (curve, source) in self.input_segment_pieces(contour, segment)? {
            let [from, to] = &source.parameters;
            let lo = (&low).max(from.min(to));
            let hi = (&high).min(from.max(to));
            if lo >= hi {
                continue;
            }
            let clocks = map_trim_input_interval(curve, source, [lo, hi])?;
            let store = |clock: &BigRational| {
                clock
                    .to_f64()
                    .filter(|stored| BigRational::from_float(*stored).as_ref() == Some(clock))
                    .ok_or_else(|| {
                        crate::input("Periodic trim length cut is not exactly representable")
                    })
            };
            let x = store(&clocks[0])?;
            let y = store(&clocks[1])?;
            curves.push((curve, Some([x.min(y), x.max(y)])));
        }
        measure_periodic_trim_curves(curves, tolerance, max_cells)
    }

    /// Enclose the length of a rational input range using outward and inward
    /// edge intervals. The shared cell budget includes both integrations.
    pub fn measure_rational_input_segment_range_length(
        &self,
        contour: usize,
        segment: usize,
        range: [&BigRational; 2],
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimContourLength> {
        use num_traits::{One, Zero};

        let [a, b] = range;
        let (low, high) = (a.min(b), a.max(b));
        crate::check(
            low >= &BigRational::zero() && high <= &BigRational::one() && low < high,
            "Periodic trim length range needs distinct parameters in [0,1]",
        )?;
        crate::check(
            range
                .iter()
                .all(|t| t.numer().bits() <= 4096 && t.denom().bits() <= 4096),
            "Periodic trim length parameter exceeds the rational size limit",
        )?;
        let mut jobs = Vec::new();
        for (curve, source) in self.input_segment_pieces(contour, segment)? {
            let [from, to] = &source.parameters;
            let lo = low.max(from.min(to));
            let hi = high.min(from.max(to));
            if lo >= hi {
                continue;
            }
            let [x, y] = map_trim_input_interval(curve, source, [lo, hi])?;
            let [a, b] = trim_clock_bracket((&x).min(&y))?;
            let [c, d] = trim_clock_bracket((&x).max(&y))?;
            if a == b && c == d {
                jobs.push((curve, Some([a, d]), LengthBoundSide::Both));
            } else {
                jobs.push((curve, Some([a, d]), LengthBoundSide::Upper));
                if b < c {
                    jobs.push((curve, Some([b, c]), LengthBoundSide::Lower));
                }
            }
        }
        measure_periodic_trim_length_jobs(jobs, tolerance, max_cells)
    }

    fn input_segment_pieces(
        &self,
        contour: usize,
        segment: usize,
    ) -> Result<Vec<TrimInputPiece<'_>>> {
        let mut pieces = self.input_contour_pieces(contour)?;
        pieces.retain(|(_, source)| source.segment == segment);
        verify_trim_segment_partition(&mut pieces)?;
        Ok(pieces)
    }

    pub(super) fn input_contour_pieces(&self, contour: usize) -> Result<Vec<TrimInputPiece<'_>>> {
        let mut pieces = Vec::new();
        if let Some(patches) = &self.geometry.patches {
            crate::check(
                patches.len() == self.sources.len(),
                "Periodic trim segment patch count differs",
            )?;
            for (patch, sources) in patches.iter().zip(&self.sources) {
                crate::check(
                    patch.loops.len() == sources.len(),
                    "Periodic trim segment loop count differs",
                )?;
                for (edges, sources) in patch.loops.iter().zip(sources) {
                    crate::check(
                        edges.len() == sources.len(),
                        "Periodic trim segment edge count differs",
                    )?;
                    pieces.extend(
                        edges
                            .iter()
                            .zip(sources)
                            .filter(|(_, source)| source.contour == contour)
                            .map(|(edge, source)| (&edge.curve, source)),
                    );
                }
            }
        }
        Ok(pieces)
    }
}

pub(super) type TrimInputPiece<'a> = (&'a Curve, &'a PeriodicTrimInputEdgeSource);

pub(super) fn verify_trim_segment_partition(pieces: &mut [TrimInputPiece<'_>]) -> Result<()> {
    use num_traits::{One, Zero};

    pieces.sort_by(|(_, a), (_, b)| {
        let [a0, a1] = &a.parameters;
        let [b0, b1] = &b.parameters;
        a0.min(a1).cmp(b0.min(b1))
    });
    let zero = BigRational::zero();
    let mut next = &zero;
    for (_, source) in pieces.iter() {
        let [a, b] = &source.parameters;
        let lo = a.min(b);
        let hi = a.max(b);
        crate::check(
            lo == next && lo < hi,
            "Periodic trim segment bindings do not partition the segment",
        )?;
        next = hi;
    }
    crate::check(
        pieces.is_empty() || next.is_one(),
        "Periodic trim segment bindings end before the segment",
    )
}

pub(super) fn map_trim_input_interval(
    curve: &Curve,
    source: &PeriodicTrimInputEdgeSource,
    range: [&BigRational; 2],
) -> Result<[BigRational; 2]> {
    curve.validate()?;
    let [start, end] = curve.domain().map(BigRational::from_float);
    let (Some(start), Some(end)) = (start, end) else {
        return Err(crate::input("Invalid periodic trim edge clock"));
    };
    let [from, to] = &source.parameters;
    let scale = (end - &start) / (to - from);
    Ok(range.map(|parameter| &start + (parameter - from) * &scale))
}

pub(super) fn trim_clock_bracket(clock: &BigRational) -> Result<[f64; 2]> {
    use num_traits::ToPrimitive;
    let invalid = || crate::input("Cannot enclose periodic trim edge clock");
    let rounded = clock.to_f64().ok_or_else(invalid)?;
    let stored = BigRational::from_float(rounded).ok_or_else(invalid)?;
    let bracket = match stored.cmp(clock) {
        std::cmp::Ordering::Less => [rounded, rounded.next_up()],
        std::cmp::Ordering::Equal => [rounded; 2],
        std::cmp::Ordering::Greater => [rounded.next_down(), rounded],
    };
    let [lo, hi] = bracket.map(BigRational::from_float);
    if lo.as_ref().is_some_and(|v| v <= clock) && hi.as_ref().is_some_and(|v| v >= clock) {
        Ok(bracket)
    } else {
        Err(invalid())
    }
}

#[derive(Clone, Copy)]
enum LengthBoundSide {
    Both,
    Lower,
    Upper,
}

pub(super) fn measure_periodic_trim_curves(
    curves: Vec<(&Curve, Option<[f64; 2]>)>,
    tolerance: f64,
    max_cells: usize,
) -> Result<PeriodicTrimContourLength> {
    measure_periodic_trim_length_jobs(
        curves
            .into_iter()
            .map(|(curve, interval)| (curve, interval, LengthBoundSide::Both))
            .collect(),
        tolerance,
        max_cells,
    )
}

fn measure_periodic_trim_length_jobs(
    curves: Vec<(&Curve, Option<[f64; 2]>, LengthBoundSide)>,
    tolerance: f64,
    max_cells: usize,
) -> Result<PeriodicTrimContourLength> {
    use crate::{
        analysis::curve_measure::{LengthReport, StopReason, length_on_interval},
        distance_bounds::Interval,
    };

    crate::check(
        tolerance.is_finite() && tolerance > 0. && (1..=100_000).contains(&max_cells),
        "Periodic trim length needs positive finite tolerance and 1..100000 cells",
    )?;
    let mut spans = Vec::with_capacity(curves.len());
    for (curve, interval, _) in &curves {
        curve.validate()?;
        let [lo, hi] = interval.unwrap_or_else(|| curve.domain());
        spans.push(
            curve.knots[curve.degree..=curve.control_points.len()]
                .windows(2)
                .filter(|knots| lo.max(knots[0]) < hi.min(knots[1]))
                .count(),
        );
    }
    let minimum_cells = spans.iter().sum();
    if curves.is_empty() || minimum_cells > max_cells {
        return Ok(PeriodicTrimContourLength {
            length: None,
            minimum_cells,
        });
    }

    let piece_tolerance = (tolerance / curves.len() as f64).max(f64::from_bits(1));
    let mut remaining_minimum = minimum_cells;
    let mut cells = 0;
    let mut lo = 0.0_f64;
    let mut hi = 0.0_f64;
    let mut stop = StopReason::PrecisionLimit;
    for ((curve, interval, side), minimum) in curves.into_iter().zip(spans) {
        remaining_minimum -= minimum;
        let report = length_on_interval(
            curve,
            interval.unwrap_or_else(|| curve.domain()),
            piece_tolerance,
            max_cells - cells - remaining_minimum,
        )?;
        if report.stop_reason == StopReason::WorkLimit {
            stop = StopReason::WorkLimit;
        }
        cells += report.cells;
        if !matches!(side, LengthBoundSide::Upper) {
            lo = (lo + report.bounds[0]).next_down().max(0.);
        }
        if !matches!(side, LengthBoundSide::Lower) {
            hi = (hi + report.bounds[1]).next_up();
        }
    }
    Interval::new(lo, hi)?;
    let value = lo + (hi - lo) * 0.5;
    let error_upper = (value - lo).max(hi - value).next_up();
    let within_tolerance = error_upper <= tolerance;
    Ok(PeriodicTrimContourLength {
        length: Some(LengthReport {
            value,
            bounds: [lo, hi],
            error_upper,
            within_tolerance,
            cells,
            stop_reason: if within_tolerance {
                StopReason::Tolerance
            } else {
                stop
            },
        }),
        minimum_cells,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicTrimLengthLocationStatus {
    Tolerance,
    WorkLimit,
    PrecisionLimit,
    LengthUncertainty,
    Outside,
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimLengthLocation {
    /// Guaranteed to contain a parameter with the requested prefix length.
    pub parameter_bounds: Option<[f64; 2]>,
    pub cells: usize,
    pub status: PeriodicTrimLengthLocationStatus,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimLengthLocations {
    pub stations: Vec<PeriodicTrimLengthLocation>,
    pub table_cells: usize,
    pub cells: usize,
}

impl PeriodicTrimInputEdges {
    /// Invert certified 3D prefix length in increasing original segment order.
    /// Ambiguous comparisons never discard a possible parameter.
    pub fn locate_input_segment_at_length(
        &self,
        contour: usize,
        segment: usize,
        distance: f64,
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocation> {
        use PeriodicTrimLengthLocationStatus as Status;
        use num_traits::Zero;

        validate_trim_length_inversion(distance, parameter_tolerance)?;
        let result = |parameter_bounds, cells, status| PeriodicTrimLengthLocation {
            parameter_bounds,
            cells,
            status,
        };
        let total =
            self.measure_input_segment_length(contour, segment, length_tolerance, max_cells)?;
        let Some(length) = total.length else {
            let status = if total.minimum_cells == 0 {
                Status::Unavailable
            } else {
                Status::WorkLimit
            };
            return Ok(result(None, 0, status));
        };
        let cells = length.cells;
        if distance == 0. {
            return Ok(result(Some([0., 0.]), cells, Status::Tolerance));
        }
        if distance > length.bounds[1] {
            return Ok(result(None, cells, Status::Outside));
        }
        if distance > length.bounds[0] {
            return Ok(result(None, cells, Status::LengthUncertainty));
        }

        let zero = BigRational::zero();
        refine_trim_length_location(
            [0., 1.],
            [distance; 2],
            parameter_tolerance,
            cells,
            max_cells,
            |candidate, remaining| {
                let parameter = BigRational::from_float(candidate).unwrap();
                let prefix = self.measure_rational_input_segment_range_length(
                    contour,
                    segment,
                    [&zero, &parameter],
                    length_tolerance,
                    remaining,
                )?;
                Ok(prefix.length.map(|length| (length.bounds, length.cells)))
            },
        )
    }

    /// Invert certified length measured from vertex zero of a closed contour.
    /// Returned parameters use segment index plus local parameter.
    pub fn locate_input_contour_at_length(
        &self,
        contour: usize,
        distance: f64,
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocation> {
        validate_trim_length_inversion(distance, parameter_tolerance)?;
        let table =
            self.measure_input_contour_prefix_lengths(contour, length_tolerance, max_cells)?;
        self.locate_contour_length_with_table(
            contour,
            distance,
            length_tolerance,
            parameter_tolerance,
            &table,
            table.cells,
            max_cells,
        )
    }

    /// Locate multiple contour stations in input order under one cell budget.
    /// A station's cell count excludes the shared table and earlier stations.
    pub fn locate_input_contour_at_lengths(
        &self,
        contour: usize,
        distances: &[f64],
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocations> {
        crate::check(
            !distances.is_empty() && distances.len() <= 4096,
            "Periodic trim station batch needs 1..4096 distances",
        )?;
        for &distance in distances {
            validate_trim_length_inversion(distance, parameter_tolerance)?;
        }
        let table =
            self.measure_input_contour_prefix_lengths(contour, length_tolerance, max_cells)?;
        let mut cells = table.cells;
        let mut stations: Vec<PeriodicTrimLengthLocation> = Vec::with_capacity(distances.len());
        let mut earlier = std::collections::BTreeMap::<u64, usize>::new();
        for &distance in distances {
            let mut station: PeriodicTrimLengthLocation;
            if let Some(&index) = earlier.get(&distance.to_bits()) {
                station = PeriodicTrimLengthLocation {
                    cells: 0,
                    ..stations[index].clone()
                };
            } else {
                station = self.locate_contour_length_with_table(
                    contour,
                    distance,
                    length_tolerance,
                    parameter_tolerance,
                    &table,
                    cells,
                    max_cells,
                )?;
                let used = station.cells - cells;
                cells = station.cells;
                station.cells = used;
                earlier.insert(distance.to_bits(), stations.len());
            }
            stations.push(station);
        }
        Ok(PeriodicTrimLengthLocations {
            stations,
            table_cells: table.cells,
            cells,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn locate_contour_length_with_table(
        &self,
        contour: usize,
        distance: f64,
        length_tolerance: f64,
        parameter_tolerance: f64,
        table: &PeriodicTrimContourLengthTable,
        cells: usize,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocation> {
        use PeriodicTrimLengthLocationStatus as Status;

        let result = |parameter_bounds, status| PeriodicTrimLengthLocation {
            parameter_bounds,
            cells,
            status,
        };
        let Some(prefixes) = &table.vertex_prefix_bounds else {
            let status = if table.minimum_cells == 0 {
                Status::Unavailable
            } else {
                Status::WorkLimit
            };
            return Ok(result(None, status));
        };
        let [total_low, total_high] = prefixes[prefixes.len() - 1];
        if distance == 0. {
            return Ok(result(Some([0., 0.]), Status::Tolerance));
        }
        if distance > total_high {
            return Ok(result(None, Status::Outside));
        }
        if distance > total_low {
            return Ok(result(None, Status::LengthUncertainty));
        }
        self.refine_contour_length_target(
            contour,
            prefixes,
            [distance; 2],
            length_tolerance,
            parameter_tolerance,
            cells,
            max_cells,
        )
    }

    /// Divide a closed contour into equal fractions of its total 3D length.
    /// Includes the start and the closing endpoint. All stations share the cell budget.
    pub fn divide_input_contour_by_length(
        &self,
        contour: usize,
        divisions: usize,
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocations> {
        use crate::distance_bounds::Interval;
        use PeriodicTrimLengthLocationStatus as Status;

        crate::check(
            (1..=4096).contains(&divisions),
            "Periodic trim length divisions must be in 1..4096",
        )?;
        validate_trim_length_inversion(0., parameter_tolerance)?;
        let table =
            self.measure_input_contour_prefix_lengths(contour, length_tolerance, max_cells)?;
        let Some(prefixes) = table.vertex_prefix_bounds else {
            let status = if table.minimum_cells == 0 {
                Status::Unavailable
            } else {
                Status::WorkLimit
            };
            return Ok(PeriodicTrimLengthLocations {
                stations: vec![
                    PeriodicTrimLengthLocation {
                        parameter_bounds: None,
                        cells: 0,
                        status,
                    };
                    divisions + 1
                ],
                table_cells: table.cells,
                cells: table.cells,
            });
        };
        let end = (prefixes.len() - 1) as f64;
        let [lo, hi] = prefixes[prefixes.len() - 1];
        let total = Interval::new(lo, hi)?;
        let endpoint = |t| PeriodicTrimLengthLocation {
            parameter_bounds: Some([t, t]),
            cells: 0,
            status: Status::Tolerance,
        };
        let mut cells = table.cells;
        let mut stations = Vec::with_capacity(divisions + 1);
        stations.push(endpoint(0.));
        for station in 1..divisions {
            let fraction = BigRational::new(station.into(), divisions.into());
            let [lo, hi] = trim_clock_bracket(&fraction)?;
            let target = total.mul(Interval::new(lo, hi)?)?;
            let mut result = self.refine_contour_length_target(
                contour,
                &prefixes,
                [target.lo.max(0.), target.hi],
                length_tolerance,
                parameter_tolerance,
                cells,
                max_cells,
            )?;
            let used = result.cells - cells;
            cells = result.cells;
            result.cells = used;
            stations.push(result);
        }
        stations.push(endpoint(end));
        Ok(PeriodicTrimLengthLocations {
            stations,
            table_cells: table.cells,
            cells,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn refine_contour_length_target(
        &self,
        contour: usize,
        prefixes: &[[f64; 2]],
        target: [f64; 2],
        length_tolerance: f64,
        parameter_tolerance: f64,
        cells: usize,
        max_cells: usize,
    ) -> Result<PeriodicTrimLengthLocation> {
        use crate::distance_bounds::Interval;
        use num_traits::Zero;

        let lo = prefixes
            .partition_point(|bounds| bounds[1] < target[0])
            .saturating_sub(1);
        let hi = prefixes
            .partition_point(|bounds| bounds[0] <= target[1])
            .min(prefixes.len() - 1);
        let zero = BigRational::zero();
        refine_trim_length_location(
            [lo as f64, hi as f64],
            target,
            parameter_tolerance,
            cells,
            max_cells,
            |candidate, remaining| {
                let segment = candidate.floor() as usize;
                let local = candidate - segment as f64;
                let [lo, hi] = prefixes[segment];
                if local == 0. {
                    return Ok(Some(([lo, hi], 0)));
                }
                let parameter = BigRational::from_float(local).unwrap();
                let prefix = self.measure_rational_input_segment_range_length(
                    contour,
                    segment,
                    [&zero, &parameter],
                    length_tolerance,
                    remaining,
                )?;
                let Some(length) = prefix.length else {
                    return Ok(None);
                };
                let bounds = Interval::new(lo, hi)?
                    .add(Interval::new(length.bounds[0], length.bounds[1])?)?;
                Ok(Some(([bounds.lo.max(lo), bounds.hi], length.cells)))
            },
        )
    }
}

fn validate_trim_length_inversion(distance: f64, parameter_tolerance: f64) -> Result<()> {
    crate::check(
        distance.is_finite()
            && distance >= 0.
            && parameter_tolerance.is_finite()
            && parameter_tolerance > 0.,
        "Periodic trim length inversion needs a nonnegative distance and positive parameter tolerance",
    )
}

fn refine_trim_length_location(
    mut bounds: [f64; 2],
    target: [f64; 2],
    parameter_tolerance: f64,
    mut cells: usize,
    max_cells: usize,
    mut prefix_at: impl FnMut(f64, usize) -> Result<Option<([f64; 2], usize)>>,
) -> Result<PeriodicTrimLengthLocation> {
    use PeriodicTrimLengthLocationStatus as Status;

    let status = loop {
        let [lo, hi] = bounds;
        if (hi - lo).next_up() <= parameter_tolerance {
            break Status::Tolerance;
        }
        let third = (hi - lo) / 3.;
        let candidates = [lo + third, hi - third];
        if !(lo < candidates[0] && candidates[0] < candidates[1] && candidates[1] < hi) {
            break Status::PrecisionLimit;
        }
        for candidate in candidates {
            if candidate <= bounds[0] || candidate >= bounds[1] {
                continue;
            }
            let remaining = max_cells - cells;
            let prefix = if remaining == 0 {
                None
            } else {
                prefix_at(candidate, remaining)?
            };
            let Some((prefix, used)) = prefix else {
                return Ok(PeriodicTrimLengthLocation {
                    parameter_bounds: Some(bounds),
                    cells,
                    status: Status::WorkLimit,
                });
            };
            cells += used;
            if prefix[1] < target[0] {
                bounds[0] = candidate;
            } else if prefix[0] > target[1] {
                bounds[1] = candidate;
            }
        }
        if bounds == [lo, hi] {
            break Status::LengthUncertainty;
        }
    };
    Ok(PeriodicTrimLengthLocation {
        parameter_bounds: Some(bounds),
        cells,
        status,
    })
}
