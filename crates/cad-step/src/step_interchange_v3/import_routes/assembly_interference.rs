use super::*;

impl StepSharedAssembly {
    /// Conservative assembly-space boxes, in occurrence order, in millimetres.
    /// A definition's control hull is scanned once even when repeatedly placed.
    /// Bounds may include portions of a surface outside its trimmed region.
    pub fn occurrence_bounds(&self) -> Result<Vec<[[f64; 3]; 2]>> {
        let local: Vec<_> = self.definitions.iter().map(definition_control_bounds).collect();
        self.occurrences.iter().map(|occurrence| {
            placed_control_bounds(local[occurrence.definition], occurrence)
        }).collect()
    }

    /// Return unordered occurrence pairs whose boxes may be within the given
    /// Euclidean distance in millimetres. Touching boxes are included at zero.
    pub fn proximity_candidates(&self, distance_mm: f64) -> Result<Vec<[usize; 2]>> {
        if !distance_mm.is_finite() || distance_mm < 0. {
            return Err(refuse("STEP proximity distance must be finite and nonnegative"));
        }
        let bounds = self.occurrence_bounds()?;
        let limit = (distance_mm * distance_mm).next_up();
        let mut pairs = Vec::new();
        for (index, a) in bounds.iter().enumerate() {
            for (other, b) in bounds.iter().enumerate().skip(index + 1) {
                if box_distance_squared_lower(a, b) <= limit {
                    pairs.push([index, other]);
                }
            }
        }
        Ok(pairs)
    }

    /// Build the regularized common material of two placed occurrences.
    /// Unsupported cases propagate the B-rep kernel's diagnostic.
    pub fn intersect_occurrences(&self, first: usize, second: usize) -> Result<Model> {
        let first = self.materialize(first)?;
        let second = self.materialize(second)?;
        brep_core::boolean(&first, &second, "intersection")
    }

    /// Clip placed material to a finite inspection box in assembly coordinates.
    /// Preserve occurrence indices and report unresolved candidates individually.
    pub fn material_in_box(&self, min: [f64; 3], max: [f64; 3], max_candidates: usize)
        -> Result<Vec<(usize, Result<Model>)>> {
        let candidates = self.box_candidates(min, max, max_candidates)?;
        let clip = brep_core::cuboid(min, max)?;
        let mut hits = Vec::new();
        for (index, [lo, hi]) in candidates {
            let inside = (0..3).all(|i| min[i] <= lo[i] && hi[i] <= max[i]);
            let result = self.materialize(index).and_then(|model| {
                if inside { Ok(model) } else { brep_core::boolean(&model, &clip, "intersection") }
            });
            if !matches!(&result, Ok(model) if model.bodies.is_empty()) {
                hits.push((index, result));
            }
        }
        Ok(hits)
    }

    /// Return the regularized free volume inside a finite assembly-space box.
    pub fn free_space_in_box(&self, min: [f64; 3], max: [f64; 3], max_candidates: usize) -> Result<Model> {
        let candidates = self.box_candidates(min, max, max_candidates)?;
        let mut free = brep_core::cuboid(min, max)?;
        for (index, _) in candidates {
            if free.bodies.is_empty() { break; }
            free = brep_core::boolean(&free, &self.materialize(index)?, "difference")?;
        }
        Ok(free)
    }

    fn box_candidates(&self, min: [f64; 3], max: [f64; 3], max_candidates: usize)
        -> Result<Vec<(usize, [[f64; 3]; 2])>> {
        if (0..3).any(|i| !min[i].is_finite() || !max[i].is_finite() || min[i] >= max[i]) {
            return Err(refuse("STEP inspection box requires finite ordered limits"));
        }
        let bounds = self.occurrence_bounds()?;
        let candidates: Vec<_> = bounds.into_iter().enumerate().filter(|(_, [lo, hi])| {
            (0..3).all(|i| lo[i] < max[i] && min[i] < hi[i])
        }).collect();
        if candidates.len() > max_candidates {
            return Err(refuse("STEP inspection box candidate budget exceeded"));
        }
        Ok(candidates)
    }

    /// Split at a world X, Y or Z coordinate. Return the low and high material respectively.
    pub fn split_at_coordinate(&self, index: usize, axis: usize, coordinate: f64) -> Result<[Model; 2]> {
        if axis >= 3 || !coordinate.is_finite() {
            return Err(refuse("STEP coordinate split requires axis 0..2 and a finite coordinate"));
        }
        split_placed_model(self.materialize(index)?, axis, coordinate)
    }

