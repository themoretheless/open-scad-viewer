use crate::{
    MAX_COEDGES, MAX_MODEL_ENTITIES, MAX_MODEL_FACES, Model, Report, TopoKind, boundary_agreement, invalid,
    require,
};
use nurbs_core::{
    Error, Result,
    curve::{Curve, CurveSampler},
    surface::{Surface, SurfaceRefSampler},
};
use std::collections::HashSet;

#[inline]
fn distance2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

#[inline]
fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

// Preserve independent authored UV clocks during legacy sampled checks too.
// Geometric admission still requires the continuous/exact boundary owners.
pub(crate) fn resolve_coedge_uv_window(
    c: &crate::Coedge,
    pcurve: &CurveSampler<'_>,
    world_domain: [f64; 2],
) -> Result<Option<[f64; 2]>> {
    if let Some(trim) = c.trim().filter(|t| t.curve_parameter == world_domain) {
        // Subrange world trims also serve as diagnostic-only proof windows;
        // they do not replace the topology's complete loop (see BoundaryUse).
        trim.validate()?;
        let d = pcurve.domain();
        require(
            trim.pcurve_parameter
                .iter()
                .all(|t| *t >= d[0] && *t <= d[1]),
            "Coedge UV trim lies outside its pcurve domain",
        )?;
        Ok(Some(trim.pcurve_parameter))
    } else {
        Ok(None)
    }
}

#[inline]
pub(crate) fn sample_pcurve_uv(
    pcurve: &CurveSampler<'_>,
    uv_window: Option<[f64; 2]>,
    fraction: f64,
) -> Result<[f64; 2]> {
    if let Some(w) = uv_window {
        let t = w[0] * (1. - fraction) + w[1] * fraction;
        pcurve.point2(t)
    } else {
        pcurve.point_at_fraction2(fraction)
    }
}

struct PreparedEdge<'a> {
    sampler: CurveSampler<'a>,
    endpoints: [[f64; 3]; 2],
    /// Nine forward samples at fractions 0, 1/8, ..., 1. A shared edge is
    /// visited once per incident face use; evaluating the curve here once
    /// replaces the repeated per-coedge `point_at_fraction3` calls.
    samples: [[f64; 3]; 9],
}

struct CoedgeSampleCtx<'a> {
    raw_surface: &'a Surface,
    surface: &'a SurfaceRefSampler<'a>,
    surface_periodic: bool,
    coedge: &'a crate::Coedge,
    prepared_edge: &'a PreparedEdge<'a>,
    pcurve: &'a CurveSampler<'a>,
    window: Option<[f64; 2]>,
    uv0: [f64; 2],
    uv1: [f64; 2],
    tol: f64,
}

type CachedSurfacePoint = Option<([f64; 2], [f64; 3])>;

fn check_coedge_sampled_agreement(
    ctx: &CoedgeSampleCtx<'_>,
    uv_ring: &mut Vec<[f64; 2]>,
    surface_point_cache: &mut CachedSurfacePoint,
) -> Result<()> {
    let mut check_pair = |raw_uv: [f64; 2], q: [f64; 3]| -> Result<()> {
        let uv = if ctx.surface_periodic {
            nurbs_core::periodic_trim::wrapped_surface_parameters(ctx.raw_surface, raw_uv)?
        } else {
            raw_uv
        };
        let p = match *surface_point_cache {
            Some((cached_uv, cached_point))
                if cached_uv[0].to_bits() == uv[0].to_bits()
                    && cached_uv[1].to_bits() == uv[1].to_bits() =>
            {
                cached_point
            }
            _ => {
                let point = ctx.surface.point(uv[0], uv[1])?;
                *surface_point_cache = Some((uv, point));
                point
            }
        };
        require(
            distance3(p, q) <= ctx.tol,
            "pcurve/surface and 3D edge disagree at sampled parameters",
        )
    };
    let rev = ctx.coedge.reversed;
    uv_ring.push(ctx.uv0);
    check_pair(ctx.uv0, ctx.prepared_edge.endpoints[usize::from(rev)])?;
    for i in 1..8 {
        let t = i as f64 / 8.;
        let raw_uv = sample_pcurve_uv(ctx.pcurve, ctx.window, t)?;
        uv_ring.push(raw_uv);
        let sample_index = if rev { 8 - i } else { i };
        check_pair(raw_uv, ctx.prepared_edge.samples[sample_index])?;
    }
    check_pair(ctx.uv1, ctx.prepared_edge.endpoints[usize::from(!rev)])
}

