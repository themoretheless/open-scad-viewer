//! Root-valued endpoint binding. Exact source membership plus native uniqueness
//! proves world-point identity. Pole aliases use their exact constant image;
//! no nearest midpoint or rounded period translation authorizes a join.
use super::*;
pub(super) mod membership;
mod third;
pub use third::{bind_original_ss_third_port, bind_original_ss_third_port_with_phase};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalSsPortKind {
    SameRootSelector,
    OriginalParameterRoot,
    CollapsedPole,
    OriginalSourceNode,
    OriginalThirdSurface,
}
#[derive(Clone, Debug)]
pub struct QualifiedOriginalSsPort {
    point: Arc<OriginalSsRootPoint>,
    target: Arc<OriginalSsRootCurve>,
    phase: [i32; 4],
    parameter: [Q; 2],
    kind: OriginalSsPortKind,
    limits: OriginalSsCurveLimits,
    third: Option<(Arc<QualifiedSsThirdSurfacePoint>, [usize; 2], [[Q; 2]; 4])>,
}
// A period flag alone cannot identify two native node coordinates. Verify
// the original boundary maps before accepting a nonzero deck translation.
fn node_period_delta(
    source: &FiberSources,
    target: &FiberSources,
    a: &QualifiedSsRootNode,
    b: &QualifiedSsRootNode,
    coordinate: usize,
) -> Result<Option<i32>> {
    let same_surface = if coordinate < 2 {
        source.first() == target.first()
    } else {
        source.second() == target.second()
    };
    if !same_surface {
        return Ok(None);
    }
    let delta = &b.native_uv()[coordinate] - &a.native_uv()[coordinate];
    if delta == Q::zero() {
        return Ok(Some(0));
    }
    let Some(period) = membership::native_period(source, coordinate)? else {
        return Ok(None);
    };
    Ok([-2, -1, 1, 2]
        .into_iter()
        .find(|&shift| period.clone() * Q::from_integer(shift.into()) == delta))
}

const RADIAL_SLAB: [f64; 2] = [0.45, 0.55];

/// Closed native UV box whose punctured roots are covered by the four
/// dominant charts. Exits stay grouped by chart; tied directions may occur
/// in more than one chart and are not distinct physical branches by default.
#[derive(Clone, Debug)]
pub struct QualifiedSsNodeNeighborhood {
    node: QualifiedSsRootNode,
    bounds: [[Q; 2]; 4],
    exits: [Vec<[QualifiedOriginalSsPort; 2]>; 4],
}

impl QualifiedSsNodeNeighborhood {
    pub fn node(&self) -> &QualifiedSsRootNode { &self.node }
    pub fn exits(&self) -> &[Vec<[QualifiedOriginalSsPort; 2]>; 4] { &self.exits }
    /// Two outgoing root edges per certified direction. Every edge starts
    /// at the same literal selector. Its outer selector is shared with the
    /// corresponding regular continuation port in exits().
    pub fn outgoing_edges(&self, limits: OriginalSsCurveLimits) -> Result<[Vec<[OriginalSsRootEdge; 2]>; 4]> {
        self.build_outgoing_edges(limits, false, |edges, _| Ok(edges))
    }

    fn build_outgoing_edges<T>(&self, limits: OriginalSsCurveLimits, canonical_only: bool,
        assemble: impl Fn([OriginalSsRootEdge; 2], &[QualifiedOriginalSsPort; 2]) -> Result<T>)
        -> Result<[Vec<T>; 4]>
    {
        let mut edges = std::array::from_fn(|_| Vec::new());
        let mut vertex = None;
        for (groups, output) in self.exits.iter().zip(&mut edges) {
            for pair in groups {
                let local = pair[0].point().curve();
                let Carrier::Blowup(arc) = &local.carrier else {
                    return Err(crate::input("Missing singular arc on node exit"));
                };
                if canonical_only && !arc.owns_node_direction()
                    .ok_or_else(|| crate::input("Missing exact singular direction"))?
                {
                    continue;
                }
                let vertex = match &vertex {
                    Some(point) => Arc::clone(point),
                    None => {
                        let parameter = arc.node_parameter().ok_or_else(|| crate::input("Missing radial node clock"))?;
                        let point = Arc::new(OriginalSsRootPoint::new(local.clone(), parameter)?);
                        vertex = Some(point.clone());
                        point
                    }
                };
                let start = QualifiedOriginalSsPort::bind_with_inferred_phase(vertex, local.clone(), limits)?;
                let edge = |exit: &QualifiedOriginalSsPort| {
                    let end = bind_original_ss_port(exit.point().clone(), local.clone(), [0; 4], limits)?;
                    OriginalSsRootEdge::new(start.clone(), end)
                };
                output.push(assemble([edge(&pair[0])?, edge(&pair[1])?], pair)?);
            }
        }
        Ok(edges)
    }