    /// Return a solid for each interval between ordered parallel cuts, including both end intervals.
    pub fn coordinate_layers(&self, index: usize, axis: usize, cuts: &[f64]) -> Result<Vec<Model>> {
        if axis >= 3 || cuts.len() > 256 || cuts.iter().any(|x| !x.is_finite())
            || cuts.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(refuse("STEP layers require an axis and up to 256 strictly increasing finite coordinates"));
        }
        let mut remaining = self.materialize(index)?;
        let mut layers = Vec::with_capacity(cuts.len() + 1);
        for &cut in cuts {
            if remaining.bodies.is_empty() {
                layers.push(Model::empty(remaining.tolerance_mm)?);
            } else {
                let [low, high] = split_placed_model(remaining, axis, cut)?;
                layers.push(low);
                remaining = high;
            }
        }
        layers.push(remaining);
        Ok(layers)
    }

    /// Compare two placed versions of a solid, preserving both directions of change.
    pub fn material_delta(&self, before: usize, after: usize) -> Result<StepMaterialDelta> {
        let before = self.materialize(before)?;
        let after = self.materialize(after)?;
        StepMaterialDelta::between(&before, &after)
    }

    /// Fuse the selected occurrences in assembly coordinates, retaining disjoint material.
    /// Repeated indices select the same material once.
    pub fn fuse_occurrences(&self, selection: &[usize]) -> Result<Model> {
        if selection.is_empty() || selection.len() > super::super::MAX_COMBINED_OCCURRENCES
            || selection.iter().any(|&index| index >= self.occurrences.len()) {
            return Err(refuse("STEP fusion requires 1 to 256 valid occurrence indices"));
        }
        let mut fused = self.materialize(selection[0])?;
        let mut used = vec![false; self.occurrences.len()];
        used[selection[0]] = true;
        for &index in &selection[1..] {
            if !used[index] {
                fused = brep_core::boolean(&fused, &self.materialize(index)?, "union")?;
                used[index] = true;
            }
        }
        Ok(fused)
    }

    /// Compare a stock blank with the combined material of a layout of finished parts.
    /// Added material is missing from the blank; removed material is machining allowance.
    pub fn stock_layout_delta(&self, stock: usize, parts: &[usize]) -> Result<StepMaterialDelta> {
        let blank = self.materialize(stock)?;
        let required = self.fuse_occurrences(parts)?;
        StepMaterialDelta::between(&blank, &required)
    }

    /// Cut a placed stock solid with the selected occurrences, in assembly coordinates.
    /// Duplicate cutters are applied once. The shared source assembly stays editable.
    pub fn cut_stock(&self, stock: usize, cutters: &[usize]) -> Result<Model> {
        if cutters.len() > super::super::MAX_COMBINED_OCCURRENCES || cutters.iter().any(|&i| i >= self.occurrences.len()) {
            return Err(refuse("STEP stock cutting requires at most 256 valid cutter occurrences"));
        }
        let mut remaining = self.materialize(stock)?;
        let mut applied = vec![false; self.occurrences.len()];
        for &index in cutters {
            if remaining.bodies.is_empty() { break; }
            if !applied[index] {
                remaining = brep_core::boolean(&remaining, &self.materialize(index)?, "difference")?;
                applied[index] = true;
            }
        }
        Ok(remaining)
    }

    /// Bound the distance between the filled materials of two placed
    /// occurrences, retaining unresolved solid and containment diagnostics.
    pub fn occurrence_clearance(
        &self,
        pair: [usize; 2],
        tolerance_mm: f64,
        tolerance_uv: f64,
        limits: brep_core::solid_distance::Limits,
    ) -> Result<brep_core::solid_distance::Report> {
        let first = self.materialize(pair[0])?;
        let second = self.materialize(pair[1])?;
        brep_core::solid_distance::distance(&first, &second, tolerance_mm, tolerance_uv, limits)
    }

    /// Bound the smallest material clearance without evaluating pairs whose
    /// box separation is already larger than the best measured upper bound.
    /// None indicates an assembly with fewer than two occurrences.
    pub fn minimum_clearance(
        &self,
        tolerance_mm: f64,
        tolerance_uv: f64,
        limits: brep_core::solid_distance::Limits,
        max_pairs: usize,
    ) -> Result<Option<StepMinimumClearance>> {
        self.minimum_clearance_filtered(tolerance_mm, tolerance_uv, limits, max_pairs, |a, b| Some([a, b]))
    }

    /// Bound the smallest clearance across two disjoint groups, retaining the left/right pair identity.
    pub fn minimum_clearance_between(&self, left: &[usize], right: &[usize],
        tolerance_mm: f64, tolerance_uv: f64, limits: brep_core::solid_distance::Limits,
        max_pairs: usize) -> Result<StepMinimumClearance> {
        let sides = self.selection_sides(left, right)?;
        self.minimum_clearance_filtered(tolerance_mm, tolerance_uv, limits, max_pairs, |a, b| {
            match (sides[a], sides[b]) {
                (1, 2) => Some([a, b]),
                (2, 1) => Some([b, a]),
                _ => None,
            }
        })?.ok_or_else(|| refuse("STEP interface requires a cross-group pair"))
    }

    fn minimum_clearance_filtered(&self, tolerance_mm: f64, tolerance_uv: f64,
        limits: brep_core::solid_distance::Limits, max_pairs: usize,
        select: impl Fn(usize, usize) -> Option<[usize; 2]>) -> Result<Option<StepMinimumClearance>> {
        if !tolerance_mm.is_finite() || tolerance_mm <= 0.
            || !tolerance_uv.is_finite() || tolerance_uv <= 0.
        {
            return Err(refuse("STEP clearance requires positive finite tolerances"));
        }
        let bounds = self.occurrence_bounds()?;
        let mut pairs = Vec::new();
        for (first, a) in bounds.iter().enumerate() {
            for (second, b) in bounds.iter().enumerate().skip(first + 1) {
                let Some(pair) = select(first, second) else { continue; };
                let lower = box_distance_squared_lower(a, b).sqrt().next_down().max(0.);
                pairs.push((pair, lower));
            }
        }
        if pairs.is_empty() {
            return Ok(None);
        }
        pairs.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut result = StepMinimumClearance {
            lower_bound_mm: f64::INFINITY,
            upper_bound_mm: None,
            upper_bound_pair: None,
            checked_pairs: 0,
            converged: false,
            pair_errors: Vec::new(),
        };
        for (pair, box_lower) in pairs {
            if result.upper_bound_mm.is_some_and(|upper| box_lower > upper) {
                break;
            }
            if result.checked_pairs == max_pairs {
                result.lower_bound_mm = result.lower_bound_mm.min(box_lower);
                break;
            }
            result.checked_pairs += 1;
            let mut pair_lower = box_lower;
            match self.occurrence_clearance(pair, tolerance_mm, tolerance_uv, limits) {
                Ok(report) => {
                    if let Some([lower, upper]) = report.distance_interval_mm {
                        pair_lower = pair_lower.max(lower);
                        if upper.is_finite() && result.upper_bound_mm.is_none_or(|best| upper < best) {
                            result.upper_bound_mm = Some(upper);
                            result.upper_bound_pair = Some(pair);
                        }
                    }
                }
                Err(error) => result.pair_errors.push((pair, error)),
            }
            result.lower_bound_mm = result.lower_bound_mm.min(pair_lower);
        }
        result.converged = result.upper_bound_mm.is_some_and(|upper| {
            upper == result.lower_bound_mm
                || (upper - result.lower_bound_mm).next_up() <= tolerance_mm
        });
        Ok(Some(result))
    }

    /// Check neighboring pairs against a minimum clearance in millimetres.
    /// Pairs absent from the report are excluded conservatively by their boxes.
    /// An unresolved measurement or pair error is retained, not treated as a pass.
    pub fn check_clearances(
        &self,
        minimum_mm: f64,
        tolerance_mm: f64,
        tolerance_uv: f64,
        limits: brep_core::solid_distance::Limits,
        max_pairs: usize,
    ) -> Result<Vec<([usize; 2], Result<StepClearanceCheck>)>> {
        let pairs = self.proximity_candidates(minimum_mm)?;
        if pairs.len() > max_pairs {
            return Err(refuse("STEP assembly clearance candidate budget exceeded"));
        }
        self.measure_clearance_pairs(pairs, minimum_mm, tolerance_mm, tolerance_uv, limits)
    }

    /// Measure candidate clearances across a selected assembly interface.
    pub fn clearances_between(&self, left: &[usize], right: &[usize], minimum_mm: f64,
        tolerance_mm: f64, tolerance_uv: f64, limits: brep_core::solid_distance::Limits, max_pairs: usize)
        -> Result<Vec<([usize; 2], Result<StepClearanceCheck>)>> {
        let pairs = self.cross_group_candidates(left, right, minimum_mm, max_pairs)?;
        self.measure_clearance_pairs(pairs, minimum_mm, tolerance_mm, tolerance_uv, limits)
    }

    fn measure_clearance_pairs(&self, pairs: Vec<[usize; 2]>, minimum_mm: f64,
        tolerance_mm: f64, tolerance_uv: f64, limits: brep_core::solid_distance::Limits)
        -> Result<Vec<([usize; 2], Result<StepClearanceCheck>)>> {
        if !tolerance_mm.is_finite() || tolerance_mm <= 0.
            || !tolerance_uv.is_finite() || tolerance_uv <= 0.
        {
            return Err(refuse("STEP clearance requires positive finite tolerances"));
        }
        Ok(pairs.into_iter().map(|pair| {
            let checked = self.occurrence_clearance(pair, tolerance_mm, tolerance_uv, limits)
                .map(|measurement| {
                    let status = match measurement.distance_interval_mm {
                        Some([lower, _]) if lower >= minimum_mm => StepClearanceStatus::MeetsMinimum,
                        Some([_, upper]) if upper < minimum_mm => StepClearanceStatus::BelowMinimum,
                        _ => StepClearanceStatus::Unresolved,
                    };
                    StepClearanceCheck { status, measurement }
                });
            (pair, checked)
        }).collect())
    }

    /// Check overlapping occurrence boxes for common material. Each result
    /// retains the pair indices and any diagnostic from materialization or CSG.
    /// If there are more candidates than allowed, no CSG work is performed.
    pub fn check_interferences(&self, max_pairs: usize) -> Result<Vec<([usize; 2], Result<bool>)>> {
        let pairs = self.interference_candidates(max_pairs)?;
        Ok(pairs.into_iter().map(|[first, second]| {
            let result = self.intersect_occurrences(first, second)
                .map(|common| !common.bodies.is_empty());
            ([first, second], result)
        }).collect())
    }

    /// Recover pairwise common solids and their integrated mass properties in assembly coordinates.
    /// Touch-only pairs are omitted. Each unresolved candidate retains its diagnostic.
    pub fn interference_regions(&self, max_pairs: usize, relative_tolerance: f64, max_evaluations: usize)
        -> Result<Vec<([usize; 2], Result<(Model, brep_core::analysis::MassProperties)>)>> {
        if !(1e-10..=1e-3).contains(&relative_tolerance) || !(100..=2_000_000).contains(&max_evaluations) {
            return Err(refuse("STEP interference measurement options outside mass integration limits"));
        }
        let pairs = self.interference_candidates(max_pairs)?;
        let mut regions = Vec::new();
        for [first, second] in pairs {
            let region = match self.intersect_occurrences(first, second) {
                Ok(common) if common.bodies.is_empty() => continue,
                Ok(common) => brep_core::analysis::mass_properties(&common, relative_tolerance, max_evaluations)
                    .map(|properties| (common, properties)),
                Err(error) => Err(error),
            };
            regions.push(([first, second], region));
        }
        Ok(regions)
    }

    /// Connected groups of occurrences with positive-volume interference.
    /// Return deterministic groups ordered by first index, omitting isolated occurrences.
    /// An unresolved pair prevents claiming a complete partition.
    pub fn interference_groups(&self, max_pairs: usize) -> Result<Vec<Vec<usize>>> {
        let mut neighbors = vec![Vec::new(); self.occurrences.len()];
        for ([first, second], intersects) in self.check_interferences(max_pairs)? {
            if intersects? {
                neighbors[first].push(second);
                neighbors[second].push(first);
            }
        }
        let mut seen = vec![false; neighbors.len()];
        let mut groups = Vec::new();
        for start in 0..neighbors.len() {
            if seen[start] || neighbors[start].is_empty() { continue; }
            seen[start] = true;
            let mut pending = vec![start];
            let mut group = Vec::new();
            while let Some(current) = pending.pop() {
                group.push(current);
                for &next in &neighbors[current] {
                    if !seen[next] {
                        seen[next] = true;
                        pending.push(next);
                    }
                }
            }
            group.sort_unstable();
            groups.push(group);
        }
        Ok(groups)
    }

    /// Material occupied by at least two occurrences, with multiple overlaps counted once.
    /// Propagate an unresolved pair or union instead of returning a partial solid.
    pub fn interference_material(&self, max_pairs: usize) -> Result<Model> {
        let pairs = self.interference_candidates(max_pairs)?;
        let mut combined: Option<Model> = None;
        for [first, second] in pairs {
            let common = self.intersect_occurrences(first, second)?;
            if !common.bodies.is_empty() {
                combined = Some(match combined {
                    None => common,
                    Some(previous) => brep_core::boolean(&previous, &common, "union")?,
                });
            }
        }
        match combined {
            Some(model) => Ok(model),
            None => Model::empty(self.definitions.iter().map(|model| model.tolerance_mm)
                .fold(DEFAULT_STEP_TOLERANCE_MM, f64::max)),
        }
    }

    /// Check only cross-group contacts. Pair indices follow the left/right selection order.
    /// Return common material for positive overlaps and diagnostics for unresolved pairs.
    pub fn interferences_between(&self, left: &[usize], right: &[usize], max_pairs: usize)
        -> Result<Vec<([usize; 2], Result<Model>)>> {
        let pairs = self.cross_group_candidates(left, right, 0., max_pairs)?;
        let mut regions = Vec::new();
        for [a, b] in pairs {
            let result = self.intersect_occurrences(a, b);
            if !matches!(&result, Ok(model) if model.bodies.is_empty()) {
                regions.push(([a, b], result));
            }
        }
        Ok(regions)
    }

    fn selection_sides(&self, left: &[usize], right: &[usize]) -> Result<Vec<u8>> {
        let mut side = vec![0; self.occurrences.len()];
        for (members, label) in [(left, 1), (right, 2)] {
            if members.is_empty() || members.len() > side.len() {
                return Err(refuse("STEP groups require nonempty occurrence selections"));
            }
            for &index in members {
                let slot = side.get_mut(index).ok_or_else(|| refuse("STEP group index out of range"))?;
                if *slot != 0 { return Err(refuse("STEP selections must be distinct and disjoint")); }
                *slot = label;
            }
        }
        Ok(side)
    }

    fn cross_group_candidates(&self, left: &[usize], right: &[usize], distance: f64, max_pairs: usize)
        -> Result<Vec<[usize; 2]>> {
        let side = self.selection_sides(left, right)?;
        let pairs: Vec<_> = self.proximity_candidates(distance)?.into_iter().filter_map(|[a, b]| {
            match (side[a], side[b]) {
                (1, 2) => Some([a, b]),
                (2, 1) => Some([b, a]),
                _ => None,
            }
        }).collect();
        if pairs.len() > max_pairs { return Err(refuse("STEP cross-group candidate budget exceeded")); }
        Ok(pairs)
    }

    fn interference_candidates(&self, max_pairs: usize) -> Result<Vec<[usize; 2]>> {
        let pairs = self.proximity_candidates(0.)?;
        if pairs.len() > max_pairs {
            return Err(refuse("STEP assembly interference candidate budget exceeded"));
        }
        Ok(pairs)
    }
}
fn split_placed_model(model: Model, axis: usize, coordinate: f64) -> Result<[Model; 2]> {
    let [min, max] = definition_control_bounds(&model);
    let tolerance = model.tolerance_mm;
    let empty = || Model::empty(tolerance);
    if coordinate <= min[axis] { return Ok([empty()?, model]); }
    if coordinate >= max[axis] { return Ok([model, empty()?]); }
    // Pad every artificial face outside the complete positive-weight control hull.
    let margin = (0..3).map(|i| max[i] - min[i]).fold(model.tolerance_mm, f64::max);
    let lo = min.map(|v| (v - margin).next_down());
    let mut hi = max.map(|v| (v + margin).next_up());
    hi[axis] = coordinate;
    if lo.iter().chain(&hi).any(|v| !v.is_finite()) {
        return Err(refuse("STEP coordinate split exceeds finite bounds"));
    }
    let clip = brep_core::cuboid(lo, hi)?;
    Ok([brep_core::boolean(&model, &clip, "intersection")?,
        brep_core::boolean(&model, &clip, "difference")?])
}

fn box_distance_squared_lower(a: &[[f64; 3]; 2], b: &[[f64; 3]; 2]) -> f64 {
    let mut squared = 0.;
    for axis in 0..3 {
        let gap = (b[0][axis] - a[1][axis]).max(a[0][axis] - b[1][axis])
            .next_down().max(0.);
        squared = (squared + (gap * gap).next_down().max(0.)).next_down().max(0.);
    }
    squared
}
