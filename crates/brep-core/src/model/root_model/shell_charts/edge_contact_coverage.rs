use super::*;

impl QualifiedRootShellCharts {
    /// Prove that the complete SS census for a pair of distinct carriers is
    /// covered by shared edges of these faces. The census must cover both
    /// natural surfaces. Each leaf must be excluded by the trims or covered by shared edges.
    pub fn qualify_shared_edge_contacts(
        &self,
        faces: [usize; 2],
        coverage: &ss::QualifiedQuotientCoverage,
    ) -> Result<()> {
        let topology = self.source.topology();
        let [a, b] = faces.map(|index| topology.faces.get(index));
        let (Some(a), Some(b)) = (a, b) else {
            return Err(unproved("Missing root shell contact face"));
        };
        if faces[0] == faces[1] || a.surface == b.surface || !coverage.covers_entire_surfaces() {
            return Err(unproved(
                "Shared edge contact requires distinct carriers and complete SS coverage",
            ));
        }
        let sources = coverage.fibers()[0].source();
        if sources.first() != &a.surface || sources.second() != &b.surface {
            return Err(unproved("Shared edge contact census has foreign carriers"));
        }
        let edges = |face: &brep_topology::Face<Surface>, support| {
            std::iter::once(face.outer)
                .chain(face.holes.iter().copied())
                .flat_map(|id| &topology.loops[id].coedges)
                .filter(|c| c.pcurve.support == support)
                .map(|c| c.edge)
                .collect::<std::collections::BTreeSet<_>>()
        };
        let first = edges(a, 0);
        let second = edges(b, 1);
        let shared: Vec<_> = first
            .intersection(&second)
            .map(|&id| &topology.edges[id].curve)
            .collect();
        if shared.is_empty() {
            return Err(unproved("SS census has no shared shell edges"));
        }
        let pass = winding::WindingCache::new(&self.source);
        let mut refinement_cells = 4096;
        let projected_clocks = std::sync::OnceLock::new();
        for (chart, mut root) in coverage.root_enclosures()? {
            let fiber = &coverage.fibers()[chart];
            let free = fiber_axis_index(fiber.free_axis());
            let periods = [
                winding::face_periods(&a.surface),
                winding::face_periods(&b.surface),
            ];
            let periodic = [
                a.surface.periodic_u,
                a.surface.periodic_v,
                b.surface.periodic_u,
                b.surface.periodic_v,
            ];
            let face_bounds = [self.bounds[faces[0]], self.bounds[faces[1]]];
            let face_periods =
                std::array::from_fn(|axis| periodic[axis].then_some(&periods[axis / 2][axis % 2]));
            if !clip_contact_to_face_bounds(&mut root, face_bounds, face_periods)? {
                continue;
            }
            let clocks =
                intersect_clock_images(root[free], fiber.domain()[free], face_periods[free])?;
            let mut intervals = Vec::new();
            for edge in &shared {
                if edge.curve().matches_quotient_fiber(fiber)? {
                    let (low, high) = if edge.forward() {
                        (edge.start(), edge.end())
                    } else {
                        (edge.end(), edge.start())
                    };
                    intervals.push([
                        low.parameter_bounds()[1].clone(),
                        high.parameter_bounds()[0].clone(),
                    ]);
                }
            }
            if !clocks.is_empty()
                && clocks
                    .into_iter()
                    .all(|clock| covers_clock(intervals.clone(), clock))
            {
                continue;
            }
            let window = root.map(|bounds| {
                bounds.map(|value| num_rational::BigRational::from_float(value).unwrap())
            });
            let native_intervals = if periodic.into_iter().any(|axis| axis) {
                Vec::new()
            } else {
                intervals
            };
            if covers_contact_window(
                &shared,
                sources,
                free,
                window,
                native_intervals,
                face_periods,
            ) {
                continue;
            }
            // Roots on the carriers can lie outside the actual trimmed faces.
            let outside_trim = |window: [[f64; 2]; 4]| {
                faces.into_iter().enumerate().any(|(side, face)| {
                    let query = [window[side * 2], window[side * 2 + 1]];
                    self.trim_domain(face).classify_box(query, Some(&pass)).is_ok_and(|region| {
                        matches!(
                            region,
                            RootFaceRegion::OutsideOuter | RootFaceRegion::ExcludedByHoles(_)
                        )
                    })
                })
            };
            if !outside_trim(root)
                && (periodic.into_iter().any(|axis| axis)
                    || !refine_contact_clock(
                        &shared, fiber, root, &mut refinement_cells, &projected_clocks, outside_trim,
                    )?)
            {
                return Err(unproved(&format!(
                    "SS census leaf is not fully covered by shared shell edges for faces {faces:?}, chart {chart}, root window {root:?}"
                )));
            }
        }
        Ok(())
    }
}

