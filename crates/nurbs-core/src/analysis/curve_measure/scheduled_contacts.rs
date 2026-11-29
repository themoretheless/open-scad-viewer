use super::*;

#[derive(Clone, Copy, Debug)]
pub struct ScheduledToolPairCell {
    pub tools: [usize; 2],
    pub clearance: ScheduledClearanceCell,
}

#[derive(Clone, Debug)]
pub struct ScheduledToolsClearancePartition {
    /// Cells grouped by pair and ordered in time within each pair.
    pub cells: Vec<ScheduledToolPairCell>,
    pub work_cells: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FirstScheduledToolContact {
    Clear,
    Possible { earliest_time: f64 },
    Confirmed {
        time_bounds: [f64; 2],
        /// Pair whose contact supplies the upper time bound.
        witness_tools: [usize; 2],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LastScheduledToolContact {
    Clear,
    Possible { latest_time: f64 },
    Confirmed {
        time_bounds: [f64; 2],
        /// Pair whose contact supplies the lower time bound.
        witness_tools: [usize; 2],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimultaneousContactWindows {
    /// Closed intervals in which the requested number of pairs is confirmed.
    pub confirmed: Vec<[f64; 2]>,
    /// Closed intervals covering every time the threshold could be met.
    pub possible: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeakScheduledContactWitness {
    pub time: f64,
    /// Distinct pairs whose simultaneous contact is confirmed at this time.
    pub tools: Vec<[usize; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeakScheduledContactReport {
    pub pair_count_bounds: [usize; 2],
    /// First time attaining the confirmed lower bound, if it is positive.
    pub witness: Option<PeakScheduledContactWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledContactPairs {
    /// Sorted distinct pairs proved to be in contact.
    pub confirmed: Vec<[usize; 2]>,
    /// Sorted distinct pairs whose contact remains possible, including confirmed pairs.
    pub possible: Vec<[usize; 2]>,
}

impl ScheduledToolsClearancePartition {
    /// Query contact at a finite absolute time within the represented
    /// pair timelines. Shared endpoints are included in both adjacent cells.
    pub fn contact_pairs_at_time(&self, time: f64) -> Result<ScheduledContactPairs> {
        check(time.is_finite(), "Contact query time must be finite")?;
        let mut confirmed = Vec::new();
        let mut possible = Vec::new();
        for cell in &self.cells {
            let [[start_lo, start_hi], [end_lo, end_hi]] = cell.clearance.time_endpoint_bounds;
            if cell.clearance.status != DirectionalMotionStatus::Within
                && start_lo <= time && time <= end_hi
            {
                possible.push(cell.tools);
            }
            if cell.clearance.status == DirectionalMotionStatus::Exceeds
                && start_hi <= time && time <= end_lo
            {
                confirmed.push(cell.tools);
            }
        }
        for pairs in [&mut confirmed, &mut possible] {
            pairs.sort_unstable();
            pairs.dedup();
        }
        Ok(ScheduledContactPairs { confirmed, possible })
    }

    /// Bound the maximum number of distinct pairs in simultaneous contact
    /// across the represented timelines. Contacts include shared endpoints.
    pub fn peak_contact_pair_count_bounds(&self) -> [usize; 2] {
        self.contact_pair_intervals().map(|intervals| peak_pair_count(&intervals))
    }

    /// Identify a concrete time and the contacting pairs that establish
    /// the lower bound on peak contact multiplicity.
    pub fn peak_contact_report(&self) -> PeakScheduledContactReport {
        let [confirmed, possible] = self.contact_pair_intervals();
        let pair_count_bounds = [peak_pair_count(&confirmed), peak_pair_count(&possible)];
        let mut witness = None;
        if pair_count_bounds[0] > 0 {
            sweep_contact_pairs(&confirmed, |active, [start, _]| {
                if witness.is_none() && active.len() == pair_count_bounds[0] {
                    witness = Some(PeakScheduledContactWitness {
                        time: start,
                        tools: active.keys().copied().collect(),
                    });
                }
            });
        }
        PeakScheduledContactReport { pair_count_bounds, witness }
    }

    /// Bound elapsed time with at least the requested number of distinct
    /// pairs in contact. An isolated instant contributes zero duration.
    pub fn simultaneous_contact_duration_bounds(&self, minimum_pairs: usize) -> Result<[f64; 2]> {
        let windows = self.simultaneous_contact_windows(minimum_pairs)?;
        let duration = |intervals: Vec<[f64; 2]>, upper| {
            let intervals = intervals.into_iter().filter(|[a, b]| a < b).collect::<Vec<_>>();
            if intervals.iter().flatten().any(|time| !time.is_finite()) {
                return Ok(f64::INFINITY);
            }
            round_motion_duration(&time_interval_union_duration(intervals, |a, b| a + b)?, upper)
        };
        Ok([duration(windows.confirmed, false)?, duration(windows.possible, true)?])
    }

    /// Locate intervals where at least the requested number of distinct
    /// pairs are in contact. Instantaneous contacts appear as point intervals.
    pub fn simultaneous_contact_windows(
        &self,
        minimum_pairs: usize,
    ) -> Result<SimultaneousContactWindows> {
        check(minimum_pairs > 0, "Simultaneous contact requires a positive pair count")?;
        let [confirmed, possible] = self.contact_pair_intervals().map(|intervals| {
            let mut windows: Vec<[f64; 2]> = Vec::new();
            sweep_contact_pairs(&intervals, |active, [start, end]| {
                if active.len() >= minimum_pairs {
                    match windows.last_mut() {
                        Some([_, previous_end]) if start == *previous_end => *previous_end = end,
                        _ => windows.push([start, end]),
                    }
                }
            });
            windows
        });
        Ok(SimultaneousContactWindows { confirmed, possible })
    }

    fn contact_pair_intervals(&self) -> [Vec<ToolPairInterval>; 2] {
        let mut confirmed = Vec::new();
        let mut possible = Vec::new();
        for cell in &self.cells {
            let [[start_lo, start_hi], [end_lo, end_hi]] = cell.clearance.time_endpoint_bounds;
            if cell.clearance.status == DirectionalMotionStatus::Exceeds
                && start_hi.is_finite() && end_lo.is_finite() && start_hi <= end_lo
            {
                confirmed.push((cell.tools, [start_hi, end_lo]));
            }
            if cell.clearance.status != DirectionalMotionStatus::Within {
                possible.push((cell.tools, [start_lo, end_hi]));
            }
        }
        [confirmed, possible]
    }

    /// Bound the total duration of contact across the represented pair
    /// timelines. Simultaneous contacts contribute once. Confirmed cells
    /// contribute inward-rounded intervals to the lower bound; all nonclear
    /// cells contribute outward-rounded intervals to the upper bound.
    pub fn contact_duration_bounds(&self) -> Result<[f64; 2]> {
        self.contact_duration_bounds_with(|total, next| total + next)
    }

    /// Bound the longest continuous interval with contact on at least one
    /// pair, including transitions between different pairs.
    pub fn longest_contact_duration_bounds(&self) -> Result<[f64; 2]> {
        self.contact_duration_bounds_with(num_rational::BigRational::max)
    }

    fn contact_duration_bounds_with(
        &self,
        combine: impl Fn(num_rational::BigRational, num_rational::BigRational) -> num_rational::BigRational,
    ) -> Result<[f64; 2]> {
        let mut confirmed = Vec::new();
        let mut possible = Vec::new();
        let mut unbounded_upper = false;
        for cell in &self.cells {
            let [[start_lo, start_hi], [end_lo, end_hi]] = cell.clearance.time_endpoint_bounds;
            if cell.clearance.status == DirectionalMotionStatus::Exceeds
                && start_hi.is_finite() && end_lo.is_finite() && start_hi < end_lo
            {
                confirmed.push([start_hi, end_lo]);
            }
            if cell.clearance.status != DirectionalMotionStatus::Within {
                if start_lo.is_finite() && end_hi.is_finite() {
                    possible.push([start_lo, end_hi]);
                } else {
                    unbounded_upper = true;
                }
            }
        }
        let lower = round_motion_duration(&time_interval_union_duration(confirmed, &combine)?, false)?;
        let upper = if unbounded_upper {
            f64::INFINITY
        } else {
            round_motion_duration(&time_interval_union_duration(possible, &combine)?, true)?
        };
        Ok([lower, upper])
    }

    /// Bracket the last contact across the represented pair timelines.
    /// A possible later contact on any pair contributes to the upper bound.
    pub fn last_contact(&self) -> LastScheduledToolContact {
        let mut latest: Option<f64> = None;
        let mut witness: Option<(f64, [usize; 2])> = None;
        for cell in &self.cells {
            let [lo, hi] = cell.clearance.time_endpoint_bounds[1];
            if cell.clearance.status != DirectionalMotionStatus::Within {
                latest = Some(latest.map_or(hi, |previous| previous.max(hi)));
            }
            if cell.clearance.status == DirectionalMotionStatus::Exceeds
                && witness.is_none_or(|(time, tools)| lo > time || (lo == time && cell.tools < tools))
            {
                witness = Some((lo, cell.tools));
            }
        }
        match (latest, witness) {
            (Some(upper), Some((lower, witness_tools))) => LastScheduledToolContact::Confirmed {
                time_bounds: [lower, upper],
                witness_tools,
            },
            (Some(latest_time), None) => LastScheduledToolContact::Possible { latest_time },
            (None, _) => LastScheduledToolContact::Clear,
        }
    }

    /// Bracket the first contact across the represented pair timelines.
    /// A possible earlier contact on any pair contributes to the lower bound.
    pub fn first_contact(&self) -> FirstScheduledToolContact {
        let mut earliest: Option<f64> = None;
        let mut witness: Option<(f64, [usize; 2])> = None;
        for cell in &self.cells {
            let [lo, hi] = cell.clearance.time_endpoint_bounds[0];
            if cell.clearance.status != DirectionalMotionStatus::Within {
                earliest = Some(earliest.map_or(lo, |previous| previous.min(lo)));
            }
            if cell.clearance.status == DirectionalMotionStatus::Exceeds
                && witness.is_none_or(|(time, tools)| (hi, cell.tools) < (time, tools))
            {
                witness = Some((hi, cell.tools));
            }
        }
        match (earliest, witness) {
            (Some(lower), Some((upper, witness_tools))) => FirstScheduledToolContact::Confirmed {
                time_bounds: [lower, upper],
                witness_tools,
            },
            (Some(earliest_time), None) => FirstScheduledToolContact::Possible { earliest_time },
            (None, _) => FirstScheduledToolContact::Clear,
        }
    }
}

type ToolPairInterval = ([usize; 2], [f64; 2]);

fn peak_pair_count(intervals: &[ToolPairInterval]) -> usize {
    let mut peak = 0;
    sweep_contact_pairs(intervals, |active, _| peak = peak.max(active.len()));
    peak
}

fn sweep_contact_pairs(
    intervals: &[ToolPairInterval],
    mut visit: impl FnMut(&BTreeMap<[usize; 2], usize>, [f64; 2]),
) {
    let mut events = Vec::with_capacity(2 * intervals.len());
    for &(pair, [start, end]) in intervals {
        events.push((if start == 0. { 0. } else { start }, false, pair));
        events.push((if end == 0. { 0. } else { end }, true, pair));
    }
    // Starts precede ends at the same instant because the cells are closed.
    events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut active = BTreeMap::<[usize; 2], usize>::new();
    let mut previous = events.first().map_or(0., |event| event.0);
    for (time, ending, pair) in events {
        visit(&active, [previous, time]);
        previous = time;
        if ending {
            if let std::collections::btree_map::Entry::Occupied(mut entry) = active.entry(pair) {
                *entry.get_mut() -= 1;
                if *entry.get() == 0 {
                    entry.remove();
                }
            }
        } else {
            *active.entry(pair).or_default() += 1;
        }
    }
}

fn time_interval_union_duration(
    mut intervals: Vec<[f64; 2]>,
    combine: impl Fn(num_rational::BigRational, num_rational::BigRational) -> num_rational::BigRational,
) -> Result<num_rational::BigRational> {
    intervals.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut total = num_rational::BigRational::default();
    let mut current: Option<[f64; 2]> = None;
    for [start, end] in intervals {
        match current {
            Some([a, b]) if start <= b => current = Some([a, b.max(end)]),
            Some([a, b]) => {
                total = combine(total, exact_motion_operand(b)? - exact_motion_operand(a)?);
                current = Some([start, end]);
            }
            None => current = Some([start, end]),
        }
    }
    if let Some([a, b]) = current {
        total = combine(total, exact_motion_operand(b)? - exact_motion_operand(a)?);
    }
    Ok(total)
}

/// Classify clearance for every unordered tool pair with one budget.
/// A pair's timeline runs from its first start to its last finish.
/// Outside that window the pair retains its corresponding endpoint poses.
pub fn partition_scheduled_tools_clearance(
    tools: &[ScheduledTool<'_>],
    progress_tolerance: f64,
    max_cells: usize,
) -> Result<ScheduledToolsClearancePartition> {
    validate(progress_tolerance, max_cells)?;
    let (phases, pairs) = prepare_scheduled_tool_pairs(tools, max_cells)?;
    let mut remaining = max_cells;
    let mut cells = Vec::new();
    for (index, (phase, tools)) in phases.iter().zip(pairs).enumerate() {
        let report = partition_scheduled_phase(
            phase, progress_tolerance, remaining / (phases.len() - index),
        )?;
        remaining -= report.work_cells;
        cells.extend(report.cells.into_iter().map(|clearance| ScheduledToolPairCell {
            tools,
            clearance,
        }));
    }
    Ok(ScheduledToolsClearancePartition { cells, work_cells: max_cells - remaining })
}