    /// One pair of outgoing edges per local branch in the original span
    /// product. Multiple dominant charts can represent the same regular
    /// strict-transform germ. Their outer endpoints may differ, so choose
    /// its exact canonical chart instead of comparing endpoint positions.
    pub fn distinct_outgoing_edges(&self, limits: OriginalSsCurveLimits) -> Result<Vec<[OriginalSsRootEdge; 2]>> {
        Ok(self.build_outgoing_edges(limits, true, |edges, _| Ok(edges))?.into_iter().flatten().collect())
    }

    /// Extend both ends of each canonical local branch onto its certified
    /// regular chart. Each half is ordered node -> exit -> regular endpoint.
    pub fn continued_outgoing_edges(&self, limits: OriginalSsCurveLimits)
        -> Result<Vec<[[OriginalSsRootEdge; 2]; 2]>>
    {
        let extend = |edge: OriginalSsRootEdge, port: &QualifiedOriginalSsPort| -> Result<[OriginalSsRootEdge; 2]> {
            let target = port.target();
            check(target.free_axis() == edge.curve().free_axis()
                && matches!(target.carrier, Carrier::Deflated(_)),
                "Regular continuation requires the native radial clock")?;
            let clock = target.parameter_domain()[usize::from(edge.forward())];
            let point = Arc::new(OriginalSsRootPoint::new(target.clone(), clock)?);
            let end = bind_original_ss_port(point, target.clone(), [0; 4], limits)?;
            let next = OriginalSsRootEdge::new(port.clone(), end)?;
            check(edge.forward() == next.forward(), "Regular continuation reverses radial direction")?;
            Ok([edge, next])
        };
        let charts = self.build_outgoing_edges(limits, true, |[first, last], ports| {
            Ok([extend(first, &ports[0])?, extend(last, &ports[1])?])
        })?;
        Ok(charts.into_iter().flatten().collect())
    }

    pub fn native_bounds(&self) -> &[[Q; 2]; 4] { &self.bounds }
    /// Partition a census cell into an owned central box and at most eight
    /// residual slabs. Adjacent closed boxes share their boundary. Inward
    /// rounding keeps every discarded interior point inside the exact proof.
    pub fn partition_native_box(
        &self, sources: &FiberSources, cell: [[f64; 2]; 4],
    ) -> Result<Option<([[f64; 2]; 4], Vec<[[f64; 2]; 4]>)>> {
        use num_traits::ToPrimitive;
        let original = self.node.source().original().original().source();
        check(original.first() == sources.first() && original.second() == sources.second(),
            "Node neighborhood belongs to a different ordered surface pair")?;
        check(cell.iter().all(|[a,b]| a.is_finite() && b.is_finite() && a <= b),
            "Invalid native census cell")?;
        let mut owned = cell;
        for (k, [lo, hi]) in self.bounds.iter().enumerate() {
            let a = lo.to_f64().ok_or_else(|| crate::input("Node lower bound overflow"))?;
            let b = hi.to_f64().ok_or_else(|| crate::input("Node upper bound overflow"))?;
            owned[k][0] = cell[k][0].max(if membership::q(a)? < *lo { a.next_up() } else { a });
            owned[k][1] = cell[k][1].min(if membership::q(b)? > *hi { b.next_down() } else { b });
            if owned[k][0] > owned[k][1] || (cell[k][0] < cell[k][1] && owned[k][0] == owned[k][1]) {
                return Ok(None);
            }
        }
        let mut core = cell;
        let mut remainder = Vec::new();
        for (axis, [a,b]) in owned.iter().copied().enumerate() {
            if core[axis][0] < a {
                let mut slab = core;
                slab[axis][1] = a;
                remainder.push(slab);
                core[axis][0] = a;
            }
            if b < core[axis][1] {
                let mut slab = core;
                slab[axis][0] = b;
                remainder.push(slab);
                core[axis][1] = b;
            }
        }
        Ok(Some((owned, remainder)))
    }
    pub fn contains_native_box(&self, cell: [[f64; 2]; 4]) -> bool {
        cell.iter().zip(&self.bounds).all(|([lo, hi], [a, b])| {
            lo <= hi && Q::from_float(*lo).is_some_and(|v| a <= &v)
                && Q::from_float(*hi).is_some_and(|v| &v <= b)
        })
    }
}

