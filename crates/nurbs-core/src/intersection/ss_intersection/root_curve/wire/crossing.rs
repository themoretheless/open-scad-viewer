//! Complete certified crossing overlay of two original SS contour pairs.
//! Every crossing vertex is a sealed triple-surface witness shared by both
//! contours. No sampled incidence, world proximity or bisection midpoint
//! authorizes a join, and no contour is re-derived from an uncut body.
use super::*;

/// Bounded work policy for one contour-pair overlay.
#[derive(Clone, Copy, Debug)]
pub struct SsWireCrossingLimits {
    pub max_charts: usize,
    pub max_crossings: usize,
    pub algebra: ExactSsGroebnerLimits,
    pub branch: SsThirdSurfaceBranchLimits,
    pub geometry: OriginalSsCurveLimits,
    pub partition: SsRootEdgePartitionLimits,
}

impl Default for SsWireCrossingLimits {
    fn default() -> Self {
        Self {
            max_charts: 256,
            max_crossings: 128,
            algebra: Default::default(),
            branch: Default::default(),
            geometry: Default::default(),
            partition: Default::default(),
        }
    }
}

/// One certified contact with ports on both contour charts.
#[derive(Clone, Debug)]
pub struct CertifiedWireCrossing {
    witness: Arc<QualifiedSsThirdSurfacePoint>,
    carrier_uv: [[Q; 2]; 2],
    ports: [QualifiedOriginalSsPort; 2],
    edge: [usize; 2],
}

impl CertifiedWireCrossing {
    /// The literal selector both contours use for their shared vertex. The
    /// bound contour keeps the sealed witness owner, so both ports resolve to
    /// one point rather than to a place that merely looks equal.
    pub fn vertex(&self) -> &Arc<OriginalSsRootPoint> {
        self.ports[0].point()
    }
    pub fn witness(&self) -> &Arc<QualifiedSsThirdSurfacePoint> {
        &self.witness
    }
    /// Native carrier UV of the contact in the carrier's own knot units.
    pub fn carrier_uv(&self) -> &[[Q; 2]; 2] {
        &self.carrier_uv
    }
    /// Contour 0 is the censused contour, contour 1 the bound contour.
    pub fn edge(&self, contour: usize) -> usize {
        self.edge[contour]
    }
    pub fn port(&self, contour: usize) -> &QualifiedOriginalSsPort {
        &self.ports[contour]
    }
    pub fn reverify(&self) -> Result<()> {
        self.witness.reverify()?;
        self.ports[0].reverify()?;
        self.ports[1].reverify()?;
        check(
            Arc::ptr_eq(self.witness.point(), self.ports[1].point())
                && Arc::ptr_eq(self.witness.point().curve(), self.ports[0].point().curve())
                && self.ports[0].point().same_selector(self.ports[1].point())
                && self.ports[1].kind() == OriginalSsPortKind::OriginalThirdSurface,
            "Wire crossing lost its shared vertex owner",
        )
    }
}

/// Exhaustive crossing census for one pair of original SS contours.
#[derive(Clone, Debug)]
pub struct WireCrossingReport {
    contours: [OriginalSsRootWire; 2],
    limits: SsWireCrossingLimits,
    crossings: Vec<CertifiedWireCrossing>,
    carrier: [usize; 2],
    charts: usize,
    excluded: usize,
}

impl WireCrossingReport {
    /// Contour 0 is the censused contour, contour 1 the bound contour.
    pub fn contour(&self, contour: usize) -> &OriginalSsRootWire {
        &self.contours[contour]
    }
    pub fn crossings(&self) -> &[CertifiedWireCrossing] {
        &self.crossings
    }
    /// Certified triple points that completed their census outside either
    /// contour window. With `charts` this accounts for every candidate.
    pub fn excluded(&self) -> usize {
        self.excluded
    }
    pub fn charts(&self) -> usize {
        self.charts
    }
    /// Slot of the shared carrier surface inside each contour's own original
    /// pair, so carrier UV bounds and arc enclosures refer to one chart.
    pub fn carrier(&self, contour: usize) -> usize {
        self.carrier[contour]
    }
    pub fn reverify(&self) -> Result<()> {
        let fresh = certify_wire_crossings(&self.contours[0], &self.contours[1], self.limits)?;
        check(
            fresh.crossings.len() == self.crossings.len()
                && fresh.charts == self.charts
                && fresh.excluded == self.excluded
                && fresh.carrier == self.carrier,
            "Wire crossing coverage changed",
        )?;
        for (a, b) in self.crossings.iter().zip(&fresh.crossings) {
            a.reverify()?;
            check(
                a.edge[0] == b.edge[0]
                    && a.edge[1] == b.edge[1]
                    && a.carrier_uv == b.carrier_uv
                    && (0..2)
                        .all(|c| a.ports[c].parameter_bounds() == b.ports[c].parameter_bounds()),
                "Wire crossing evidence changed",
            )?;
        }
        Ok(())
    }
    /// Restrict both contours at their certified contacts, keeping the source
    /// edge index and the crossing identity of every new interior vertex.
    pub fn split(&self) -> Result<CrossedWireOverlay> {
        Ok(CrossedWireOverlay {
            report: self.clone(),
            contours: [self.fragments(0)?, self.fragments(1)?],
        })
    }