/// Lift a UV ring to one continuous sheet on closed chart axes. Coedges may
/// alternate between opposite seam representatives and a loop may touch a
/// pole at several free coordinates; choose the integer period shifts that
/// minimize the total closed-loop squared parameter steps, so the signed chart
/// area reflects the actual universal-cover loop instead of a folded seam.
fn unwrapped_uv_ring(ring: &[[f64; 2]], surface: &Surface) -> Vec<[f64; 2]> {
    let mut out = ring.to_vec();
    if ring.len() < 2 {
        return out;
    }
    let periods = [
        (surface.periodic_u || surface.closed_u()).then(|| {
            surface.knots_u[surface.control_points.len()] - surface.knots_u[surface.degree_u]
        }),
        (surface.periodic_v || surface.closed_v()).then(|| {
            surface.knots_v[surface.control_points[0].len()] - surface.knots_v[surface.degree_v]
        }),
    ];
    const RANGE: i32 = 6;
    let width = (2 * RANGE + 1) as usize;
    for (axis, period) in periods.into_iter().enumerate() {
        let Some(period) = period else { continue };
        if !(period > 0. && period.is_finite()) {
            continue;
        }
        let values: Vec<f64> = ring.iter().map(|point| point[axis]).collect();
        let n = values.len();
        let mut best_total = f64::INFINITY;
        let mut best_shifts = vec![0_i32; n];
        // A closed loop on the universal cover either proves contractible
        // (winding 0) or wraps the closed axis once either way.
        for winding in [-1_i32, 0, 1] {
            let mut cost = vec![f64::INFINITY; width];
            let mut parent = vec![vec![0_i32; width]; n];
            cost[RANGE as usize] = 0.;
            for i in 1..n {
                let mut next = vec![f64::INFINITY; width];
                for (k, reached) in next.iter_mut().enumerate() {
                    let shift = k as i32 - RANGE;
                    let current = values[i] + f64::from(shift) * period;
                    for (prev_k, &spent) in cost.iter().enumerate() {
                        if !spent.is_finite() {
                            continue;
                        }
                        let prev_shift = prev_k as i32 - RANGE;
                        let previous = values[i - 1] + f64::from(prev_shift) * period;
                        let step = current - previous;
                        let candidate = spent + step * step;
                        if candidate < *reached {
                            *reached = candidate;
                            parent[i][k] = prev_shift;
                        }
                    }
                }
                cost = next;
            }
            for (k, &spent) in cost.iter().enumerate() {
                if !spent.is_finite() {
                    continue;
                }
                let shift = k as i32 - RANGE;
                let last = values[n - 1] + f64::from(shift) * period;
                let closure = values[0] + f64::from(winding) * period - last;
                // Prefer a contractible lift on exact symmetry ties.
                let total = spent + closure * closure + f64::from(winding) * f64::from(winding) * 1e-6 * period * period;
                if total < best_total {
                    best_total = total;
                    let mut shifts = vec![0_i32; n];
                    shifts[n - 1] = shift;
                    let mut current = shift;
                    for i in (1..n).rev() {
                        let previous = parent[i][(current + RANGE) as usize];
                        shifts[i - 1] = previous;
                        current = previous;
                    }
                    best_shifts = shifts;
                }
            }
        }
        for (i, point) in out.iter_mut().enumerate() {
            point[axis] = values[i] + f64::from(best_shifts[i]) * period;
        }
    }
    out
}

