use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralMaterialPathComponent {
    /// Closed interval in span-index-plus-local-parameter coordinates.
    pub parameters: [Q; 2],
    /// Exact vertices in millimeters. A point-only component has one vertex.
    pub points_mm: Vec<[Q; 3]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralMaterialPathComponents {
    pub components: Vec<PolyhedralMaterialPathComponent>,
    pub exact_work: u64,
}

/// Reconstruct closed material portions as exact spatial polylines in path
/// order. Components are connected in the input parameter domain.
pub fn exact_polyhedral_material_path_components(
    solid: &QualifiedClosedSolid,
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralMaterialPathComponents> {
    let clip = exact_polyhedral_path_material_clip(solid, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - clip.exact_work;
    let mut components: Vec<PolyhedralMaterialPathComponent> = Vec::new();
    for (span, (pair, intervals)) in points_mm.windows(2).zip(clip.span_intervals).enumerate() {
        spend(&mut remaining, 4)?;
        let origin = Q::from_integer(span.into());
        let direction: [Q; 3] = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        let evaluate = |t: &Q| std::array::from_fn(|i| &pair[0][i] + t * &direction[i]);
        for [lo, hi] in intervals {
            spend(&mut remaining, 16)?;
            let parameters = [&origin + &lo, &origin + &hi];
            let end = evaluate(&hi);
            if let Some(component) = components.last_mut()
                && component.parameters[1] == parameters[0]
            {
                component.parameters[1] = parameters[1].clone();
                if component.points_mm.last() != Some(&end) {
                    component.points_mm.push(end);
                }
            } else {
                let start = evaluate(&lo);
                let points_mm = if start == end {
                    vec![start]
                } else {
                    vec![start, end]
                };
                components.push(PolyhedralMaterialPathComponent {
                    parameters,
                    points_mm,
                });
            }
        }
    }
    Ok(ExactPolyhedralMaterialPathComponents {
        components,
        exact_work: max_exact_work - remaining,
    })
}

/// Clip a spatial polyline to the closed material shared by all input solids.
/// Touching solids can yield point-only or boundary-only intervals.
pub fn exact_polyhedral_path_common_material_clip(
    solids: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathMaterialClip> {
    let Some((first, rest)) = solids.split_first() else {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Material intersection requires at least one solid",
        ));
    };
    let mut intersection = exact_polyhedral_path_material_clip(first, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - intersection.exact_work;
    for solid in rest {
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let clip = exact_polyhedral_path_material_clip(solid, points_mm, remaining)?;
        remaining -= clip.exact_work;
        for (shared, next) in intersection
            .span_intervals
            .iter_mut()
            .zip(clip.span_intervals)
        {
            spend(&mut remaining, 1)?;
            *shared = intersect_closed_intervals(shared, &next, &mut remaining)?;
        }
    }
    intersection.exact_work = max_exact_work - remaining;
    Ok(intersection)
}

pub(super) fn intersect_closed_intervals(
    first: &[[Q; 2]],
    second: &[[Q; 2]],
    remaining: &mut u64,
) -> Result<Vec<[Q; 2]>> {
    let mut overlap = Vec::new();
    let mut left = first.iter().peekable();
    let mut right = second.iter().peekable();
    while let (Some([a_lo, a_hi]), Some([b_lo, b_hi])) =
        (left.peek().copied(), right.peek().copied())
    {
        spend(remaining, 8)?;
        let lo = a_lo.max(b_lo);
        let hi = a_hi.min(b_hi);
        if lo <= hi {
            overlap.push([lo.clone(), hi.clone()]);
        }
        match a_hi.cmp(b_hi) {
            std::cmp::Ordering::Less => {
                left.next();
            }
            std::cmp::Ordering::Greater => {
                right.next();
            }
            std::cmp::Ordering::Equal => {
                left.next();
                right.next();
            }
        }
    }
    Ok(overlap)
}

/// Clip to the union of the closed material of all input solids.
/// Closed intervals that meet at a shared path parameter are merged.
pub fn exact_polyhedral_path_union_material_clip(
    solids: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathMaterialClip> {
    let Some((first, rest)) = solids.split_first() else {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Material union requires at least one solid",
        ));
    };
    let mut union = exact_polyhedral_path_material_clip(first, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - union.exact_work;
    for solid in rest {
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let clip = exact_polyhedral_path_material_clip(solid, points_mm, remaining)?;
        remaining -= clip.exact_work;
        for (combined, next) in union.span_intervals.iter_mut().zip(clip.span_intervals) {
            spend(&mut remaining, 1 + next.len() as u64)?;
            combined.extend(next);
        }
    }
    if !rest.is_empty() {
        for combined in &mut union.span_intervals {
            *combined = merge_closed_intervals(std::mem::take(combined), &mut remaining)?;
        }
    }
    union.exact_work = max_exact_work - remaining;
    Ok(union)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathDifferenceInterval {
    pub parameters: [Q; 2],
    /// Whether the start and end parameters belong to the difference.
    pub endpoints_included: [bool; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathMaterialDifference {
    /// Ordered intervals of remaining material for each local span.
    pub span_intervals: Vec<Vec<PolyhedralPathDifferenceInterval>>,
    pub exact_work: u64,
}

/// Remove points belonging to any cutter's closed material from the stock's
/// closed material along a polyline. An empty cutter list retains all stock.
pub fn exact_polyhedral_path_material_difference(
    stock: &QualifiedClosedSolid,
    cutters: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathMaterialDifference> {
    let stock = exact_polyhedral_path_material_clip(stock, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - stock.exact_work;
    let removed = if cutters.is_empty() {
        vec![Vec::new(); stock.span_intervals.len()]
    } else {
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let clip = exact_polyhedral_path_union_material_clip(cutters, points_mm, remaining)?;
        remaining -= clip.exact_work;
        clip.span_intervals
    };
    let mut span_intervals = Vec::with_capacity(stock.span_intervals.len());
    for (stock, removed) in stock.span_intervals.into_iter().zip(removed) {
        spend(&mut remaining, 4)?;
        let mut kept = Vec::new();
        let mut cuts = removed.into_iter().peekable();
        'stock: for [lo, hi] in stock {
            spend(&mut remaining, 4)?;
            let mut start = lo;
            let mut include_start = true;
            while let Some([cut_lo, cut_hi]) = cuts.peek() {
                spend(&mut remaining, 8)?;
                if cut_lo > &hi {
                    break;
                }
                if cut_hi < &start {
                    cuts.next();
                    continue;
                }
                if &start < cut_lo {
                    kept.push(PolyhedralPathDifferenceInterval {
                        parameters: [start, cut_lo.clone()],
                        endpoints_included: [include_start, false],
                    });
                }
                if cut_hi >= &hi {
                    continue 'stock;
                }
                start = cut_hi.clone();
                include_start = false;
                cuts.next();
            }
            kept.push(PolyhedralPathDifferenceInterval {
                parameters: [start, hi],
                endpoints_included: [include_start, true],
            });
        }
        span_intervals.push(kept);
    }
    Ok(ExactPolyhedralPathMaterialDifference {
        span_intervals,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathCoveragePart {
    pub parameters: [Q; 2],
    pub endpoints_included: [bool; 2],
    /// Sorted indices into the input solid list, possibly empty.
    pub solids: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathCoverage {
    /// Ordered, disjoint parts covering the full parameter domain of each span.
    pub spans: Vec<Vec<PolyhedralPathCoveragePart>>,
    pub exact_work: u64,
}

/// Partition a path by which solids contain each point in their closed
/// material. Shared boundary points can have a different membership from
/// both adjacent open intervals.
pub fn exact_polyhedral_path_coverage(
    solids: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathCoverage> {
    use std::collections::BTreeSet;

    if solids.is_empty() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Path coverage requires at least one solid",
        ));
    }
    let mut remaining = max_exact_work;
    let mut spans = Vec::new();
    for (index, solid) in solids.iter().enumerate() {
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let clip = exact_polyhedral_path_material_clip(solid, points_mm, remaining)?;
        remaining -= clip.exact_work;
        spans.resize_with(
            clip.span_intervals.len(),
            BTreeMap::<Q, [Vec<usize>; 2]>::new,
        );
        for (events, intervals) in spans.iter_mut().zip(clip.span_intervals) {
            spend(&mut remaining, 1)?;
            for [lo, hi] in intervals {
                let depth = u64::from((events.len() + 2).ilog2()) + 1;
                spend(&mut remaining, 16 * depth)?;
                events.entry(lo).or_default()[0].push(index);
                events.entry(hi).or_default()[1].push(index);
            }
        }
    }

    let mut coverage = Vec::with_capacity(spans.len());
    for mut events in spans {
        let depth = u64::from((events.len() + 2).ilog2()) + 1;
        spend(&mut remaining, 16 * depth)?;
        events.entry(Q::zero()).or_default();
        events.entry(Q::one()).or_default();
        let mut active = BTreeSet::new();
        let mut parts = Vec::new();
        let mut previous = None;
        let active_depth = u64::from(solids.len().ilog2()) + 1;
        for (at, [starts, ends]) in events {
            if let Some(lo) = previous {
                spend(&mut remaining, 4 + active.len() as u64)?;
                append_coverage_part(&mut parts, [lo, at.clone()], [false, false], &active);
            }
            spend(
                &mut remaining,
                active_depth.saturating_mul((starts.len() + ends.len()) as u64),
            )?;
            active.extend(starts);
            spend(&mut remaining, 4 + active.len() as u64)?;
            append_coverage_part(&mut parts, [at.clone(), at.clone()], [true, true], &active);
            for index in ends {
                active.remove(&index);
            }
            previous = Some(at);
        }
        coverage.push(parts);
    }
    Ok(ExactPolyhedralPathCoverage {
        spans: coverage,
        exact_work: max_exact_work - remaining,
    })
}

fn append_coverage_part(
    parts: &mut Vec<PolyhedralPathCoveragePart>,
    parameters: [Q; 2],
    endpoints_included: [bool; 2],
    active: &std::collections::BTreeSet<usize>,
) {
    if let Some(last) = parts.last_mut()
        && last.solids.iter().eq(active)
    {
        if parameters[1] > last.parameters[1] {
            last.endpoints_included[1] = endpoints_included[1];
            last.parameters[1] = parameters[1].clone();
        } else {
            last.endpoints_included[1] |= endpoints_included[1];
        }
    } else {
        parts.push(PolyhedralPathCoveragePart {
            parameters,
            endpoints_included,
            solids: active.iter().copied().collect(),
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathCoverageLength {
    pub solid_count: usize,
    /// Inclusive bounds in millimeters for the distance with this count.
    pub length_bounds_mm: [Q; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedPolyhedralPathCoverageLengths {
    /// Counts with positive traveled length in ascending order. Zero counts
    /// describe free travel. Isolated contacts contribute no distance.
    pub lengths: Vec<PolyhedralPathCoverageLength>,
    pub exact_work: u64,
}

/// Enclose traveled length by the number of solids containing each path
/// point in their closed material. The tolerance applies to each count.
pub fn bounded_polyhedral_path_coverage_lengths(
    solids: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    tolerance_mm: f64,
    max_exact_work: u64,
) -> Result<BoundedPolyhedralPathCoverageLengths> {
    let tolerance = enclosure_width(tolerance_mm)?;
    let coverage = exact_polyhedral_path_coverage(solids, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - coverage.exact_work;
    let map_cost = 8 * (u64::from(solids.len().ilog2()) + 1);
    let mut squares: BTreeMap<usize, Vec<Q>> = BTreeMap::new();
    for (pair, parts) in points_mm.windows(2).zip(coverage.spans) {
        spend(&mut remaining, 12)?;
        let direction = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        let length_squared = dot(&direction, &direction);
        if length_squared.is_zero() {
            continue;
        }
        let mut fractions = BTreeMap::<usize, Q>::new();
        for part in parts {
            spend(&mut remaining, 4)?;
            let [lo, hi] = part.parameters;
            if lo < hi {
                spend(&mut remaining, map_cost)?;
                *fractions.entry(part.solids.len()).or_default() += hi - lo;
            }
        }
        for (solid_count, fraction) in fractions {
            spend(&mut remaining, map_cost)?;
            squares
                .entry(solid_count)
                .or_default()
                .push(fraction.pow(2) * &length_squared);
        }
    }
    let mut lengths = Vec::with_capacity(squares.len());
    for (solid_count, terms) in squares {
        lengths.push(PolyhedralPathCoverageLength {
            solid_count,
            length_bounds_mm: bound_root_sum(terms, tolerance.clone(), &mut remaining)?,
        });
    }
    Ok(BoundedPolyhedralPathCoverageLengths {
        lengths,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolyhedralPathCoverageComponent {
    /// Global endpoints in span-index-plus-local-parameter coordinates.
    pub parameters: [Q; 2],
    pub endpoints_included: [bool; 2],
    /// Exact vertices of the component closure, including excluded ends.
    pub points_mm: Vec<[Q; 3]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactPolyhedralPathCoverageComponents {
    pub components: Vec<PolyhedralPathCoverageComponent>,
    pub exact_work: u64,
}

/// Reconstruct connected path components whose closed material coverage
/// count falls in the inclusive range. Connectivity uses path parameters.
pub fn exact_polyhedral_path_coverage_components(
    solids: &[&QualifiedClosedSolid],
    points_mm: &[[Q; 3]],
    count: std::ops::RangeInclusive<usize>,
    max_exact_work: u64,
) -> Result<ExactPolyhedralPathCoverageComponents> {
    if count.is_empty() || *count.end() > solids.len() {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Coverage count range must be within the solid count",
        ));
    }
    let coverage = exact_polyhedral_path_coverage(solids, points_mm, max_exact_work)?;
    let mut remaining = max_exact_work - coverage.exact_work;
    let mut components: Vec<PolyhedralPathCoverageComponent> = Vec::new();
    for (span, (pair, parts)) in points_mm.windows(2).zip(coverage.spans).enumerate() {
        spend(&mut remaining, 4)?;
        let origin = Q::from_integer(span.into());
        let direction: [Q; 3] = std::array::from_fn(|i| &pair[1][i] - &pair[0][i]);
        let evaluate = |t: &Q| std::array::from_fn(|i| &pair[0][i] + t * &direction[i]);
        for part in parts {
            spend(&mut remaining, 2)?;
            if !count.contains(&part.solids.len()) {
                continue;
            }
            spend(&mut remaining, 16)?;
            let [lo, hi] = part.parameters;
            let parameters = [&origin + &lo, &origin + &hi];
            let [include_start, include_end] = part.endpoints_included;
            let end = evaluate(&hi);
            if let Some(component) = components.last_mut()
                && component.parameters[1] == parameters[0]
                && (component.endpoints_included[1] || include_start)
            {
                component.endpoints_included[1] = include_end
                    || (component.parameters[1] == parameters[1]
                        && component.endpoints_included[1]);
                component.parameters[1] = parameters[1].clone();
                if component.points_mm.last() != Some(&end) {
                    component.points_mm.push(end);
                }
            } else {
                let start = evaluate(&lo);
                let points_mm = if start == end {
                    vec![start]
                } else {
                    vec![start, end]
                };
                components.push(PolyhedralPathCoverageComponent {
                    parameters,
                    endpoints_included: part.endpoints_included,
                    points_mm,
                });
            }
        }
    }
    Ok(ExactPolyhedralPathCoverageComponents {
        components,
        exact_work: max_exact_work - remaining,
    })
}