    fn fragments(&self, contour: usize) -> Result<Vec<WirePieces>> {
        let edges = self.contour(contour).edges();
        let mut groups = vec![Vec::new(); edges.len()];
        for (index, crossing) in self.crossings.iter().enumerate() {
            groups[crossing.edge(contour)].push(index);
        }
        let mut pieces = Vec::with_capacity(edges.len());
        for (source, mut ordered) in groups.into_iter().enumerate() {
            let edge = &edges[source];
            // Cuts follow source traversal, so a reversed edge is visited from
            // its exact end selector toward its start selector.
            ordered.sort_by(|a, b| {
                let x = self.crossings[*a].ports[contour].parameter_bounds();
                let y = self.crossings[*b].ports[contour].parameter_bounds();
                let order = x[0].cmp(&y[0]);
                if edge.forward() {
                    order
                } else {
                    order.reverse()
                }
            });
            if ordered.is_empty() {
                pieces.push(WirePieces {
                    source,
                    pieces: vec![edge.clone()],
                    vertices: vec![None, None],
                });
                continue;
            }
            let ports = ordered
                .iter()
                .map(|&index| self.crossings[index].ports[contour].clone())
                .collect();
            let partition = QualifiedOriginalSsEdgePartition::qualify(
                edge.clone(),
                ports,
                self.limits.partition,
            )?;
            check(
                partition.pieces().len() == ordered.len() + 1,
                "Wire crossing partition lost a certified vertex",
            )?;
            let mut vertices = vec![None; partition.pieces().len() + 1];
            for (slot, &vertex) in ordered.iter().zip(partition.cut_vertices()) {
                check(
                    vertex > 0 && vertex < vertices.len() && vertices[vertex].is_none(),
                    "Wire crossings do not own distinct partition vertices",
                )?;
                vertices[vertex] = Some(*slot);
            }
            pieces.push(WirePieces {
                source,
                pieces: partition.pieces().to_vec(),
                vertices,
            });
        }
        Ok(pieces)
    }
}

/// Source-edge restrictions of one crossed contour.
#[derive(Clone, Debug)]
pub struct WirePieces {
    /// Index of the source edge in the original wire.
    pub source: usize,
    /// Fragments in source traversal order.
    pub pieces: Vec<OriginalSsRootEdge>,
    /// One entry per fragment boundary; interior entries name their crossing.
    pub vertices: Vec<Option<usize>>,
}

/// Both contours restricted at one shared crossing vertex list.
#[derive(Clone, Debug)]
pub struct CrossedWireOverlay {
    report: WireCrossingReport,
    contours: [Vec<WirePieces>; 2],
}