/// A loop chain is connected when consecutive coedge UV endpoints coincide,
/// modulo a closed-chart period, or at a collapsed pole where one adjacent
/// coedge is the explicit degenerate pole edge.
#[allow(clippy::too_many_arguments)]
fn uv_chain_connected(
    surface: &Surface,
    surface_periodic: bool,
    previous: [f64; 2],
    next: [f64; 2],
    current_degenerate: bool,
    previous_degenerate: bool,
    shared_vertex: [f64; 3],
    tol: f64,
) -> Result<bool> {
    let connected = uv_endpoints_connected(surface, surface_periodic, previous, next)?;
    if connected || !(current_degenerate || previous_degenerate) {
        return Ok(connected);
    }
    // At a pole or cone apex one chart derivative vanishes; the coordinate
    // along that collapsed direction is free and two coedges still meet at
    // the shared vertex. Requiring a degenerate neighbour keeps a missing pole
    // edge rejected as a disconnected loop.
    let lift = |uv: [f64; 2]| -> Option<([f64; 3], bool)> {
        let e = surface.evaluate(uv[0], uv[1]).ok()?;
        let point = [e.point[0], e.point[1], e.point[2]];
        let singular = match e.first_derivatives() {
            Some((du, dv)) => {
                let aa = du.iter().map(|x| x * x).sum::<f64>();
                let bb = dv.iter().map(|x| x * x).sum::<f64>();
                let large = aa.max(bb);
                !large.is_finite() || large <= 0. || aa.min(bb) <= 1e-12 * large
            }
            // No first derivatives at a chart boundary or collapsed knot: the
            // lift is singular here.
            None => true,
        };
        Some((point, singular))
    };
    Ok(match (lift(previous), lift(next)) {
        (Some((a, singular_a)), Some((b, singular_b))) => {
            singular_a
                && singular_b
                && distance3(a, shared_vertex) <= tol
                && distance3(b, shared_vertex) <= tol
        }
        _ => false,
    })
}

/// Signed chart orientation of a UV loop, with winding as the orientation
/// carrier for a loop that runs fully along a closed chart axis.
fn loop_ring_orientation(
    surface: &Surface,
    raw_ring: &[[f64; 2]],
    surface_periodic: bool,
) -> (f64, Option<f64>) {
    let ring = unwrapped_uv_ring(raw_ring, surface);
    let area = signed_uv_ring_area(&ring);
    let mut orientation = area;
    let mut degenerate_sign = None;
    // A ring that runs once around closes over the seam, so its unwrapped area also counts
    // the strip beside it. Its direction around the axis is what orients it.
    if surface_periodic {
        let periods = [
            (surface.periodic_u || surface.closed_u()).then(|| {
                surface.knots_u[surface.control_points.len()] - surface.knots_u[surface.degree_u]
            }),
            (surface.periodic_v || surface.closed_v()).then(|| {
                surface.knots_v[surface.control_points[0].len()] - surface.knots_v[surface.degree_v]
            }),
        ];
        for (axis, period) in periods.into_iter().enumerate() {
            let Some(period) = period else { continue };
            if period.is_nan() || period <= 0. {
                continue;
            }
            let winding: f64 = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .take(ring.len())
                .map(|(a, b)| {
                    let mut delta = b[axis] - a[axis];
                    delta -= period * (delta / period).round();
                    delta
                })
                .sum();
            if winding.abs() >= period * 0.5 {
                orientation = winding;
                degenerate_sign = Some(winding.signum());
                break;
            }
        }
    }
    (orientation, degenerate_sign)
}

/// A loop closes either on the lifted chart or modulo whole periods of a
/// closed chart. Both endpoints may be lifted representatives.
fn loop_uv_closed(
    surface: &Surface,
    surface_periodic: bool,
    end_uv: [f64; 2],
    start_uv: [f64; 2],
) -> Result<bool> {
    uv_endpoints_connected(surface, surface_periodic, end_uv, start_uv)
}