pub(super) type ExactClock = [num_rational::BigRational; 2];

/// A census cell can straddle several edge charts even if every physical
/// root belongs to the wire. Contract and subdivide in original coordinates.
pub(super) fn refine_contact_clock(
    shared: &[&ss::OriginalSsRootEdge],
    fiber: &ss::QualifiedQuotientFiber,
    root: [[f64; 2]; 4],
    remaining: &mut usize,
    projected_clocks: &std::sync::OnceLock<Vec<Option<ExactClock>>>,
    outside_trim: impl Fn([[f64; 2]; 4]) -> bool,
) -> Result<bool> {
    // A RootImage leaf need only enclose roots in the referenced chart.
    // A new contraction can exclude roots only after the entire candidate
    // window is known to belong to that chart.
    if !fiber.contains_original_box(root)? {
        return Ok(false);
    }
    let shared_clocks = projected_clocks.get_or_init(|| {
        shared.iter().map(|edge| edge.original_inner_clock_with_projection().ok()).collect()
    });
    // Split at exact edge-clock and graph-domain boundaries before using
    // midpoints, so the covered side can be checked as a whole.
    use num_traits::ToPrimitive;
    let mut cuts: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::new());
    for (edge, clock) in shared.iter().zip(shared_clocks) {
        let Ok(mut domain) = edge.curve().original_graph_domain() else {
            continue;
        };
        if let Some(clock) = clock {
            let axis = fiber_axis_index(edge.curve().free_axis());
            domain[axis] = intersect_exact_clock(&domain[axis], clock);
        }
        if (0..4).any(|axis| {
            let root = root[axis].map(|value| num_rational::BigRational::from_float(value).unwrap());
            domain[axis][0] > domain[axis][1]
                || domain[axis][1] < root[0] || root[1] < domain[axis][0]
        }) {
            continue;
        }
        for (axis, bounds) in domain.iter().enumerate() {
            for bound in bounds {
                if let Some(value) = bound.to_f64()
                    && num_rational::BigRational::from_float(value).as_ref() == Some(bound)
                    && root[axis][0] < value && value < root[axis][1]
                {
                    cuts[axis].push(value);
                }
            }
        }
    }
    let free = fiber_axis_index(fiber.free_axis());
    let mut pending = vec![(root, 0)];
    'cells: while let Some((mut window, depth)) = pending.pop() {
        if let Ok(Some(corners)) = ss::shared_frame_graph_contact_corners(fiber.source(), window)
            && corners.into_iter().all(|corner| {
                covers_contact_window_with_clocks(
                    shared, fiber.source(), free,
                    corner.map(|value| [value.clone(), value]),
                    Vec::new(), [None; 4], Some(shared_clocks),
                )
            })
        {
            continue;
        }
        // Each operator encloses all roots of its input box, even when
        // its chosen free coordinate cannot prove uniform existence.
        for axis in [
            fiber.free_axis(),
            ss::FiberAxis::FirstU,
            ss::FiberAxis::FirstV,
            ss::FiberAxis::SecondU,
            ss::FiberAxis::SecondV,
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(index, axis)| (index == 0 || axis != fiber.free_axis()).then_some(axis))
        {
            if *remaining == 0 {
                return Ok(false);
            }
            *remaining -= 1;
            let narrowed = fiber.source().certify_quotient(window, axis, Default::default())?;
            let report = narrowed.report();
            if report.status == ss::FiberStatus::Excluded {
                continue 'cells;
            }
            if let Some(image) = report.root_image {
                let axis = fiber_axis_index(axis);
                for (dependent, enclosure) in (0..4).filter(|&k| k != axis).zip(image) {
                    window[dependent][0] = window[dependent][0].max(enclosure[0]);
                    window[dependent][1] = window[dependent][1].min(enclosure[1]);
                }
            }
            if window.iter().any(|bounds| bounds[0] > bounds[1])
                || covers_contact_window_with_clocks(
                    shared,
                    fiber.source(),
                    free,
                    window.map(|bounds| {
                        bounds.map(|value| num_rational::BigRational::from_float(value).unwrap())
                    }),
                    Vec::new(),
                    [None; 4],
                    Some(shared_clocks),
                )
                || outside_trim(window)
            {
                continue 'cells;
            }
        }
        let widest = (0..4).fold(free, |widest, axis| {
            let width = |axis: usize| window[axis][1] - window[axis][0];
            if width(axis) > width(widest) {
                axis
            } else {
                widest
            }
        });
        let [lo, hi] = window[widest];
        let midpoint = lo * 0.5 + hi * 0.5;
        let (axis, split) = cuts.iter().enumerate().find_map(|(axis, cuts)| {
            let [lo, hi] = window[axis];
            cuts.iter().copied().find(|&cut| lo < cut && cut < hi)
                .map(|cut| (axis, cut))
        }).unwrap_or((widest, midpoint));
        if depth == 8 || !(window[axis][0] < split && split < window[axis][1]) {
            return Ok(false);
        }
        let mut upper = window;
        window[axis][1] = split;
        upper[axis][0] = split;
        pending.extend([(upper, depth + 1), (window, depth + 1)]);
    }
    Ok(true)
}