impl QualifiedSsRootNode {
    pub fn qualify_neighborhood(
        &self, radius: Q, elimination: ExactSsGroebnerLimits,
        curve_limits: OriginalSsCurveLimits, fiber_limits: DeflatedSsFiberLimits,
    ) -> Result<Option<QualifiedSsNodeNeighborhood>> {
        let mut exits = std::array::from_fn(|_| Vec::new());
        for (axis, outgoing) in exits.iter_mut().enumerate() {
            let chart = qualify_ss_blowup_chart(self, radius.clone(), axis, elimination)?;
            let Some(found) = chart.regular_branch_exits(curve_limits, fiber_limits)? else { return Ok(None); };
            *outgoing = found;
        }
        // The radial displacement is radius * (2t - 1). Use the smaller
        // exact distance to the two binary slab endpoints for all four axes.
        let [lo, hi] = RADIAL_SLAB.map(|t| Q::from_float(t).unwrap());
        let half = Q::new(1.into(), 2.into());
        let width = (radius * Q::from_integer(2.into())) * (&half - lo).min(hi - half);
        let ideal = self.source().original().original();
        let spans = ideal.spans();
        let surfaces = [ideal.source().first(), ideal.source().second()];
        let bounds = std::array::from_fn(|k| {
            let surface = surfaces[k / 2];
            let knots = if k % 2 == 0 { &surface.knots_u } else { &surface.knots_v };
            let start = Q::from_float(knots[spans[k]]).unwrap();
            let span = Q::from_float(knots[spans[k] + 1]).unwrap() - &start;
            [(&self.center()[k] - &width).max(Q::zero()), (&self.center()[k] + &width).min(Q::one())]
                .map(|t| &start + t * &span)
        });
        Ok(Some(QualifiedSsNodeNeighborhood { node: self.clone(), bounds, exits }))
    }
}

// Keep proposals for nearby tangent directions separate in at least one
// transverse coordinate. Existence, uniqueness and coverage are proved by
// the blowup chart after these floating-point proposals are constructed.
fn transverse_windows(centers: &[[f64; 4]], radial: usize) -> Option<Vec<[[f64; 2]; 4]>> {
    let mut windows = Vec::with_capacity(centers.len());
    for (i, center) in centers.iter().enumerate() {
        let mut width = 0.01_f64;
        for (j, other) in centers.iter().enumerate() {
            if i == j { continue; }
            let separation = (0..4).filter(|&k| k != radial)
                .map(|k| (center[k] - other[k]).abs()).fold(0., f64::max);
            width = width.min(0.25 * separation);
        }
        let mut window = center.map(|x| [x - width, x + width]);
        if (0..4).any(|k| k != radial && !(window[k][0] < center[k] && center[k] < window[k][1])) {
            return None;
        }
        window[radial] = RADIAL_SLAB;
        windows.push(window);
    }
    Some(windows)
}