/// Two chart parameters denote one point when they agree directly or after
/// wrapping to the closed-chart fundamental domain. Exact modulo maps the
/// upper shore to the lower one, so a pair that differs only by a rounding
/// step across the seam must still compare across one period.
fn uv_endpoints_connected(
    surface: &Surface,
    surface_periodic: bool,
    first: [f64; 2],
    second: [f64; 2],
) -> Result<bool> {
    if distance2(first, second) <= 1e-9 {
        return Ok(true);
    }
    if !surface_periodic {
        return Ok(false);
    }
    let prior = nurbs_core::trim::periodic_trim::wrapped_surface_parameters(surface, first)?;
    let following = nurbs_core::trim::periodic_trim::wrapped_surface_parameters(surface, second)?;
    if distance2(prior, following) <= 1e-9 {
        return Ok(true);
    }
    let axes = [
        (
            surface.periodic_u || surface.closed_u(),
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ),
        (
            surface.periodic_v || surface.closed_v(),
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ),
    ];
    let mut periods = [0.; 2];
    for (axis, (enabled, low, high)) in axes.into_iter().enumerate() {
        if enabled {
            periods[axis] = high - low;
        }
    }
    for u in [-1., 0., 1.] {
        for v in [-1., 0., 1.] {
            if distance2(
                prior,
                [following[0] + u * periods[0], following[1] + v * periods[1]],
            ) <= 1e-9
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn signed_uv_ring_area(uv: &[[f64; 2]]) -> f64 {
    (0..uv.len())
        .map(|i| {
            let a = uv[i];
            let b = uv[(i + 1) % uv.len()];
            (a[0] - uv[0][0]) * (b[1] - uv[0][1]) - (b[0] - uv[0][0]) * (a[1] - uv[0][1])
        })
        .sum::<f64>()
}

impl Model {
    /// Evaluate a directed face use in its authored UV chart. The fraction
    /// is local to the coedge, including on a reversed use or a subrange
    /// of a longer pcurve. A partial world proof window is not a trim.
    pub fn coedge_uv_sampler<'a>(
        &'a self,
        c: &'a crate::Coedge,
    ) -> Result<impl Fn(f64) -> Result<[f64; 2]> + 'a> {
        let pcurve = CurveSampler::new(&c.pcurve)?;
        require(pcurve.dimension() == 2, "pcurve must be 2D")?;
        let edge = self.edges.get(c.edge).ok_or_else(|| invalid("Unknown coedge edge"))?;
        let window = resolve_coedge_uv_window(c, &pcurve, edge.curve.domain())?;
        Ok(move |t| {
            require((0.0..=1.0).contains(&t), "Coedge fraction must be in [0,1]")?;
            sample_pcurve_uv(&pcurve, window, t)
        })
    }
    /// The part of a coedge's pcurve between two fractions of its use, as a curve of its own.
    pub fn coedge_uv_arc(&self, c: &crate::Coedge, from: f64, to: f64) -> Result<nurbs_core::curve::Curve> {
        require(0. <= from && from < to && to <= 1., "Coedge fractions must be ordered in [0,1]")?;
        let edge = self.edges.get(c.edge).ok_or_else(|| invalid("Unknown coedge edge"))?;
        let window = resolve_coedge_uv_window(c, &CurveSampler::new(&c.pcurve)?, edge.curve.domain())?;
        let [a, b] = window.unwrap_or_else(|| c.pcurve.domain());
        // The parameters of `coedge_uv_sampler`, bit for bit.
        let at = |t: f64| match (t, window) {
            (0., _) => a,
            (1., _) => b,
            (t, Some(_)) => a * (1. - t) + b * t,
            (t, None) => a + t * (b - a),
        };
        c.pcurve.trim(at(from), at(to))
    }
    pub fn loop_uv(&self, id: usize, segments: usize) -> Result<Vec<[f64; 2]>> {
        require((1..=64).contains(&segments), "Edge sampling must be 1..64")?;
        let wire = self.loops.get(id).ok_or_else(|| invalid("Unknown loop"))?;
        let mut uv = Vec::with_capacity(wire.coedges.len() * segments);
        for c in &wire.coedges {
            let sample = self.coedge_uv_sampler(c)?;
            for i in 0..segments {
                uv.push(sample(i as f64 / segments as f64)?);
            }
        }
        Ok(uv)
    }
    pub fn validate(&self) -> Result<Report> {
        self.validate_impl(true)
    }

    /// Every structural admission of [`Model::validate`] except the sampled
    /// pcurve/surface agreement: callers that emit an estimated display mesh
    /// and separately verify boundary incidence use this to avoid resampling
    /// every coedge. Exact/certified paths keep the full agreement check.
    pub fn validate_structural(&self) -> Result<Report> {
        self.validate_impl(false)
    }

    /// Validate every edge/pcurve lift over its complete authored interval.
    /// Unlike sampled validation, exhaustion is inconclusive rather than a
    /// successful admission. The model and its legacy report status are unchanged.
    pub fn validate_continuous(&self, max_cells: usize) -> Result<Report> {
        let mut report = self.validate_boundary_diagnostic_inputs()?;
        // Topology and definitions were checked by the preceding call.
        let agreement = boundary_agreement::verify_for_defects(self, max_cells)?;
        let agreement = boundary_agreement::complete::cover_windows(self, agreement, max_cells)?;
        for entry in &agreement.uses {
            match entry.status {
                nurbs_core::curve_surface_agreement::Status::WithinTolerance => {}
                nurbs_core::curve_surface_agreement::Status::Mismatch => {
                    return Err(Error::new(
                        "BREP_GEOMETRY_MISMATCH",
                        format!(
                            "Continuous edge/lift mismatch at face {}, coedge {}",
                            entry.face, entry.coedge
                        ),
                    ));
                }
                nurbs_core::curve_surface_agreement::Status::Unresolved => {
                    return Err(Error::new(
                        "BREP_GEOMETRY_UNRESOLVED",
                        format!(
                            "Continuous edge/lift agreement unresolved at face {}, coedge {}",
                            entry.face, entry.coedge
                        ),
                    ));
                }
            }
        }
        report.geometry_agreement = "continuous_with_tolerance";
        Ok(report)
    }

    /// Diagnostic-only admission. All topology, IDs, definitions, endpoint and
    /// UV-wire checks remain active; edge/lift agreement is checked separately
    /// over complete intervals. This does not admit the model to editing.
    pub(crate) fn validate_boundary_diagnostic_inputs(&self) -> Result<Report> {
        self.validate_impl(false)
    }

    fn validate_impl(&self, sampled_agreement: bool) -> Result<Report> {
        self.0.validate_topology().map_err(|e| Error {
            code: e.code,
            message: e.message,
        })?;
        let count = self.vertices.len()
            + self.edges.len()
            + self.loops.len()
            + self.faces.len()
            + self.shells.len()
            + self.bodies.len();
        let uses = self.loops.iter().map(|l| l.coedges.len()).sum::<usize>();
        // Gear bodies carry a few hundred faces (six per tooth, twice for a
        // herringbone) and an imported assembly one set per occurrence; the
        // ceiling stays a hard guard, not a modelling limit.
        if count > MAX_MODEL_ENTITIES || uses > MAX_COEDGES || self.faces.len() > MAX_MODEL_FACES {
            return Err(Error {
                code: "BREP_RESOURCE_LIMIT",
                message: format!(
                    "B-rep exceeds {MAX_MODEL_ENTITIES} entities, {MAX_MODEL_FACES} faces or {MAX_COEDGES} coedges"
                ),
            });
        }
        require(
            self.tolerance_mm.is_finite() && (1e-10..=1e-2).contains(&self.tolerance_mm),
            "Invalid B-rep tolerance (1e-10..1e-2 mm)",
        )?;
        let tol = self.tolerance_mm;
        self.validate_ids_and_tolerances(count)?;
        let prepared_edges = self.validate_vertices_and_edges(tol)?;
        self.validate_faces_and_loops(&prepared_edges, tol, sampled_agreement)?;
        let boundary = self.count_boundary_edges();
        Ok(Report {
            vertex_count: self.vertices.len(),
            edge_count: self.edges.len(),
            loop_count: self.loops.len(),
            face_count: self.faces.len(),
            shell_count: self.shells.len(),
            body_count: self.bodies.len(),
            boundary_edge_count: boundary,
            topology_valid: true,
            geometry_agreement: if sampled_agreement {
                "sampled_with_tolerance"
            } else {
                "not_checked"
            },
            solid_geometry_status: "not_certified",
        })
    }

    pub(crate) fn validate_ids_and_tolerances(&self, count: usize) -> Result<()> {
        require(
            self.1.vertices.len() == self.vertices.len()
                && self.1.edges.len() == self.edges.len()
                && self.1.loops.len() == self.loops.len()
                && self.1.faces.len() == self.faces.len()
                && self.1.shells.len() == self.shells.len()
                && self.1.bodies.len() == self.bodies.len(),
            "Topology ID table does not match entity counts",
        )?;
        let all_ids = self
            .1
            .vertices
            .iter()
            .chain(&self.1.edges)
            .chain(&self.1.loops)
            .chain(&self.1.faces)
            .chain(&self.1.shells)
            .chain(&self.1.bodies);
        let mut ids = HashSet::with_capacity(count);
        for id in all_ids {
            require(ids.insert(id), "Topology IDs must be unique")?;
        }
        for (kind, group_ids) in self.identity_groups() {
            require(
                group_ids.iter().all(|id| id.kind() == kind),
                "Topology ID prefix does not match its entity kind",
            )?;
            require(
                group_ids
                    .iter()
                    .all(|id| self.1.change_set.nodes.get(id) == Some(&kind)),
                "Authoritative change set is missing a topology entity",
            )?;
        }
        self.1.change_set.validate().map_err(|error| Error {
            code: error.code,
            message: error.message,
        })?;
        for (id, tolerance) in &self.1.local_tolerances_mm {
            require(
                matches!(id.kind(), TopoKind::Vertex | TopoKind::Edge) && ids.contains(id),
                "Local tolerance refers to an unknown or unsupported entity",
            )?;
            require(
                tolerance.is_finite() && (1e-10..=1e-2).contains(tolerance),
                "Invalid local edge/vertex tolerance",
            )?;
        }
        Ok(())
    }

    fn validate_vertices_and_edges(&self, tol: f64) -> Result<Vec<PreparedEdge<'_>>> {
        let mut vertex_used = vec![false; self.vertices.len()];
        for v in &self.vertices {
            require(
                v.point.iter().all(|x| x.is_finite() && x.abs() <= 1e6),
                "Invalid vertex coordinates",
            )?;
        }
        let mut prepared = Vec::with_capacity(self.edges.len());
        for e in &self.edges {
            let sampler = CurveSampler::new(&e.curve)?;
            require(sampler.dimension() == 3, "Edge curve must be 3D")?;
            if e.degenerate {
                let pole = self.vertices[e.vertices[0]].point;
                require(
                    e.curve
                        .control_points
                        .iter()
                        .all(|p| p.as_slice() == pole.as_slice()),
                    "Collapsed edge curve must be identically its pole vertex",
                )?;
            } else {
                require(
                    e.curve
                        .control_points
                        .iter()
                        .any(|p| *p != e.curve.control_points[0]),
                    "Constant edge requires an explicit collapsed-boundary marker",
                )?;
            }
            let mut samples = [[0.; 3]; 9];
            for (index, slot) in samples.iter_mut().enumerate() {
                *slot = sampler.point_at_fraction3(index as f64 / 8.)?;
            }
            let mut endpoints = [[0.; 3]; 2];
            for (i, &v) in e.vertices.iter().enumerate() {
                let point = self
                    .vertices
                    .get(v)
                    .ok_or_else(|| invalid("Edge references unknown vertex"))?
                    .point;
                vertex_used[v] = true;
                let ep = samples[if i == 0 { 0 } else { 8 }];
                require(
                    distance3(ep, point) <= tol,
                    "Edge endpoint does not match vertex",
                )?;
                endpoints[i] = ep;
            }
            prepared.push(PreparedEdge {
                sampler,
                endpoints,
                samples,
            });
        }
        require(vertex_used.iter().all(|v| *v), "Unused vertex")?;
        Ok(prepared)
    }

    fn validate_faces_and_loops(
        &self,
        prepared_edges: &[PreparedEdge<'_>],
        tol: f64,
        sampled_agreement: bool,
    ) -> Result<()> {
        let mut loop_owner = vec![None; self.loops.len()];
        let mut edge_used = vec![false; self.edges.len()];
        let mut uv_ring = Vec::with_capacity(64);
        for (fi, f) in self.faces.iter().enumerate() {
            // Borrowed sampler validates the face control net once without cloning it.
            let surface = SurfaceRefSampler::new(&f.surface)?;
            let surface_periodic = f.surface.periodic_u
                || f.surface.periodic_v
                || f.surface.closed_u()
                || f.surface.closed_v();
            // Adjacent coedges repeat one UV endpoint; reuse that exact surface
            // evaluation within this face while keeping the cache per surface.
            let mut surface_point_cache: CachedSurfacePoint = None;
            let mut loop_winding = Vec::new();
            let mut all_loops_degenerate = true;
            for (li, &l) in std::iter::once(&f.outer).chain(&f.holes).enumerate() {
                let wire = self
                    .loops
                    .get(l)
                    .ok_or_else(|| invalid("Face references unknown loop"))?;
                require(
                    loop_owner[l].replace(fi).is_none(),
                    "Loop belongs to multiple faces or is repeated",
                )?;
                require(!wire.coedges.is_empty(), "Empty face loop")?;
                uv_ring.clear();
                let mut previous: Option<usize> = None;
                let mut first = None;
                let mut previous_uv: Option<[f64; 2]> = None;
                let mut previous_edge_degenerate = false;
                let mut first_uv = None;
                for c in &wire.coedges {
                    let edge = self
                        .edges
                        .get(c.edge)
                        .ok_or_else(|| invalid("Coedge references unknown edge"))?;
                    let prepared_edge = &prepared_edges[c.edge];
                    edge_used[c.edge] = true;
                    let pcurve = CurveSampler::new(&c.pcurve)?;
                    require(pcurve.dimension() == 2, "pcurve must be 2D")?;
                    if edge.degenerate && sampled_agreement {
                        validate_pole_boundary(
                            &f.surface,
                            &c.pcurve,
                            self.vertices[edge.vertices[0]].point,
                        )?;
                    }
                    let start = edge.vertices[usize::from(c.reversed)];
                    let end = edge.vertices[usize::from(!c.reversed)];
                    if let Some(p) = previous {
                        require(p == start, "Loop vertex chain is disconnected")?;
                    } else {
                        first = Some(start);
                    }
                    previous = Some(end);
                    let window =
                        resolve_coedge_uv_window(c, &pcurve, prepared_edge.sampler.domain())?;
                    let uv0 = sample_pcurve_uv(&pcurve, window, 0.)?;
                    let uv1 = sample_pcurve_uv(&pcurve, window, 1.)?;
                    if let Some(p) = previous_uv {
                        let connected = uv_chain_connected(
                            &f.surface,
                            surface_periodic,
                            p,
                            uv0,
                            edge.degenerate,
                            previous_edge_degenerate,
                            self.vertices[edge.vertices[usize::from(c.reversed)]].point,
                            tol,
                        )?;
                        require(connected, "Loop UV chain is disconnected")?;
                    } else {
                        first_uv = Some(uv0);
                    }
                    previous_uv = Some(uv1);
                    previous_edge_degenerate = edge.degenerate;
                    if sampled_agreement {
                        check_coedge_sampled_agreement(
                            &CoedgeSampleCtx {
                                raw_surface: &f.surface,
                                surface: &surface,
                                surface_periodic,
                                coedge: c,
                                prepared_edge,
                                pcurve: &pcurve,
                                window,
                                uv0,
                                uv1,
                                tol,
                            },
                            &mut uv_ring,
                            &mut surface_point_cache,
                        )?;
                    }
                }
                require(previous == first, "Loop is not closed")?;
                let end_uv = previous_uv.unwrap();
                let start_uv = first_uv.unwrap();
                require(
                    loop_uv_closed(&f.surface, surface_periodic, end_uv, start_uv)?,
                    "UV loop is not closed on its lifted chart",
                )?;
                let raw_ring = if sampled_agreement {
                    uv_ring.clone()
                } else {
                    self.loop_uv(l, 8)?
                };
                let (orientation, degenerate_sign) =
                    loop_ring_orientation(&f.surface, &raw_ring, surface_periodic);
                if let Some(sign) = degenerate_sign {
                    // A loop running along a closed axis has no chart area and
                    // no planar inside/outside; its winding is checked together
                    // with the other loops of the face below.
                    loop_winding.push(sign);
                } else {
                    all_loops_degenerate = false;
                    require(
                        if li == 0 { orientation > 0. } else { orientation < 0. },
                        "Outer UV loop must be CCW and hole loops CW",
                    )?;
                }
            }
            if all_loops_degenerate && loop_winding.len() > 1 {
                require(
                    loop_winding.iter().any(|sign| *sign > 0.)
                        && loop_winding.iter().any(|sign| *sign < 0.),
                    "Wrapping face loops must cancel around the closed axis",
                )?;
            }
        }
        require(loop_owner.iter().all(Option::is_some), "Unused loop")?;
        require(edge_used.iter().all(|v| *v), "Unused edge")?;
        Ok(())
    }

    fn count_boundary_edges(&self) -> usize {
        let mut uses = vec![0u32; self.edges.len()];
        let mut touched = Vec::new();
        let mut boundary = 0usize;
        for s in &self.shells {
            touched.clear();
            for u in &s.faces {
                let f = &self.faces[u.face];
                for &l in std::iter::once(&f.outer).chain(&f.holes) {
                    for c in &self.loops[l].coedges {
                        if !self.edges[c.edge].degenerate {
                            let slot = &mut uses[c.edge];
                            if *slot == 0 {
                                touched.push(c.edge);
                            }
                            *slot += 1;
                        }
                    }
                }
            }
            for &edge_idx in &touched {
                if uses[edge_idx] == 1 {
                    boundary += 1;
                }
                uses[edge_idx] = 0;
            }
        }
        boundary
    }
}

mod pole_boundary;
pub(crate) use pole_boundary::validate_pole_boundary;
