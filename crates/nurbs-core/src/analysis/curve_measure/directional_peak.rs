use super::*;

pub(super) fn measure_directional_derivative_peak(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
    parameter_tolerance: Option<f64>,
    derivative_order: usize,
) -> Result<DirectionalPeakLocations> {
    if let Some(parameter_tolerance) = parameter_tolerance {
        check(
            parameter_tolerance.is_finite() && parameter_tolerance > 0.,
            "Peak parameter tolerance must be positive and finite",
        )?;
    }
    curve.validate()?;
    validate(tolerance, max_cells)?;
    validate_travel_interval(curve, interval)?;
    let unit = travel_direction(curve, direction)?;
    let mut pending = BTreeMap::new();
    let mut cells = 0;
    let mut lower = 0.0_f64;
    let measure = |span, domain: [f64; 2]| -> Result<(f64, f64)> {
        let width = Interval::point(domain[1]).sub(Interval::point(domain[0]))?;
        let derivative = |jets: Vec<Vec<Interval>>| -> Result<Interval> {
            let mut value = project_jet(&jets[derivative_order], &unit)?;
            for _ in 0..derivative_order {
                value = value.div(width)?;
            }
            Ok(value)
        };
        let bound = derivative(curve_jets::enclose(curve, span, domain)?)?;
        let upper = bound.lo.abs().max(bound.hi.abs());
        let sample_lower = |end| -> Result<f64> {
            let sample = derivative(curve_jets::endpoint(curve, span, domain, end)?)?;
            Ok(sample.lo.max(-sample.hi).max(0.))
        };
        Ok((sample_lower(false)?.max(sample_lower(true)?), upper))
    };
    for span in active_spans(curve, interval) {
        if cells == max_cells {
            return Err(resource("Initial derivative spans exceed the work budget"));
        }
        let domain = [
            curve.knots[span].max(interval[0]),
            curve.knots[span + 1].min(interval[1]),
        ];
        let (witness, upper) = measure(span, domain)?;
        lower = lower.max(witness);
        // Nonnegative finite binary64 values have the same order as their bits.
        pending.insert((upper.to_bits(), cells), (span, domain));
        cells += 1;
    }

    let (upper, stop_reason) = loop {
        let (&key, &(span, [a, b])) = pending
            .last_key_value()
            .ok_or_else(|| crate::numeric_err("Missing derivative span coverage"))?;
        let upper = f64::from_bits(key.0).max(lower);
        if (upper - lower).next_up() <= tolerance {
            break (upper, StopReason::Tolerance);
        }
        if cells + 2 > max_cells {
            break (upper, StopReason::WorkLimit);
        }
        let middle = crate::distance_bounds::midpoint(a, b);
        if !(a < middle && middle < b) {
            break (upper, StopReason::PrecisionLimit);
        }
        pending.remove(&key);
        for domain in [[a, middle], [middle, b]] {
            let (witness, child_upper) = measure(span, domain)?;
            lower = lower.max(witness);
            pending.insert((child_upper.min(upper).to_bits(), cells), (span, domain));
            cells += 1;
        }
    };
    let mut parameter_intervals: Vec<[f64; 2]> = Vec::new();
    if let Some(parameter_tolerance) = parameter_tolerance {
        let mut search = pending
            .into_iter()
            .map(|((upper_bits, _), (span, domain))| (f64::from_bits(upper_bits), span, domain))
            .collect::<Vec<_>>();
        let mut candidates = Vec::new();
        while let Some((bound, span, domain @ [a, b])) = search.pop() {
            if bound < lower {
                continue;
            }
            let middle = crate::distance_bounds::midpoint(a, b);
            if (b - a).next_up() <= parameter_tolerance
                || cells + 2 > max_cells
                || !(a < middle && middle < b)
            {
                candidates.push((bound, domain));
                continue;
            }
            for part in [[a, middle], [middle, b]] {
                let (witness, child_upper) = measure(span, part)?;
                lower = lower.max(witness);
                search.push((child_upper.min(bound), span, part));
                cells += 1;
            }
        }
        let mut candidates = candidates
            .into_iter()
            .filter_map(|(bound, domain)| (bound >= lower).then_some(domain))
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for [start, end] in candidates {
            match parameter_intervals.last_mut() {
                Some([_, last_end]) if start <= *last_end => *last_end = last_end.max(end),
                _ => parameter_intervals.push([start, end]),
            }
        }
    }
    Ok(DirectionalPeakLocations {
        peak: DirectionalPeakSpeedReport {
            bounds: [lower, upper.max(lower)],
            cells,
            stop_reason,
        },
        parameter_intervals,
    })
}