impl QualifiedSsBlowupChart {
    /// Construct a two-sided regular continuation for every isolated rational
    /// dominant direction. An unresolved direction leaves the chart unresolved.
    /// Limits apply per arc and per endpoint continuation.
    pub fn regular_branch_exits(
        &self,
        curve_limits: OriginalSsCurveLimits,
        fiber_limits: DeflatedSsFiberLimits,
    ) -> Result<Option<Vec<[QualifiedOriginalSsPort; 2]>>> {
        use num_traits::ToPrimitive;
        let Some(directions) = self.rational_dominant_directions()? else { return Ok(None); };
        let radial = self.radial_axis();
        let clock = [FiberAxis::FirstU, FiberAxis::FirstV, FiberAxis::SecondU, FiberAxis::SecondV][radial];
        let mut exits = Vec::with_capacity(directions.len());
        let centers: Vec<_> = directions.iter().map(|direction|
            direction.each_ref().map(|v| v.to_f64().unwrap())
        ).collect();
        let Some(windows) = transverse_windows(&centers, radial) else { return Ok(None); };
        for (direction, &window) in directions.into_iter().zip(&windows) {
            let arc = qualify_ss_blowup_root_arc(self, window, clock, fiber_limits)?
                .bind_node_preimage(direction, fiber_limits.projection)?;
            let curve = Arc::new(OriginalSsRootCurve::from_blowup(arc));
            let exit = |parameter| {
                let point = Arc::new(OriginalSsRootPoint::new(curve.clone(), parameter)?);
                QualifiedOriginalSsPort::continue_radial_point(point, curve_limits, fiber_limits)
            };
            let [start, end] = curve.parameter_domain();
            let Some(first) = exit(start)? else { return Ok(None); };
            let Some(last) = exit(end)? else { return Ok(None); };
            exits.push([first, last]);
        }
        let mut slab = [[0.25, 0.75]; 4];
        slab[radial] = RADIAL_SLAB;
        if !super::super::algebraic::covers_blowup_box(self, slab, &windows, fiber_limits)? { return Ok(None); }
        Ok(Some(exits))
    }
}

impl QualifiedOriginalSsPort {
    /// Construct a regular original-span chart overlapping a radial blowup
    /// selector. Numerical windows only propose a chart; uniqueness and
    /// endpoint membership are established independently on both carriers.
    pub fn continue_radial_point(
        point: Arc<OriginalSsRootPoint>,
        limits: OriginalSsCurveLimits,
        mut fiber_limits: DeflatedSsFiberLimits,
    ) -> Result<Option<Self>> {
        use num_traits::ToPrimitive;
        let Carrier::Blowup(arc) = &point.curve.carrier else {
            return Err(crate::input("Radial continuation requires a blowup root curve"));
        };
        let chart = arc.source();
        let axis = chart.radial_axis();
        let clock = point.curve.free_axis();
        check(clock.index() == axis, "Blowup continuation requires a radial clock")?;
        let uv = point.enclose(limits)?.uv;
        let node = chart.node();
        let system = node.source();
        let spans = system.original().original().spans();
        let sources = point.curve.source();
        let normalized: [[f64; 2]; 4] = std::array::from_fn(|k| {
            let surface = if k < 2 { sources.first() } else { sources.second() };
            let knots = if k % 2 == 0 { &surface.knots_u } else { &surface.knots_v };
            let lo = knots[spans[k]];
            let width = knots[spans[k] + 1] - lo;
            uv[k].map(|v| (v - lo) / width)
        });
        let center = node.center()[axis].to_f64().ok_or_else(|| crate::input("Invalid node coordinate"))?;
        let mut width = (normalized[axis][0] - center).max(center - normalized[axis][1]) * 0.25;
        for _ in 0..12 {
            if width <= 0. || fiber_limits.max_interval_operations == 0 || fiber_limits.projection.max_work == 0 {
                break;
            }
            let window = std::array::from_fn(|k| {
                let pad = if k == axis { width / 8. } else { width };
                [(normalized[k][0] - pad).max(0.), (normalized[k][1] + pad).min(1.)]
            });
            let attempt = qualify_deflated_ss_fiber(system, window, clock, fiber_limits)?;
            fiber_limits.max_interval_operations -= attempt.report().interval_operations;
            fiber_limits.projection.max_work -= attempt.report().projection_work;
            if let Some(fiber) = attempt.into_fiber() {
                let target = Arc::new(OriginalSsRootCurve::from_deflated(fiber));
                return Self::bind_with_inferred_phase(point, target, limits).map(Some);
            }
            width *= 0.5;
        }
        Ok(None)
    }