impl CrossedWireOverlay {
    pub fn report(&self) -> &WireCrossingReport {
        &self.report
    }
    pub fn contour(&self, contour: usize) -> &[WirePieces] {
        &self.contours[contour]
    }
    pub fn crossings(&self) -> &[CertifiedWireCrossing] {
        self.report.crossings()
    }
    /// Every crossing is interior to exactly one fragment boundary of both
    /// contours, so the contours share a vertex and not merely a place.
    pub fn shared_vertices(&self) -> usize {
        (0..2)
            .map(|contour| {
                self.contour(contour)
                    .iter()
                    .map(|edge| {
                        edge.vertices
                            .iter()
                            .skip(1)
                            .filter(|vertex| vertex.is_some())
                            .count()
                    })
                    .sum()
            })
            .min()
            .unwrap_or_default()
    }
    pub fn reverify(&self) -> Result<()> {
        self.report.reverify()?;
        for contour in 0..2 {
            for pieces in self.contour(contour) {
                check(
                    pieces.vertices.len() == pieces.pieces.len() + 1
                        && pieces.vertices.first().is_some_and(Option::is_none)
                        && pieces.vertices.last().is_some_and(Option::is_none),
                    "Wire fragment lineage lost its source endpoints",
                )?;
                for piece in &pieces.pieces {
                    piece.reverify()?;
                }
            }
        }
        self.crossings()
            .iter()
            .try_for_each(CertifiedWireCrossing::reverify)
    }
}

fn surfaces(edge: &OriginalSsRootEdge) -> (&Surface, &Surface) {
    (
        edge.curve().source().first(),
        edge.curve().source().second(),
    )
}

/// Shared carrier, the surface to census against, target roles for a third
/// port, and the original third-surface knot spans the bound contour visits.
struct Authority<'a> {
    carrier: usize,
    positions: [usize; 2],
    other: &'a Surface,
    roles: [usize; 2],
    third_spans: Vec<[usize; 2]>,
    knots: [Vec<f64>; 2],
}

fn authority<'a>(a: &[OriginalSsRootEdge], b: &'a [OriginalSsRootEdge]) -> Result<Authority<'a>> {
    let (f0, f1) = surfaces(&a[0]);
    let (g0, g1) = surfaces(&b[0]);
    for edge in a.iter().skip(1) {
        check(
            surfaces(edge) == (f0, f1),
            "First contour mixes original pairs",
        )?;
    }
    for edge in b.iter().skip(1) {
        check(
            surfaces(edge) == (g0, g1),
            "Second contour mixes original pairs",
        )?;
    }
    let mut shared = None;
    for (i, x) in [f0, f1].into_iter().enumerate() {
        for (j, y) in [g0, g1].into_iter().enumerate() {
            if x == y && shared.replace((i, j)).is_some() {
                return Err(crate::input(
                    "Contours share more than one original surface",
                ));
            }
        }
    }
    let (carrier, positions, other) = match shared {
        Some((i, j)) => (i, [i, j], [g0, g1][1 - j]),
        None => {
            return Err(crate::input(
                "Contours need one shared original carrier surface",
            ));
        }
    };
    check(
        [f0, f1][1 - carrier] != other,
        "Wire crossing overlay needs distinct original pairs",
    )?;
    // A third port binds against [first, second, third] of the witness source
    // ideal, so the carrier keeps its role there and the other surface is third.
    let roles = [g0, g1].map(|surface| if surface == other { 2 } else { carrier });
    let mut third_spans: Vec<[usize; 2]> = Vec::new();
    for edge in b {
        let ideal = edge.curve().original_deflated_span_ideal().ok_or_else(|| {
            crate::input("Crossed contour needs original deflated graph authority on every chart")
        })?;
        let spans = ideal.spans();
        let other = if roles[0] == 2 {
            [spans[0], spans[1]]
        } else {
            [spans[2], spans[3]]
        };
        if !third_spans.contains(&other) {
            third_spans.push(other);
        }
    }
    let carrier_surface = [f0, f1][carrier];
    Ok(Authority {
        carrier,
        positions,
        other,
        roles,
        third_spans,
        knots: [
            carrier_surface.knots_u.clone(),
            carrier_surface.knots_v.clone(),
        ],
    })
}

/// Running census state: certified contacts plus the work accounted for.
struct Census<'a> {
    limits: SsWireCrossingLimits,
    authority: Authority<'a>,
    policy: SsAlgebraicPointLimits,
    fiber: DeflatedSsFiberLimits,
    crossings: Vec<CertifiedWireCrossing>,
    charts: usize,
    excluded: usize,
}

impl<'a> Census<'a> {
    fn new(limits: SsWireCrossingLimits, authority: Authority<'a>) -> Self {
        let policy = SsAlgebraicPointLimits {
            bisections: limits.branch.point.bisections,
            clock: limits.branch.point.clock,
            geometry: limits.geometry,
        };
        let fiber = DeflatedSsFiberLimits {
            max_interval_operations: limits.geometry.interval_operations,
            projection: limits.geometry.projection,
            preconditioner: None,
        };
        Self {
            limits,
            authority,
            policy,
            fiber,
            crossings: Vec::new(),
            charts: 0,
            excluded: 0,
        }
    }

