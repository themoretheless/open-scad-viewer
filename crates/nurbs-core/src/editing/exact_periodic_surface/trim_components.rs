use super::*;

#[derive(Clone, Debug)]
pub struct PeriodicTrimComponentsReport {
    pub components: Option<Vec<PeriodicTrimComponent>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Turn exact periodic component lifts into degree-one trim loops that
/// can be consumed by the planar UV classifier. Refuse unstorable UVs.
/// Each component retains its own lifted UV chart.
pub fn build_exact_periodic_surface_trim_components(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicTrimComponentsReport> {
    build_periodic_trim_components(source, contours, max_work, &mut [])
}

fn build_periodic_trim_components(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
    reversed: &mut [bool],
) -> Result<PeriodicTrimComponentsReport> {
    let lifted = lift_exact_periodic_surface_region_components(source, contours, max_work)?;
    let Some(components) = lifted.components else {
        return Ok(PeriodicTrimComponentsReport {
            components: None,
            work_used: lifted.work_used,
            refusal: lifted.refusal,
        });
    };
    let mut work = Work {
        used: lifted.work_used,
        limit: max_work,
    };
    let result = components
        .iter()
        .map(|component| {
            let contours = std::iter::once(&component.outer).chain(&component.holes);
            let spans: usize = contours.clone().map(|path| path.vertices.len() - 1).sum();
            let curves: usize = contours
                .clone()
                .map(|path| (path.vertices.len() - 1).div_ceil(255))
                .sum();
            if spans > 4096 || curves > 256 {
                return Err(ExactRefusal::ResourceLimit);
            }
            let mut result = PeriodicTrimComponent {
                contours: Vec::new(),
                loops: Vec::new(),
            };
            for (i, contour) in contours.enumerate() {
                result.contours.push(contour.contour);
                let (curves, was_reversed) =
                    store_periodic_trim_loop(&contour.vertices, i == 0, &mut work)?;
                if let Some(flag) = reversed.get_mut(contour.contour) {
                    *flag = was_reversed;
                }
                result.loops.push(curves);
            }
            Ok(result)
        })
        .collect::<std::result::Result<Vec<_>, _>>();
    Ok(match result {
        Ok(components) => PeriodicTrimComponentsReport {
            components: Some(components),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => PeriodicTrimComponentsReport {
            components: None,
            work_used: work.used,
            refusal: Some(PeriodicContourForestRefusal::Arithmetic(reason)),
        },
    })
}

fn store_periodic_trim_loop(
    vertices: &[[BigRational; 2]],
    ccw: bool,
    work: &mut Work,
) -> std::result::Result<(Vec<crate::curve::Curve>, bool), ExactRefusal> {
    use crate::curve::Curve;
    use num_traits::{Signed, Zero};

    let mut area = BigRational::zero();
    for edge in vertices.windows(2) {
        let a = work.op(&edge[0][0], &edge[1][1], |a, b| a * b)?;
        let b = work.op(&edge[0][1], &edge[1][0], |a, b| a * b)?;
        let cross = work.op(&a, &b, |a, b| a - b)?;
        area = work.op(&area, &cross, |a, b| a + b)?;
    }
    if area.is_zero() {
        return Err(ExactRefusal::InvalidOutput);
    }
    let mut points = vertices
        .iter()
        .map(|[u, v]| Ok(vec![work.float(u)?, work.float(v)?]))
        .collect::<std::result::Result<Vec<_>, ExactRefusal>>()?;
    let reversed = area.is_positive() != ccw;
    if reversed {
        points.reverse();
    }
    let curves = (0..points.len() - 1)
        .step_by(255)
        .map(|start| {
            let end = (start + 256).min(points.len());
            Curve::from_polyline(points[start..end].to_vec())
                .map_err(|_| ExactRefusal::InvalidOutput)
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok((curves, reversed))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicTrimPatchRefusal {
    Contours(PeriodicContourForestRefusal),
    Support {
        component: usize,
        reason: GaugeMergeRefusal,
    },
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimPatchReport {
    pub patches: Option<Vec<PeriodicTrimPatch>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicTrimPatchRefusal>,
}

/// Build a clamped support patch and its oriented trim loops for each
/// periodic UV component. The outer contour's bounding rectangle sets the
/// exact chart. Shift it by whole turns as needed to anchor the extraction
/// in the source domain. Both support and trims use the resulting UV clock.
pub fn build_exact_periodic_surface_trim_patches(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicTrimPatchReport> {
    build_periodic_trim_patches(source, contours, max_work, &mut [])
}

fn build_periodic_trim_patches(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
    reversed: &mut [bool],
) -> Result<PeriodicTrimPatchReport> {
    use PeriodicTrimPatchRefusal as Failure;

    let trims = build_periodic_trim_components(source, contours, max_work, reversed)?;
    let refused = |reason, work_used| PeriodicTrimPatchReport {
        patches: None,
        work_used,
        refusal: Some(reason),
    };
    let Some(trims_list) = trims.components else {
        let reason = trims
            .refusal
            .unwrap_or(PeriodicContourForestRefusal::Arithmetic(
                ExactRefusal::InvalidOutput,
            ));
        return Ok(refused(Failure::Contours(reason), trims.work_used));
    };
    let mut work = Work {
        used: trims.work_used,
        limit: max_work,
    };
    let mut patches = Vec::with_capacity(trims_list.len());
    for mut trim in trims_list {
        let component = trim.contours[0];
        let (bounds, uv_translation) = match anchor_trim_patch(source, &mut trim, &mut work) {
            Ok(chart) => chart,
            Err(reason) => {
                return Ok(refused(
                    Failure::Support {
                        component,
                        reason: GaugeMergeRefusal::Exact(reason),
                    },
                    work.used,
                ));
            }
        };
        let mut support = source.clone();
        for (axis, interval) in [Axis::U, Axis::V].into_iter().zip(bounds) {
            if work.used == max_work {
                return Ok(refused(
                    Failure::Support {
                        component,
                        reason: GaugeMergeRefusal::Exact(ExactRefusal::ResourceLimit),
                    },
                    work.used,
                ));
            }
            let report = if row(&support, axis, 0).periodic {
                let mut report = restrict_exact_periodic_surface_over_turns(
                    &support,
                    axis,
                    interval,
                    max_work - work.used,
                )?;
                report.work_used += work.used;
                report
            } else {
                clamp_surface_axis(&support, axis, interval, &mut work)
            };
            work.used = report.work_used;
            let Some(patch) = report.surface else {
                let reason = report
                    .refusal
                    .unwrap_or(GaugeMergeRefusal::Exact(ExactRefusal::InvalidOutput));
                return Ok(refused(Failure::Support { component, reason }, work.used));
            };
            support = patch;
        }
        patches.push(PeriodicTrimPatch {
            surface: support,
            trim,
            uv_translation,
        });
    }
    Ok(PeriodicTrimPatchReport {
        patches: Some(patches),
        work_used: work.used,
        refusal: None,
    })
}

fn anchor_trim_patch(
    source: &Surface,
    trim: &mut PeriodicTrimComponent,
    work: &mut Work,
) -> std::result::Result<([[f64; 2]; 2], [BigRational; 2]), ExactRefusal> {
    use num_traits::Zero;

    let mut bounds = [[0.; 2]; 2];
    let mut translation = std::array::from_fn(|_| BigRational::zero());
    for (i, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        let coordinates = || {
            trim.loops[0]
                .iter()
                .flat_map(|curve| &curve.control_points)
                .map(|point| point[i])
        };
        let min = coordinates().fold(f64::INFINITY, f64::min);
        let max = coordinates().fold(f64::NEG_INFINITY, f64::max);
        let reference = row(source, axis, 0);
        let [lo, hi] = reference.domain();
        if reference.periodic && !(lo <= min && min < hi) {
            let start = work.lift(lo)?;
            let end = work.lift(hi)?;
            let period = work.op(&end, &start, |a, b| a - b)?;
            let bound = work.lift(min)?;
            let delta = work.op(&bound, &start, |a, b| a - b)?;
            let turns = work.op(&delta, &period, |a, b| (a / b).floor())?;
            translation[i] = work.op(&turns, &period, |a, b| -a * b)?;
        }
        if translation[i].is_zero() {
            bounds[i] = [min, max];
            continue;
        }
        let shift = |x, work: &mut Work| -> std::result::Result<_, ExactRefusal> {
            let x = work.lift(x)?;
            let shifted = work.op(&x, &translation[i], |a, b| a + b)?;
            Ok(work.float(&shifted)?)
        };
        bounds[i] = [shift(min, work)?, shift(max, work)?];
        for point in trim
            .loops
            .iter_mut()
            .flatten()
            .flat_map(|curve| &mut curve.control_points)
        {
            point[i] = shift(point[i], work)?;
        }
    }
    for curve in trim.loops.iter().flatten() {
        curve.validate().map_err(|_| ExactRefusal::InvalidOutput)?;
    }
    Ok((bounds, translation))
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimEdge {
    pub pcurve: crate::curve::Curve,
    pub curve: crate::curve::Curve,
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimPatchEdges {
    pub patch: PeriodicTrimPatch,
    /// Ordered UV/3D edge pairs for the outer loop followed by its holes.
    pub loops: Vec<Vec<PeriodicTrimEdge>>,
}

/// Location of one lifted edge on its source polygon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeriodicTrimEdgeSource {
    /// Original input contour index.
    pub contour: usize,
    /// Segment index after orienting the polygon for its outer or hole role.
    pub segment: usize,
    /// Parameter interval within that oriented segment, from zero to one.
    pub interval: [f64; 2],
}

impl PeriodicTrimPatchEdges {
    /// Map each lifted edge to its source contour and oriented polygon interval.
    /// The outer/hole grouping and edge order match `self.loops`.
    pub fn edge_sources(&self) -> Result<Vec<Vec<PeriodicTrimEdgeSource>>> {
        let trim = &self.patch.trim;
        let error = || crate::input("Periodic trim edge domains do not partition the source");
        if self.loops.len() != trim.loops.len() || self.loops.len() != trim.contours.len() {
            return Err(error());
        }
        self.loops
            .iter()
            .zip(&trim.loops)
            .zip(&trim.contours)
            .map(|((edges, polylines), &contour)| {
                let mut edges = edges.iter();
                let mut segment_offset = 0;
                let mut sources = Vec::new();
                for polyline in polylines {
                    polyline.validate()?;
                    let segment_count = polyline.control_points.len() - 1;
                    let [start, end] = polyline.domain();
                    if polyline.degree != 1 || start != 0. || end != segment_count as f64 {
                        return Err(error());
                    }
                    let mut next = start;
                    while next < end {
                        let edge = edges.next().ok_or_else(error)?;
                        edge.pcurve.validate()?;
                        edge.curve.validate()?;
                        let [lo, hi] = edge.pcurve.domain();
                        let segment = next.floor();
                        if lo != next
                            || hi <= lo
                            || hi > segment + 1.
                            || edge.curve.domain() != [lo, hi]
                        {
                            return Err(error());
                        }
                        sources.push(PeriodicTrimEdgeSource {
                            contour,
                            segment: segment_offset + segment as usize,
                            interval: [lo - segment, hi - segment],
                        });
                        next = hi;
                    }
                    segment_offset += segment_count;
                }
                if edges.next().is_some() {
                    return Err(error());
                }
                Ok(sources)
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicTrimEdgeRefusal {
    Patch(PeriodicTrimPatchRefusal),
    Lift(crate::editing::exact_projective::PcurvePullbackRefusal),
    Restrict(ExactRefusal),
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimEdgesReport {
    pub patches: Option<Vec<PeriodicTrimPatchEdges>>,
    pub work_used: u64,
    /// Patch, loop and original pcurve indices, before cell subdivision.
    pub refused_curve: Option<[usize; 3]>,
    pub refusal: Option<PeriodicTrimEdgeRefusal>,
}

/// Construct exact 3D edges and matching UV restrictions of periodic trim
/// patches. Edges split at chart-cell crossings and retain their source
/// pcurve parameters. A refusal withholds all patches and edge pairs.
pub fn build_exact_periodic_surface_trim_edges(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicTrimEdgesReport> {
    build_periodic_trim_edges(source, contours, max_work, &mut [])
}

fn build_periodic_trim_edges(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
    reversed: &mut [bool],
) -> Result<PeriodicTrimEdgesReport> {
    use PeriodicTrimEdgeRefusal as Failure;

    let report = build_periodic_trim_patches(source, contours, max_work, reversed)?;
    let mut work_used = report.work_used;
    let refused = |refusal, work_used, refused_curve| PeriodicTrimEdgesReport {
        patches: None,
        work_used,
        refused_curve,
        refusal: Some(refusal),
    };
    let Some(patches) = report.patches else {
        let reason = report.refusal.unwrap_or(PeriodicTrimPatchRefusal::Contours(
            PeriodicContourForestRefusal::Arithmetic(ExactRefusal::InvalidOutput),
        ));
        return Ok(refused(Failure::Patch(reason), work_used, None));
    };
    let exhausted = Failure::Restrict(ExactRefusal::ResourceLimit);
    let mut output = Vec::with_capacity(patches.len());
    for (i, patch) in patches.into_iter().enumerate() {
        let mut loops = Vec::with_capacity(patch.trim.loops.len());
        for (j, path) in patch.trim.loops.iter().enumerate() {
            let mut edges = Vec::new();
            for (k, pcurve) in path.iter().enumerate() {
                let index = Some([i, j, k]);
                if work_used == max_work {
                    return Ok(refused(exhausted, work_used, index));
                }
                let lift = crate::editing::exact_projective::lift_pcurve_to_surface(
                    &patch.surface,
                    pcurve,
                    max_work - work_used,
                )?;
                work_used += lift.work_used;
                let Some(pieces) = lift.pieces else {
                    let reason = lift
                        .refusal
                        .map(Failure::Lift)
                        .unwrap_or(Failure::Restrict(ExactRefusal::InvalidOutput));
                    return Ok(refused(reason, work_used, index));
                };
                for curve in pieces {
                    if work_used == max_work {
                        return Ok(refused(exhausted, work_used, index));
                    }
                    let restricted = crate::editing::exact_knot_insertion::restrict(
                        pcurve,
                        curve.domain(),
                        max_work - work_used,
                    )?;
                    work_used += restricted.work_used;
                    let Some(pcurve) = restricted.curve else {
                        return Ok(refused(
                            Failure::Restrict(
                                restricted.refusal.unwrap_or(ExactRefusal::InvalidOutput),
                            ),
                            work_used,
                            index,
                        ));
                    };
                    edges.push(PeriodicTrimEdge { pcurve, curve });
                }
            }
            loops.push(edges);
        }
        output.push(PeriodicTrimPatchEdges { patch, loops });
    }
    Ok(PeriodicTrimEdgesReport {
        patches: Some(output),
        work_used,
        refused_curve: None,
        refusal: None,
    })
}

/// Directed parameters on a segment in the original input sample order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicTrimInputEdgeSource {
    pub contour: usize,
    pub segment: usize,
    /// Parameters at the generated edge start and end. Descends for a reversed contour.
    pub parameters: [BigRational; 2],
}

#[derive(Clone, Debug)]
pub struct PeriodicTrimInputEdges {
    pub geometry: PeriodicTrimEdgesReport,
    /// Same patch, loop and edge order as the geometry. Empty on refusal.
    pub sources: Vec<Vec<Vec<PeriodicTrimInputEdgeSource>>>,
}

/// Build periodic trim edges and retain their parameters in the caller's
/// contour order, including contours reoriented to bound holes or outer wires.
pub fn build_exact_periodic_surface_trim_input_edges(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicTrimInputEdges> {
    use num_traits::One;

    let mut reversed = vec![false; contours.len().min(256)];
    let geometry = build_periodic_trim_edges(source, contours, max_work, &mut reversed)?;
    let mut sources = Vec::new();
    for patch in geometry.patches.iter().flatten() {
        let mut loops = Vec::new();
        for path in patch.edge_sources()? {
            let mut edges = Vec::with_capacity(path.len());
            for edge in path {
                let mut segment = edge.segment;
                let [lo, hi] = edge.interval.map(BigRational::from_float);
                let (Some(lo), Some(hi)) = (lo, hi) else {
                    return Err(crate::input("Nonfinite periodic trim source interval"));
                };
                let mut parameters = [lo, hi];
                if reversed[edge.contour] {
                    segment = contours[edge.contour].len() - 2 - segment;
                    parameters = parameters.map(|t| BigRational::one() - t);
                }
                edges.push(PeriodicTrimInputEdgeSource {
                    contour: edge.contour,
                    segment,
                    parameters,
                });
            }
            loops.push(edges);
        }
        sources.push(loops);
    }
    Ok(PeriodicTrimInputEdges { geometry, sources })
}