/// Clip a census leaf to the necessary UV bounds of both trimmed faces.
/// Periodic coordinates keep their original representatives for later replay.
pub(super) fn clip_contact_to_face_bounds(
    root: &mut [[f64; 2]; 4],
    faces: [[[f64; 2]; 2]; 2],
    periods: [Option<&num_rational::BigRational>; 4],
) -> Result<bool> {
    for (axis, bounds) in root.iter_mut().enumerate() {
        let face = faces[axis / 2][axis % 2];
        if let Some(period) = periods[axis] {
            if intersect_clock_images(*bounds, face, Some(period))?.is_empty() {
                return Ok(false);
            }
        } else {
            bounds[0] = bounds[0].max(face[0]);
            bounds[1] = bounds[1].min(face[1]);
            if bounds[0] > bounds[1] {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(super) fn intersect_clock_images(
    original: [f64; 2],
    chart: [f64; 2],
    period: Option<&num_rational::BigRational>,
) -> Result<Vec<ExactClock>> {
    use num_rational::BigRational;
    use num_traits::{ToPrimitive, Zero};

    let exact = |value| BigRational::from_float(value).unwrap();
    let [lo, hi] = original.map(exact);
    let [start, end] = chart.map(exact);
    let (first, last) = if let Some(period) = period {
        let offset = |value: BigRational| {
            value
                .to_integer()
                .to_i32()
                .ok_or_else(|| unproved("Shared census period offset overflow"))
        };
        (
            offset(((&start - &hi) / period).ceil())?,
            offset(((&end - &lo) / period).floor())?,
        )
    } else {
        (0, 0)
    };
    if i64::from(last) - i64::from(first) >= 4096 {
        return Err(unproved("Shared census period image budget exhausted"));
    }
    Ok((first..=last)
        .filter_map(|offset| {
            let shift = period.map_or_else(BigRational::zero, |period| {
                period * BigRational::from_integer(offset.into())
            });
            let low = (&lo + &shift).max(start.clone());
            let high = (&hi + shift).min(end.clone());
            (low <= high).then_some([low, high])
        })
        .collect())
}

pub(super) fn fiber_axis_index(axis: ss::FiberAxis) -> usize {
    match axis {
        ss::FiberAxis::FirstU => 0,
        ss::FiberAxis::FirstV => 1,
        ss::FiberAxis::SecondU => 2,
        ss::FiberAxis::SecondV => 3,
    }
}

pub(super) fn lift_contact_window(
    window: &[ExactClock; 4],
    domain: &[ExactClock; 4],
    periods: [Option<&num_rational::BigRational>; 4],
) -> Option<[ExactClock; 4]> {
    let mut lifted = window.clone();
    for (axis, period) in periods.into_iter().enumerate() {
        let [lo, hi] = &mut lifted[axis];
        let [start, end] = &domain[axis];
        if let Some(period) = period {
            let shift = ((start - &*lo) / period).ceil() * period;
            *lo += &shift;
            *hi += shift;
        }
        if &*lo < start || &*hi > end {
            return None;
        }
    }
    Some(lifted)
}

/// Return covered strips in the census clock and their lifts into the edge chart.
pub(super) fn contact_clock_strips(
    window: &ExactClock,
    clock: &ExactClock,
    period: Option<&num_rational::BigRational>,
) -> Vec<(ExactClock, num_rational::BigRational)> {
    use num_rational::BigRational;
    use num_traits::{ToPrimitive, Zero};

    let [lo, hi] = window;
    let [start, end] = clock;
    let (first, last) = if let Some(period) = period {
        let first = ((start - hi) / period).ceil().to_integer().to_i32();
        let last = ((end - lo) / period).floor().to_integer().to_i32();
        let (Some(first), Some(last)) = (first, last) else {
            return Vec::new();
        };
        (first, last)
    } else {
        (0, 0)
    };
    if i64::from(last) - i64::from(first) >= 4096 {
        return Vec::new();
    }
    (first..=last)
        .filter_map(|offset| {
            let shift = period.map_or_else(BigRational::zero, |value| {
                value * BigRational::from_integer(offset.into())
            });
            let low = lo.clone().max(start - &shift);
            let high = hi.clone().min(end - &shift);
            (low <= high).then_some(([low, high], shift))
        })
        .collect()
}

pub(super) fn covers_contact_window(
    shared: &[&ss::OriginalSsRootEdge],
    sources: &ss::FiberSources,
    free: usize,
    window: [ExactClock; 4],
    intervals: Vec<ExactClock>,
    periods: [Option<&num_rational::BigRational>; 4],
) -> bool {
    covers_contact_window_with_clocks(shared, sources, free, window, intervals, periods, None)
}

fn covers_contact_window_with_clocks(
    shared: &[&ss::OriginalSsRootEdge],
    sources: &ss::FiberSources,
    free: usize,
    window: [ExactClock; 4],
    intervals: Vec<ExactClock>,
    periods: [Option<&num_rational::BigRational>; 4],
    clocks: Option<&[Option<ExactClock>]>,
) -> bool {
    let mut by_axis: [Vec<ExactClock>; 4] = std::array::from_fn(|_| Vec::new());
    by_axis[free] = intervals;
    let mut patches = Vec::new();
    for (index, edge) in shared.iter().enumerate() {
        if edge.curve().source().first() != sources.first()
            || edge.curve().source().second() != sources.second()
        {
            continue;
        }
        let axis = fiber_axis_index(edge.curve().free_axis());
        let clock = clocks.map_or_else(
            || edge.original_inner_clock().ok(),
            |clocks| clocks[index].clone(),
        );
        let (Some(clock), Ok(mut domain)) = (
            clock,
            edge.curve().original_graph_domain(),
        ) else {
            continue;
        };
        // Fit the full dependent box, then clip and translate the edge clock.
        domain[axis] = window[axis].clone();
        let mut dependent_periods = periods;
        dependent_periods[axis] = None;
        let nonperiodic = periods.iter().all(Option::is_none);
        let mut lifted = if nonperiodic {
            std::array::from_fn(|k| intersect_exact_clock(&window[k], &domain[k]))
        } else {
            let Some(lifted) = lift_contact_window(&window, &domain, dependent_periods) else {
                continue;
            };
            lifted
        };
        if lifted.iter().any(|range| range[0] > range[1]) {
            continue;
        }
        for (overlap, shift) in contact_clock_strips(&window[axis], &clock, periods[axis]) {
            lifted[axis] = overlap.each_ref().map(|bound| bound + &shift);
            if edge.curve().qualify_graph_window(lifted.clone()).is_ok() {
                if !nonperiodic || (0..4).all(|k| k == axis || lifted[k] == window[k]) {
                    by_axis[axis].push(overlap);
                } else if patches.len() < 64 {
                    patches.push(lifted.clone());
                }
            }
        }
    }
    // Each certified strip spans the other three coordinates of the window.
    // A gap-free union on any one axis therefore covers the entire window.
    for (axis, intervals) in by_axis.into_iter().enumerate() {
        if covers_clock(intervals.clone(), window[axis].clone()) {
            return true;
        }
        for interval in intervals.into_iter().take(64 - patches.len()) {
            let mut patch = window.clone();
            patch[axis] = intersect_exact_clock(&window[axis], &interval);
            if patch[axis][0] <= patch[axis][1] {
                patches.push(patch);
            }
        }
    }
    covers_contact_boxes(window, &patches)
}

fn intersect_exact_clock(a: &ExactClock, b: &ExactClock) -> ExactClock {
    [a[0].clone().max(b[0].clone()), a[1].clone().min(b[1].clone())]
}

pub(super) fn covers_contact_boxes(window: [ExactClock; 4], patches: &[[ExactClock; 4]]) -> bool {
    let mut pending = vec![window];
    for _ in 0..128 {
        let Some(cell) = pending.pop() else { return true };
        let mut split = None;
        let mut covered = false;
        for patch in patches {
            if (0..4).any(|k| patch[k][1] < cell[k][0] || cell[k][1] < patch[k][0]) {
                continue;
            }
            if (0..4).all(|k| patch[k][0] <= cell[k][0] && cell[k][1] <= patch[k][1]) {
                covered = true;
                break;
            }
            if split.is_none() {
                split = (0..4).find_map(|axis| {
                    patch[axis].iter().find(|bound| cell[axis][0] < **bound && **bound < cell[axis][1])
                        .map(|bound| (axis, bound.clone()))
                });
            }
        }
        if !covered {
            let Some((axis, bound)) = split else { return false };
            let mut right = cell.clone();
            let mut left = cell;
            left[axis][1] = bound.clone();
            right[axis][0] = bound;
            pending.extend([right, left]);
        }
    }
    pending.is_empty()
}

pub(super) fn covers_clock(
    mut intervals: Vec<[num_rational::BigRational; 2]>,
    [start, end]: [num_rational::BigRational; 2],
) -> bool {
    intervals.sort();
    let mut reached = start;
    for [low, high] in intervals {
        if low > reached {
            break;
        }
        if high >= end {
            return true;
        }
        reached = reached.max(high);
    }
    false
}