    /// Census one owned chart over every third-surface span the bound contour
    /// visits, so no triple point of the carrier pair can escape the domain.
    fn chart(
        &mut self,
        edge: &OriginalSsRootEdge,
        index: usize,
        b: &[OriginalSsRootEdge],
    ) -> Result<()> {
        let chart = edge
            .curve()
            .qualify_third_surface_chart(self.limits.algebra, self.fiber)?;
        let original = chart
            .original_deflated_span_ideal()
            .ok_or_else(|| crate::input("Crossing census chart lost its original spans"))?;
        let (spans, window) = (original.spans(), edge.parameter_bounds());
        // Owned locally so the census can record evidence while iterating.
        for &third in &self.authority.third_spans.clone() {
            if self.charts == self.limits.max_charts {
                return Err(crate::resource("Wire crossing census allowance exhausted"));
            }
            self.charts += 1;
            let candidates = Arc::new(
                chart
                    .third_surface_candidates(self.authority.other, third, self.limits.algebra)
                    .map_err(|error| {
                        if error.code == crate::INVALID_INPUT {
                            crate::input("Wire crossing census needs an original span graph")
                        } else {
                            error
                        }
                    })?,
            );
            let branch = QualifiedSsThirdSurfaceBranchCensus::qualify(
                candidates,
                chart.clone(),
                self.limits.branch,
            )?;
            for entry in branch.entries() {
                let SsThirdSurfaceBranchEntry::Inside(witness) = entry else {
                    self.excluded += 1;
                    continue;
                };
                self.contact(witness, edge, index, &spans, &window, b)?;
            }
        }
        Ok(())
    }

