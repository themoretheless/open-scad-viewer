use super::*;

#[derive(Clone, Debug)]
pub struct PeriodicTrimContourLengthTable {
    /// Prefix bounds at original vertices, starting at zero and ending at closure.
    pub vertex_prefix_bounds: Option<Vec<[f64; 2]>>,
    pub minimum_cells: usize,
    pub cells: usize,
}

impl PeriodicTrimInputEdges {
    /// Measure cumulative world length in original contour order under one cell budget.
    pub fn measure_input_contour_prefix_lengths(
        &self,
        contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimContourLengthTable> {
        use crate::distance_bounds::Interval;
        crate::check(
            tolerance.is_finite() && tolerance > 0. && (1..=100_000).contains(&max_cells),
            "Periodic trim length needs positive finite tolerance and 1..100000 cells",
        )?;
        let mut segments = std::collections::BTreeMap::<_, Vec<_>>::new();
        for piece in self.input_contour_pieces(contour)? {
            segments.entry(piece.1.segment).or_default().push(piece);
        }
        let mut minimum_cells = 0;
        let mut jobs = Vec::with_capacity(segments.len());
        for (expected, (segment, mut pieces)) in segments.into_iter().enumerate() {
            crate::check(
                segment == expected,
                "Periodic trim contour segment is missing",
            )?;
            verify_trim_segment_partition(&mut pieces)?;
            let mut minimum = 0;
            let mut curves = Vec::with_capacity(pieces.len());
            for (curve, _) in pieces {
                curve.validate()?;
                minimum += curve.knots[curve.degree..=curve.control_points.len()]
                    .windows(2)
                    .filter(|pair| pair[0] < pair[1])
                    .count();
                curves.push((curve, None));
            }
            minimum_cells += minimum;
            jobs.push((curves, minimum));
        }
        if jobs.is_empty() || minimum_cells > max_cells {
            return Ok(PeriodicTrimContourLengthTable {
                vertex_prefix_bounds: None,
                minimum_cells,
                cells: 0,
            });
        }
        let piece_tolerance = (tolerance / jobs.len() as f64).max(f64::from_bits(1));
        let mut remaining_minimum = minimum_cells;
        let mut cells = 0;
        let mut prefix = Interval::point(0.);
        let mut prefixes = vec![[0., 0.]];
        for (curves, minimum) in jobs {
            remaining_minimum -= minimum;
            let report = measure_periodic_trim_curves(
                curves,
                piece_tolerance,
                max_cells - cells - remaining_minimum,
            )?;
            let length = report
                .length
                .ok_or_else(|| crate::input("Missing periodic trim segment length"))?;
            cells += length.cells;
            let mut next = prefix.add(Interval::new(length.bounds[0], length.bounds[1])?)?;
            next.lo = next.lo.max(prefix.lo);
            next.hi = next.hi.max(prefix.hi);
            prefixes.push([next.lo, next.hi]);
            prefix = next;
        }
        Ok(PeriodicTrimContourLengthTable {
            vertex_prefix_bounds: Some(prefixes),
            minimum_cells,
            cells,
        })
    }
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimStationBounds {
    pub location: PeriodicTrimLengthLocation,
    /// One outward-rounded interval per world coordinate.
    pub point_bounds: Option<[[f64; 2]; 3]>,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimDivisionBounds {
    pub stations: Vec<PeriodicTrimStationBounds>,
    pub table_cells: usize,
    pub cells: usize,
}

impl PeriodicTrimInputEdges {
    /// Enclose the world-space point at a certified contour station.
    /// The box covers every curve piece intersecting the proved parameter range.
    pub fn enclose_input_contour_station(
        &self,
        contour: usize,
        distance: f64,
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimStationBounds> {
        let location = self.locate_input_contour_at_length(
            contour,
            distance,
            length_tolerance,
            parameter_tolerance,
            max_cells,
        )?;
        let pieces = if location.parameter_bounds.is_some() {
            self.sorted_station_pieces(contour)?
        } else {
            Vec::new()
        };
        Self::enclose_contour_location(&pieces, location)
    }

    /// Enclose the world coordinates of every equal-length division station.
    /// Stations retain their individual search status and any proved bracket.
    pub fn enclose_input_contour_divisions(
        &self,
        contour: usize,
        divisions: usize,
        length_tolerance: f64,
        parameter_tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimDivisionBounds> {
        let division = self.divide_input_contour_by_length(
            contour,
            divisions,
            length_tolerance,
            parameter_tolerance,
            max_cells,
        )?;
        let pieces = if division
            .stations
            .iter()
            .any(|station| station.parameter_bounds.is_some())
        {
            self.sorted_station_pieces(contour)?
        } else {
            Vec::new()
        };
        let stations = division
            .stations
            .into_iter()
            .map(|location| Self::enclose_contour_location(&pieces, location))
            .collect::<Result<Vec<_>>>()?;
        Ok(PeriodicTrimDivisionBounds {
            stations,
            table_cells: division.table_cells,
            cells: division.cells,
        })
    }

    fn sorted_station_pieces(&self, contour: usize) -> Result<Vec<TrimInputPiece<'_>>> {
        let mut pieces = self.input_contour_pieces(contour)?;
        pieces.sort_by_key(|(_, source)| source.segment);
        Ok(pieces)
    }

    fn enclose_contour_location(
        pieces: &[TrimInputPiece<'_>],
        location: PeriodicTrimLengthLocation,
    ) -> Result<PeriodicTrimStationBounds> {
        let point_bounds = location
            .parameter_bounds
            .map(|parameter| Self::enclose_contour_parameter_bounds(pieces, parameter))
            .transpose()?;
        Ok(PeriodicTrimStationBounds {
            location,
            point_bounds,
        })
    }

    fn enclose_contour_parameter_bounds(
        pieces: &[TrimInputPiece<'_>],
        parameter: [f64; 2],
    ) -> Result<[[f64; 2]; 3]> {
        let first = (parameter[0].ceil() as usize).saturating_sub(1);
        let last = parameter[1].floor() as usize;
        let start = pieces.partition_point(|(_, source)| source.segment < first);
        let end = pieces.partition_point(|(_, source)| source.segment <= last);
        let global = parameter.map(|t| BigRational::from_float(t).unwrap());
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for &(curve, source) in &pieces[start..end] {
            let offset = BigRational::from_integer(source.segment.into());
            let [a, b] = &source.parameters;
            let [start, end] = [a.min(b) + &offset, a.max(b) + &offset];
            let lo = (&global[0]).max(&start);
            let hi = (&global[1]).min(&end);
            if lo > hi {
                continue;
            }
            let local = [lo - &offset, hi - &offset];
            let [p, q] = map_trim_input_interval(curve, source, [&local[0], &local[1]])?;
            let [lo, _] = trim_clock_bracket((&p).min(&q))?;
            let [_, hi] = trim_clock_bracket((&p).max(&q))?;
            for span in curve.degree..curve.control_points.len() {
                let [start, end] = [curve.knots[span], curve.knots[span + 1]];
                if start == end || hi < start || lo > end {
                    continue;
                }
                let [a, b] = [lo.max(start), hi.min(end)];
                let jets = if a < b {
                    crate::curve_jets::enclose(curve, span, [a, b])?
                } else if a == start {
                    crate::curve_jets::endpoint(curve, span, [start, end], false)?
                } else {
                    crate::curve_jets::endpoint(curve, span, [start, a], true)?
                };
                for (bound, axis) in bounds.iter_mut().zip(&jets[0]) {
                    bound[0] = bound[0].min(axis.lo);
                    bound[1] = bound[1].max(axis.hi);
                }
            }
        }
        crate::check(
            bounds
                .iter()
                .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi),
            "Periodic trim station has no enclosing curve pieces",
        )?;
        Ok(bounds)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicTrimProjectedAreaRefusal {
    NonlinearEdge,
    Arithmetic(ExactRefusal),
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimProjectedArea {
    /// Signed projected areas onto the YZ, ZX and XY planes in input direction.
    pub projected_area: Option<[BigRational; 3]>,
    pub work_used: u64,
    pub refusal: Option<PeriodicTrimProjectedAreaRefusal>,
}

impl PeriodicTrimInputEdges {
    /// Integrate the oriented projection areas of a closed contour made
    /// of straight spatial edges, including rational degree-one edges.
    pub fn exact_input_contour_projected_area(
        &self,
        contour: usize,
        max_work: u64,
    ) -> Result<PeriodicTrimProjectedArea> {
        self.input_contour_projected_area(contour, max_work, false)
    }

    /// Integrate signed projection areas of straight and polynomial Bézier
    /// edges. Higher-degree pieces must have a constant weight.
    pub fn exact_input_contour_polynomial_projected_area(
        &self,
        contour: usize,
        max_work: u64,
    ) -> Result<PeriodicTrimProjectedArea> {
        self.input_contour_projected_area(contour, max_work, true)
    }

    fn input_contour_projected_area(
        &self,
        contour: usize,
        max_work: u64,
        allow_polynomial: bool,
    ) -> Result<PeriodicTrimProjectedArea> {
        crate::check(
            (1..=cad_predicates::MAX_WORK).contains(&max_work),
            "Exact periodic trim area work must be in 1..=1000000",
        )?;
        let mut work = Work {
            used: 0,
            limit: max_work,
        };
        let pieces = self.input_contour_pieces(contour)?;
        let result = if pieces.is_empty() {
            Ok(None)
        } else {
            trim_projected_area(&pieces, allow_polynomial, &mut work).map(Some)
        };
        let (projected_area, refusal) = match result {
            Ok(area) => (area, None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(PeriodicTrimProjectedArea {
            projected_area,
            work_used: work.used,
            refusal,
        })
    }
}

impl From<ExactRefusal> for PeriodicTrimProjectedAreaRefusal {
    fn from(reason: ExactRefusal) -> Self {
        Self::Arithmetic(reason)
    }
}

fn trim_projected_area(
    pieces: &[TrimInputPiece<'_>],
    allow_polynomial: bool,
    work: &mut Work,
) -> std::result::Result<[BigRational; 3], PeriodicTrimProjectedAreaRefusal> {
    let mut area: [BigRational; 3] = std::array::from_fn(|_| BigRational::default());
    let mut first = None;
    let mut previous = None;
    let reversed = pieces[0].1.parameters[0] > pieces[0].1.parameters[1];
    for (curve, source) in pieces {
        work.charge(1).map_err(ExactRefusal::from)?;
        curve.validate().map_err(|_| ExactRefusal::InvalidOutput)?;
        let count = curve.control_points.len();
        let [lo, hi] = curve.domain();
        let bezier = !curve.periodic
            && count == curve.degree + 1
            && curve.knots[..count].iter().all(|&value| value == lo)
            && curve.knots[count..].iter().all(|&value| value == hi);
        if !bezier
            || (curve.degree != 1
                && (!allow_polynomial || curve.weights.iter().any(|&w| w != curve.weights[0])))
        {
            return Err(PeriodicTrimProjectedAreaRefusal::NonlinearEdge);
        }
        if curve.control_points[0].len() != 3
            || source.parameters[0] == source.parameters[1]
            || reversed != (source.parameters[0] > source.parameters[1])
        {
            return Err(ExactRefusal::InvalidOutput.into());
        }
        let mut poles = Vec::with_capacity(count);
        for pole in &curve.control_points {
            poles.push([
                work.lift(pole[0]).map_err(ExactRefusal::from)?,
                work.lift(pole[1]).map_err(ExactRefusal::from)?,
                work.lift(pole[2]).map_err(ExactRefusal::from)?,
            ]);
        }
        let start = &poles[0];
        let end = &poles[count - 1];
        if previous.as_ref().is_some_and(|point| point != start) {
            return Err(ExactRefusal::InvalidOutput.into());
        }
        if first.is_none() {
            first = Some(start.clone());
        }
        if curve.degree == 1 {
            accumulate_trim_cross(
                &mut area,
                start,
                end,
                &BigRational::from_integer(1.into()),
                work,
            )?;
        } else {
            integrate_polynomial_trim_cross(&mut area, &poles, work)?;
        }
        previous = Some(end.clone());
    }
    if first != previous {
        return Err(ExactRefusal::InvalidOutput.into());
    }
    let divisor = BigRational::from_integer(if reversed { (-2).into() } else { 2.into() });
    for sum in &mut area {
        *sum = work
            .op(sum, &divisor, |a, b| a / b)
            .map_err(ExactRefusal::from)?;
    }
    Ok(area)
}

fn accumulate_trim_cross(
    area: &mut [BigRational; 3],
    a: &[BigRational; 3],
    b: &[BigRational; 3],
    scale: &BigRational,
    work: &mut Work,
) -> std::result::Result<(), ExactRefusal> {
    for (axis, sum) in area.iter_mut().enumerate() {
        let i = (axis + 1) % 3;
        let j = (axis + 2) % 3;
        let x = work.op(&a[i], &b[j], |a, b| a * b)?;
        let y = work.op(&a[j], &b[i], |a, b| a * b)?;
        let cross = work.op(&x, &y, |a, b| a - b)?;
        let scaled = work.op(&cross, scale, |a, b| a * b)?;
        *sum = work.op(sum, &scaled, |a, b| a + b)?;
    }
    Ok(())
}

fn integrate_polynomial_trim_cross(
    area: &mut [BigRational; 3],
    poles: &[[BigRational; 3]],
    work: &mut Work,
) -> std::result::Result<(), ExactRefusal> {
    use num_bigint::BigInt;
    let binomial_row = |degree| {
        let mut row = vec![BigInt::from(1)];
        for k in 1..=degree {
            row.push(&row[k - 1] * (degree + 1 - k) / k);
        }
        row
    };
    let n = poles.len() - 1;
    let basis = binomial_row(n);
    let derivative_basis = binomial_row(n - 1);
    let product_basis = binomial_row(2 * n - 1);
    for (j, pair) in poles.windows(2).enumerate() {
        let [a, b, c] = [0, 1, 2].map(|axis| work.op(&pair[1][axis], &pair[0][axis], |x, y| x - y));
        let delta = [a?, b?, c?];
        for (i, pole) in poles.iter().enumerate() {
            // Integral of B_i^n B_j^{n-1}, multiplied by the derivative degree n.
            let scale =
                BigRational::new(&basis[i] * &derivative_basis[j], &product_basis[i + j] * 2);
            accumulate_trim_cross(area, pole, &delta, &scale, work)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimProjectedAreaBounds {
    /// Signed YZ, ZX and XY areas in original contour direction.
    pub bounds: Option<[[f64; 2]; 3]>,
    pub cells: usize,
    pub minimum_cells: usize,
    /// True when each reported interval has width at most the requested tolerance.
    pub within_tolerance: bool,
}

impl PeriodicTrimInputEdges {
    /// Enclose the projection areas of a closed rational Bézier trim contour.
    /// Refinement may stop at the cell limit while retaining complete bounds.
    pub fn bound_input_contour_projected_area(
        &self,
        contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimProjectedAreaBounds> {
        let pieces = self.input_contour_pieces(contour)?;
        bound_trim_projected_area(&[pieces], true, tolerance, max_cells)
    }

    /// Enclose the oriented projections of the patch selected by its outer
    /// input contour. Canonical face orientation accounts for hole subtraction.
    pub fn bound_input_patch_projected_area(
        &self,
        outer_contour: usize,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<PeriodicTrimProjectedAreaBounds> {
        let mut loops = Vec::new();
        if let Some(patches) = &self.geometry.patches {
            crate::check(
                patches.len() == self.sources.len(),
                "Periodic trim area patch count differs",
            )?;
            for (patch, sources) in patches.iter().zip(&self.sources) {
                if patch.patch.trim.contours.first() != Some(&outer_contour) {
                    continue;
                }
                crate::check(
                    loops.is_empty()
                        && patch.loops.len() == sources.len()
                        && patch.loops.len() == patch.patch.trim.contours.len(),
                    "Periodic trim area patch has inconsistent loops",
                )?;
                for ((edges, sources), &contour) in patch
                    .loops
                    .iter()
                    .zip(sources)
                    .zip(&patch.patch.trim.contours)
                {
                    crate::check(
                        !edges.is_empty()
                            && edges.len() == sources.len()
                            && sources.iter().all(|source| source.contour == contour),
                        "Periodic trim area loop has inconsistent edge bindings",
                    )?;
                    loops.push(
                        edges
                            .iter()
                            .zip(sources)
                            .map(|(edge, source)| (&edge.curve, source))
                            .collect(),
                    );
                }
            }
        }
        bound_trim_projected_area(&loops, false, tolerance, max_cells)
    }
}

fn bound_trim_projected_area(
    loops: &[Vec<TrimInputPiece<'_>>],
    original_direction: bool,
    tolerance: f64,
    max_cells: usize,
) -> Result<PeriodicTrimProjectedAreaBounds> {
    use crate::distance_bounds::Interval;
    crate::check(
        tolerance.is_finite() && tolerance > 0. && (1..=100_000).contains(&max_cells),
        "Periodic trim area needs positive finite tolerance and 1..100000 cells",
    )?;
    let minimum_cells = loops.iter().map(Vec::len).sum();
    let mut report = PeriodicTrimProjectedAreaBounds {
        bounds: None,
        cells: 0,
        minimum_cells,
        within_tolerance: false,
    };
    if minimum_cells == 0 || minimum_cells > max_cells {
        return Ok(report);
    }

    let mut stack = Vec::with_capacity(minimum_cells);
    let share = tolerance / minimum_cells as f64;
    for pieces in loops {
        let first = pieces
            .first()
            .ok_or_else(|| crate::input("Periodic trim area has an empty loop"))?;
        let reversed = first.1.parameters[0] > first.1.parameters[1];
        let negate = original_direction && reversed;
        for ((curve, source), (next, _)) in pieces.iter().zip(pieces.iter().cycle().skip(1)) {
            curve.validate()?;
            let count = curve.control_points.len();
            let [lo, hi] = curve.domain();
            crate::check(
                !curve.periodic
                    && count == curve.degree + 1
                    && curve.control_points[0].len() == 3
                    && curve.knots[..count].iter().all(|&k| k == lo)
                    && curve.knots[count..].iter().all(|&k| k == hi)
                    && curve.control_points.last() == next.control_points.first()
                    && source.parameters[0] != source.parameters[1]
                    && reversed == (source.parameters[0] > source.parameters[1]),
                "Periodic trim area needs a closed, consistently directed spatial Bézier contour",
            )?;
            stack.push((
                *curve,
                [lo, hi],
                trim_projected_area_cell(curve, [lo, hi])?,
                share,
                negate,
            ));
            report.cells += 1;
        }
    }

    let mut sum = [Interval::point(0.); 3];
    while let Some((curve, [lo, hi], bounds, share, negate)) = stack.pop() {
        let mid = crate::distance_bounds::midpoint(lo, hi);
        if report.cells + 2 <= max_cells
            && lo < mid
            && mid < hi
            && bounds.iter().any(|b| (b.hi - b.lo).next_up() > share)
        {
            for domain in [[lo, mid], [mid, hi]] {
                stack.push((
                    curve,
                    domain,
                    trim_projected_area_cell(curve, domain)?,
                    share * 0.5,
                    negate,
                ));
            }
            report.cells += 2;
        } else {
            for (sum, bound) in sum.iter_mut().zip(bounds) {
                let directed = if negate {
                    Interval::new(-bound.hi, -bound.lo)?
                } else {
                    bound
                };
                *sum = sum.add(directed)?;
            }
        }
    }
    let bounds = sum.map(|b| [b.lo, b.hi]);
    report.within_tolerance = bounds
        .iter()
        .all(|[lo, hi]| (hi - lo).next_up() <= tolerance);
    report.bounds = Some(bounds);
    Ok(report)
}

fn trim_projected_area_cell(
    curve: &Curve,
    domain: [f64; 2],
) -> Result<[crate::distance_bounds::Interval; 3]> {
    use crate::distance_bounds::Interval;
    let span = curve.degree;
    // The evaluator differentiates in local cell coordinates on [0,1].
    let jets = crate::curve_jets::enclose(curve, span, domain)?;
    let start = crate::curve_jets::endpoint(curve, span, domain, false)?;
    let end = crate::curve_jets::endpoint(curve, span, domain, true)?;
    let mut bounds = [Interval::point(0.); 3];
    for (axis, output) in bounds.iter_mut().enumerate() {
        let i = (axis + 1) % 3;
        let j = (axis + 2) % 3;
        let cross = |a: &[Interval], b: &[Interval]| a[i].mul(b[j])?.sub(a[j].mul(b[i])?);
        let trapezoid = cross(&start[0], &start[1])?
            .add(cross(&end[0], &end[1])?)?
            .mul(Interval::point(0.5))?;
        // (r × r')'' = r' × r'' + r × r'''. The trapezoid error
        // is at most the supremum of its magnitude divided by 12.
        let second = cross(&jets[1], &jets[2])?.add(cross(&jets[0], &jets[3])?)?;
        let remainder = (second.lo.abs().max(second.hi.abs()) / 12.).next_up();
        *output = trapezoid
            .add(Interval::new(-remainder, remainder)?)?
            .mul(Interval::point(0.5))?;
    }
    Ok(bounds)
}