    pub fn point(&self) -> &Arc<OriginalSsRootPoint> {
        &self.point
    }
    /// Infer the unique certified deck shift that puts a source selector
    /// inside the target's native graph. Refuse ambiguous lifts.
    pub fn bind_with_inferred_phase(
        point: Arc<OriginalSsRootPoint>,
        target: Arc<OriginalSsRootCurve>,
        limits: OriginalSsCurveLimits,
    ) -> Result<Self> {
        if let (Some(a), Carrier::Blowup(chart)) = (point.source_node()?, &target.carrier) {
            let b = chart.source().node();
            if a.world() == b.world() && chart.exact_node_parameter().is_some() {
                let mut phase = [0; 4];
                for (coordinate, shift) in phase.iter_mut().enumerate() {
                    *shift = node_period_delta(
                        point.curve.source(),
                        target.source(),
                        a,
                        b,
                        coordinate,
                    )?
                    .ok_or_else(|| crate::input("No proved native phase for original SS node"))?;
                }
                return bind_original_ss_port(point, target, phase, limits);
            }
        }
        let phase = membership::infer_phase(&point, &target, limits)?;
        bind_original_ss_port(point, target, phase, limits)
    }

    pub fn target(&self) -> &Arc<OriginalSsRootCurve> {
        &self.target
    }
    pub fn parameter_bounds(&self) -> &[Q; 2] {
        &self.parameter
    }
    pub fn phase(&self) -> [i32; 4] {
        self.phase
    }
    pub fn kind(&self) -> OriginalSsPortKind {
        self.kind
    }
    /// A world-space node join preserves a support's UV only if both
    /// selectors use the same surface and agree after the certified phase shift.
    pub fn preserves_singular_node_uv(&self, support: usize) -> Result<bool> {
        check(support < 2, "Invalid singular-port surface support")?;
        if self.kind != OriginalSsPortKind::OriginalSourceNode {
            return Ok(false);
        }
        let (Some(source), Carrier::Blowup(target)) =
            (self.point.source_node()?, &self.target.carrier)
        else {
            return Ok(false);
        };
        let a = self.point.curve.source();
        let b = self.target.source();
        for coordinate in 2 * support..2 * support + 2 {
            if node_period_delta(a, b, source, target.source().node(), coordinate)?
                != Some(self.phase[coordinate])
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// Sealed original triple witness and explicit surface roles, if present.
    pub fn third_surface_binding(&self) -> Option<(&Arc<QualifiedSsThirdSurfacePoint>, [usize;2])> {
        self.third.as_ref().map(|(w,r,_)| (w,*r))
    }
    /// Exact normalized target UV enclosure for a sealed triple-surface port.
    /// These coordinates belong to the target graph, not the global point graph.
    pub fn third_target_local_uv_bounds(&self) -> Option<&[[Q; 2]; 4]> {
        self.third.as_ref().map(|(_, _, uv)| uv)
    }
    /// Prove identical native UV on a common surface using the same sealed
    /// triple witness and surface role. World incidence alone is insufficient
    /// on self-intersecting or periodic surfaces. False means unproved.
    pub fn same_third_surface_uv(&self, other: &Self, support: usize, other_support: usize) -> Result<bool> {
        Ok(self.third_surface_uv_period_delta(other, support, other_support)? == Some([0, 0]))
    }

    /// Return the exact native period offset from this support to the other
    /// support when both are bound to the same witness and surface role.
    /// Each nonzero phase was checked against the original surface seam
    /// during binding. A zero component denotes identical native coordinates.
    pub fn third_surface_uv_period_delta(
        &self,
        other: &Self,
        support: usize,
        other_support: usize,
    ) -> Result<Option<[i32; 2]>> {
        check(support < 2 && other_support < 2, "Invalid triple-port surface support")?;
        let (Some((a, ar, _)), Some((b, br, _))) = (&self.third, &other.third) else {
            return Ok(None);
        };
        if !Arc::ptr_eq(a, b)
            || ar[support] != br[other_support]
            || !self.point.same_selector(&other.point)
        {
            return Ok(None);
        }
        Ok(Some(std::array::from_fn(|axis| {
            other.phase[2 * other_support + axis] - self.phase[2 * support + axis]
        })))
    }
    /// Replace an independent endpoint owner only after exact point identity.
    pub fn rebind_equivalent(&self, point: Arc<OriginalSsRootPoint>, limits: SsAlgebraicClockLimits) -> Result<Self> {
        if let Some((witness, roles, _)) = &self.third {
            check(point.same_selector(witness.point()), "Third-surface port requires its literal global vertex owner")?;
            let mut fresh = bind_original_ss_third_port_with_phase(witness.clone(), self.target.clone(), *roles, self.phase, self.limits)?;
            fresh.point = point;
            return Ok(fresh);
        }
        // A collapsed boundary has many UV representatives. Both selectors
        // must be the certified pole itself on this same surface pair.
        if self.phase == [0; 4] {
            let original = self.point.curve().source();
            let candidate = point.curve().source();
            if original.first() == candidate.first() && original.second() == candidate.second() {
                if let (Some((a, world)), Some((b, other))) =
                    (self.point.curve().pole_endpoint(), point.curve().pole_endpoint())
                {
                    if world == other && self.point.equals_binary_parameter(a)?
                        && point.equals_binary_parameter(b)?
                    {
                        let rebound = bind_original_ss_port(point, self.target.clone(), self.phase, self.limits)?;
                        check(rebound.parameter == self.parameter, "Pole rebinding changed the target endpoint")?;
                        return Ok(rebound);
                    }
                }
            }
        }
        check(self.point.same_source_point_in_charts(&point,limits,self.limits)?,"Independent SS endpoint identity remains unproved")?;
        bind_original_ss_port(point,self.target.clone(),self.phase,self.limits)
    }
    pub fn reverify(&self) -> Result<()> {
        self.point.reverify()?;
        self.target.reverify()?;
        if let Some((witness, roles, _)) = &self.third {
            witness.reverify()?;
            let fresh = bind_original_ss_third_port_with_phase(witness.clone(), self.target.clone(), *roles, self.phase, self.limits)?;
            return check(self.point.same_selector(witness.point()) && self.parameter == fresh.parameter
                && self.kind == fresh.kind && self.phase == fresh.phase
                && self.third_target_local_uv_bounds() == fresh.third_target_local_uv_bounds(), "Third-surface port proof changed");
        }
        let fresh = bind_original_ss_port(
            self.point.clone(),
            self.target.clone(),
            self.phase,
            self.limits,
        )?;
        check(
            self.parameter == fresh.parameter && self.kind == fresh.kind,
            "Original shared SS endpoint or its exact phase membership changed",
        )
    }
}
/// phase[k] adds an exact INTEGER original source period to coordinate k.
/// Nonzero shifts require native seam identity. The point selector remains
/// unchanged; its parameter on the target may remain algebraic/root-valued.
pub fn bind_original_ss_port(
    point: Arc<OriginalSsRootPoint>,
    target: Arc<OriginalSsRootCurve>,
    phase: [i32; 4],
    limits: OriginalSsCurveLimits,
) -> Result<QualifiedOriginalSsPort> {
    check(
        phase.iter().all(|v| (-2..=2).contains(v)),
        "Original root endpoint phase allowance exceeded",
    )?;
    if phase == [0; 4] && point.curve.same_definition(&target)? {
        return Ok(QualifiedOriginalSsPort {
            parameter: point.clock_bounds()?,
            point,
            target,
            phase,
            kind: OriginalSsPortKind::SameRootSelector,
            limits,
            third: None,
        });
    }
    if let (Some(a), Carrier::Blowup(chart)) = (point.source_node()?, &target.carrier) {
        let b = chart.source().node();
        if let Some(parameter) = chart.exact_node_parameter().filter(|_| a.world() == b.world()) {
            if phase != [0; 4] {
                for (coordinate, &shift) in phase.iter().enumerate() {
                    check(
                        node_period_delta(point.curve.source(), target.source(), a, b, coordinate)?
                            == Some(shift),
                        "Original SS node does not match the requested native phase",
                    )?;
                }
            }
            return Ok(QualifiedOriginalSsPort {
                parameter: [parameter.clone(), parameter],
                point,
                target,
                phase,
                kind: OriginalSsPortKind::OriginalSourceNode,
                limits,
                third: None,
            });
        }
    }
    if phase == [0; 4] {
        if let (Some((parameter, a)), Some((end, b))) =
            (point.curve.pole_endpoint(), target.pole_endpoint())
        {
            if point.equals_binary_parameter(parameter)? && a == b {
                return Ok(QualifiedOriginalSsPort {
                    parameter: [membership::q(end)?, membership::q(end)?],
                    point,
                    target,
                    phase,
                    kind: OriginalSsPortKind::CollapsedPole,
                    limits,
                    third: None,
                });
            }
        }
    }
    let parameter = membership::bind(&point, &target, phase, limits)?;
    Ok(QualifiedOriginalSsPort {
        point,
        target,
        phase,
        parameter,
        kind: OriginalSsPortKind::OriginalParameterRoot,
        limits,
        third: None,
    })
}


#[cfg(test)]
mod tangent_window_tests {
    use super::*;
    #[test]
    fn plane_graph_crossing_with_nearly_parallel_tangents() {
        use crate::ss_intersection::*;
        let plane = crate::patches::bilinear([
            [[0., 0., 0.], [0., 1., 0.]], [[1., 0., 0.], [1., 1., 0.]],
        ]).unwrap();
        // z = (v-1/2) ((v-1/2) - (u-1/2)/64).
        let mut graph = plane.clone();
        graph.degree_v = 2;
        graph.knots_v = vec![0., 0., 0., 1., 1., 1.];
        graph.weights = vec![vec![1.; 3]; 2];
        graph.control_points = (0..2).map(|i| (0..3).map(|j| {
            let (u,v) = (i as f64, j as f64 / 2.);
            vec![u, v, [0.25, -0.25, 0.25][j] - (u - 0.5) * (v - 0.5) / 64.]
        }).collect()).collect();
        let mut reversed = graph.clone();
        reversed.control_points.reverse();
        reversed.weights.reverse();
        for graph in [graph, reversed] {
            let source = FiberSources::new(&plane, &graph).unwrap();
            let ideal = qualify_original_ss_ideal(&source, [1,1,1,2], Default::default()).unwrap();
            let basis = qualify_ss_groebner_basis(&ideal, Default::default()).unwrap();
            let system = qualify_ss_deflated_system(&basis, Default::default()).unwrap();
            let center = std::array::from_fn(|_| Q::new(1.into(), 2.into()));
            let node = qualify_ss_root_node(&system, center, Default::default()).unwrap();
            let neighborhood = node.qualify_neighborhood(Q::new(1.into(), 64.into()),
                Default::default(), Default::default(), Default::default()).unwrap().unwrap();
            // Equal projected coordinates make u on either source a dominant chart.
            assert_eq!(neighborhood.exits().each_ref().map(Vec::len), [2, 0, 2, 0]);
            let edges = neighborhood.outgoing_edges(Default::default()).unwrap();
            assert_eq!(edges[0].len(), 2);
            let continued = neighborhood.continued_outgoing_edges(Default::default()).unwrap();
            assert_eq!(continued.len(), 2);
            for branch in continued {
                for [radial, regular] in branch {
                    assert!(Arc::ptr_eq(radial.end().point(), regular.start().point()));
                    assert_eq!(radial.forward(), regular.forward());
                    regular.reverify().unwrap();
                }
            }
            let physical = neighborhood.distinct_outgoing_edges(Default::default()).unwrap();
            assert_eq!(physical.len(), 2);
            for pair in physical {
                for edge in pair { edge.reverify().unwrap(); }
            }
        }
    }

    #[test]
    fn near_directions_have_disjoint_transverse_windows() {
        let first = [0.5; 4];
        let mut second = first;
        second[2] += 1. / 1024.;
        let pair = transverse_windows(&[first, second], 0).unwrap();
        assert!(pair[0][2][1] < pair[1][2][0]);
        assert_eq!(pair[1][0], RADIAL_SLAB);
        assert!(transverse_windows(&[first, first], 0).is_none());
    }
}