    /// Classify one certified triple point: a crossing needs a strictly interior
    /// contact on exactly one edge of each contour, anything else is either
    /// excluded evidence or an explicit refusal.
    #[allow(clippy::too_many_arguments)]
    fn contact(
        &mut self,
        witness: &Arc<QualifiedSsThirdSurfacePoint>,
        edge: &OriginalSsRootEdge,
        index: usize,
        spans: &[usize; 4],
        window: &[Q; 2],
        b: &[OriginalSsRootEdge],
    ) -> Result<()> {
        let owner = Arc::new(witness.point().with_query_policy(self.policy)?);
        let first_port = match bind_original_ss_port(
            owner,
            edge.curve().clone(),
            [0; 4],
            self.limits.geometry,
        ) {
            Ok(port) => port,
            Err(error) if error.code == crate::INVALID_INPUT => {
                self.excluded += 1;
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        if !strictly_inside(&first_port, window) {
            self.excluded += 1;
            return check(
                !touches(&first_port, window),
                "Wire crossing coincides with a first contour vertex",
            );
        }
        let mut hits = Vec::new();
        for (second_edge, other) in b.iter().enumerate() {
            let port = match bind_original_ss_third_port(
                witness.clone(),
                other.curve().clone(),
                self.authority.roles,
                self.limits.geometry,
            ) {
                Ok(port) => port,
                Err(error) if error.code == crate::INVALID_INPUT => continue,
                Err(error) => return Err(error),
            };
            let range = other.parameter_bounds();
            if strictly_inside(&port, &range) {
                hits.push((second_edge, port));
            } else if touches(&port, &range) {
                return Err(crate::input(
                    "Wire crossing coincides with a second contour vertex",
                ));
            }
        }
        let [hit] = hits.as_slice() else {
            check(
                hits.is_empty(),
                "Wire crossing lies in multiple second contour windows",
            )?;
            self.excluded += 1;
            return Ok(());
        };
        // The same triple point can be censused from two overlapping charts.
        // Only an identical contact on both contours aliases.
        if let Some(prior) = self.crossings.iter().find(|prior| {
            prior.edge[1] == hit.0 && prior.ports[1].parameter_bounds() == hit.1.parameter_bounds()
        }) {
            return check(
                prior.edge[0] == index
                    && prior.ports[0].parameter_bounds() == first_port.parameter_bounds(),
                "Wire crossing lies in multiple first contour windows",
            );
        }
        let slots = [2 * self.authority.carrier, 2 * self.authority.carrier + 1];
        let windows = slots.map(|slot| {
            carrier_window(
                &self.authority.knots[slot / 2],
                spans[slot],
                &witness.local_bounds()[slot],
            )
        });
        let carrier_uv = [windows[0].clone()?, windows[1].clone()?];
        self.crossings.push(CertifiedWireCrossing {
            witness: witness.clone(),
            carrier_uv,
            ports: [first_port, hit.1.clone()],
            edge: [index, hit.0],
        });
        check(
            self.crossings.len() <= self.limits.max_crossings,
            "Wire crossing count exceeded its allowance",
        )
    }

    /// Contacts are ordered along each contour, and two contacts never share a
    /// clock window on the same source edge.
    fn ordered(&self) -> Result<()> {
        for pair in self.crossings.windows(2) {
            check(
                pair[0].edge[0] != pair[1].edge[0]
                    || pair[0].ports[0].parameter_bounds()[1]
                        < pair[1].ports[0].parameter_bounds()[0],
                "Wire crossings do not own ordered disjoint clocks on a first contour edge",
            )?;
            check(
                pair[0].edge[1] != pair[1].edge[1]
                    || pair[0].ports[1].parameter_bounds()[1]
                        < pair[1].ports[1].parameter_bounds()[0]
                    || pair[1].ports[1].parameter_bounds()[1]
                        < pair[0].ports[1].parameter_bounds()[0],
                "Wire crossings do not own disjoint clocks on a second contour edge",
            )?;
        }
        Ok(())
    }
}

/// Certify every contact of two closed original SS contours on one shared
/// carrier surface. The first contour is censused over each of its own charts
/// and over the third-surface spans visited by the second contour, so no point
/// of the carrier pair that also lies on the other contour's surface can be
/// missed; an empty crossing list therefore proves the contours do not meet
/// inside either window. Contacts at contour vertices, charts without original
/// deflated authority, mutually overlapping windows and exhausted budgets stay
/// explicit refusals rather than tolerated misses.
pub fn certify_wire_crossings(
    first: &OriginalSsRootWire,
    second: &OriginalSsRootWire,
    limits: SsWireCrossingLimits,
) -> Result<WireCrossingReport> {
    check(
        (1..=256).contains(&limits.max_charts) && (1..=256).contains(&limits.max_crossings),
        "Invalid wire crossing budget",
    )?;
    let (a, b) = (first.edges(), second.edges());
    check(
        (1..=256).contains(&a.len()) && (1..=256).contains(&b.len()),
        "Wire crossing needs bounded nonempty contours",
    )?;
    let mut census = Census::new(limits, authority(a, b)?);
    for (index, edge) in a.iter().enumerate() {
        census.chart(edge, index, b)?;
    }
    census.crossings.sort_by_key(|crossing| {
        (
            crossing.edge[0],
            crossing.ports[0].parameter_bounds()[0].clone(),
        )
    });
    census.ordered()?;
    Ok(WireCrossingReport {
        contours: [first.clone(), second.clone()],
        limits: census.limits,
        carrier: census.authority.positions,
        crossings: census.crossings,
        charts: census.charts,
        excluded: census.excluded,
    })
}

/// Lift a chart-local carrier bound into the carrier's own knot units.
fn carrier_window(knots: &[f64], span: usize, local: &[Q; 2]) -> Result<[Q; 2]> {
    let exact = |index: usize| -> Result<Q> {
        let value = *knots
            .get(index)
            .ok_or_else(|| crate::input("Missing carrier knot span"))?;
        Q::from_float(value).ok_or_else(|| crate::input("Nonfinite carrier knot"))
    };
    let offset = exact(span)?;
    let width = exact(span + 1)? - &offset;
    check(width > Q::zero(), "Empty carrier knot span")?;
    Ok(local.each_ref().map(|value| &offset + &width * value))
}

fn strictly_inside(port: &QualifiedOriginalSsPort, window: &[Q; 2]) -> bool {
    let p = port.parameter_bounds();
    &window[0] < (&p[0]).min(&p[1]) && (&p[0]).max(&p[1]) < &window[1]
}

fn touches(port: &QualifiedOriginalSsPort, window: &[Q; 2]) -> bool {
    let p = port.parameter_bounds();
    p[0] == window[0] || p[1] == window[0] || p[0] == window[1] || p[1] == window[1]
}
