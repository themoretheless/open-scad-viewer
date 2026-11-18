//! Complete third-surface census excludes additional face-boundary contacts.
use super::*;
#[derive(Clone, Copy, Debug)]
pub struct RootChordBoundaryLimits {
    pub max_censuses: usize,
    pub max_entries: usize,
    pub max_identity_queries: usize,
    pub algebra: ss::ExactSsGroebnerLimits,
    pub branch: ss::SsThirdSurfaceBranchLimits,
    pub clock: ss::SsAlgebraicClockLimits,
    pub geometry: ss::OriginalSsCurveLimits,
}
impl Default for RootChordBoundaryLimits {
    fn default() -> Self {
        Self {
            max_censuses: 4096,
            max_entries: 8192,
            max_identity_queries: 16384,
            algebra: Default::default(),
            branch: Default::default(),
            clock: Default::default(),
            geometry: Default::default(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct QualifiedRootChordBoundary {
    split: RootFaceChordSplit,
    limits: RootChordBoundaryLimits,
    censuses: Vec<Arc<ss::QualifiedSsThirdSurfaceBranchCensus>>,
    entries: usize,
    identities: usize,
}
impl QualifiedRootChordBoundary {
    /// Sufficient proof: the chord's other original surface meets the complete
    /// finite face boundary only at its two explicitly UV-bound endpoints.
    /// Periodic splits may exclude whole edges by disjoint world enclosures.
    /// Extra contacts outside the chord image may conservatively be refused.
    pub fn qualify(split: RootFaceChordSplit, limits: RootChordBoundaryLimits) -> Result<Self> {
        let chord = split.chord();
        let sources = chord.curve().source();
        let third = if split.support() == 0 {
            sources.second()
        } else {
            sources.first()
        };
        let chord_world = if split.is_periodic() {
            Some(chord.enclose(limits.geometry)?.world)
        } else {
            None
        };
        let BoundaryCensus {
            censuses,
            entries,
            identities,
        } = audit_boundary(
            split.source(),
            split.face_children()[0],
            [chord.start(), chord.end()],
            split.support(),
            third,
            split.is_periodic(),
            chord_world,
            &[],
            limits,
        )?;
        Ok(Self {
            split,
            limits,
            censuses,
            entries,
            identities,
        })
    }
    pub fn split(&self) -> &RootFaceChordSplit {
        &self.split
    }
    pub fn censuses(&self) -> &[Arc<ss::QualifiedSsThirdSurfaceBranchCensus>] {
        &self.censuses
    }
    pub fn entries(&self) -> usize {
        self.entries
    }
    pub fn identity_queries(&self) -> usize {
        self.identities
    }
    pub fn reverify(&self) -> Result<()> {
        self.split.reverify()?;
        let fresh = Self::qualify(self.split.clone(), self.limits)?;
        if self.censuses.len() != fresh.censuses.len()
            || self.entries != fresh.entries
            || self.identities != fresh.identities
        {
            return Err(unproved("Chord-boundary census coverage changed"));
        }
        Ok(())
    }
}

struct BoundaryCensus {
    censuses: Vec<Arc<ss::QualifiedSsThirdSurfaceBranchCensus>>,
    entries: usize,
    identities: usize,
}

fn audit_boundary(
    source: &RootBrep,
    face: usize,
    endpoints: [&ss::QualifiedOriginalSsPort; 2],
    support: usize,
    third: &Surface,
    periodic: bool,
    chord_world: Option<[[f64; 2]; 3]>,
    path_bounds: &[[[f64; 2]; 3]],
    limits: RootChordBoundaryLimits,
) -> Result<BoundaryCensus> {
    if limits.max_censuses == 0
        || limits.max_censuses > 16384
        || limits.max_entries == 0
        || limits.max_entries > 65536
        || limits.max_identity_queries == 0
        || limits.max_identity_queries > 131072
    {
        return Err(unproved("Invalid chord-boundary census budget"));
    }
    let spans: Vec<_> = (third.degree_u..third.control_points.len())
        .flat_map(|u| {
            (third.degree_v..third.control_points[0].len()).filter_map(move |v| {
                (third.knots_u[u] < third.knots_u[u + 1] && third.knots_v[v] < third.knots_v[v + 1])
                    .then_some([u, v])
            })
        })
        .collect();
    let t = source.topology();
    let f = t
        .faces
        .get(face)
        .ok_or_else(|| unproved("Missing boundary census face"))?;
    let count = std::iter::once(f.outer)
        .chain(f.holes.iter().copied())
        .map(|i| t.loops[i].coedges.len())
        .sum::<usize>();
    if spans.is_empty()
        || count
            .checked_mul(spans.len())
            .is_none_or(|n| n > limits.max_censuses)
    {
        return Err(unproved(
            "Complete chord-boundary span census exceeds budget",
        ));
    }
    let mut censuses = Vec::new();
    let mut entries = 0;
    let mut identities = 0;
    for id in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
        for c in &t.loops[id].coedges {
            let edge = &t.edges[c.edge].curve;
            let range = edge.curve().original_clock_bounds(&edge.parameter_bounds())?;
            if let Some(chord_bounds) = chord_world {
                let bounds = edge.enclose(limits.geometry)?.world;
                if bounds
                    .iter()
                    .zip(chord_bounds)
                    .any(|(edge, chord)| edge[1] < chord[0] || chord[1] < edge[0])
                {
                    continue;
                }
            }
            let chart = edge.curve().qualify_third_surface_chart(
                limits.algebra, ss::DeflatedSsFiberLimits {
                    max_interval_operations: limits.geometry.interval_operations,
                    projection: limits.geometry.projection,
                    ..Default::default()
                },
            )?;
            for &span in &spans {
                let candidates = Arc::new(chart.third_surface_candidates(
                    third,
                    span,
                    limits.algebra,
                )?);
                let census = Arc::new(ss::QualifiedSsThirdSurfaceBranchCensus::qualify(
                    candidates,
                    chart.clone(),
                    limits.branch,
                )?);
                for entry in census.entries() {
                    if entries == limits.max_entries {
                        return Err(unproved("Chord-boundary root-entry budget exhausted"));
                    }
                    entries += 1;
                    if !entry.is_inside() {
                        continue;
                    }
                    let contact = entry.point().with_query_policy(ss::SsAlgebraicPointLimits {
                        bisections: limits.branch.point.bisections,
                        clock: limits.clock,
                        geometry: limits.geometry,
                    })?;
                    let bounds = chart.original_clock_bounds(&contact.clock_bounds()?)?;
                    if bounds[1] < range[0] || range[1] < bounds[0] {
                        continue;
                    }
                    if !path_bounds.is_empty()
                        && let Ok(enclosure) = contact.enclose(limits.geometry)
                        && path_bounds.iter().all(|segment| boxes_disjoint(&enclosure.world, segment))
                    {
                        continue;
                    }
                    let mut allowed = false;
                    for endpoint in endpoints {
                        if identities == limits.max_identity_queries {
                            return Err(unproved(
                                "Chord-boundary endpoint identity budget exhausted",
                            ));
                        }
                        identities += 1;
                        if endpoint.point().same_source_point_in_charts(
                            &contact,
                            limits.clock,
                            limits.geometry,
                        )? {
                            let stored = [edge.start(), edge.end()]
                                .into_iter()
                                .find(|port| port.point().same_selector(endpoint.point()));
                            let rebound;
                            let port = if let Some(port) = stored {
                                port
                            } else {
                                rebound = ss::bind_original_ss_port(
                                    endpoint.point().clone(),
                                    edge.curve().clone(),
                                    [0; 4],
                                    limits.geometry,
                                )?;
                                &rebound
                            };
                            if periodic {
                                qualify_root_uv_joint_period_delta(
                                    port,
                                    c.pcurve.support,
                                    endpoint,
                                    support,
                                )?;
                            } else {
                                qualify_root_uv_joint(port, c.pcurve.support, endpoint, support)?;
                            }
                            allowed = true;
                            break;
                        }
                    }
                    if !allowed {
                        return Err(unproved(
                            "Additional or unresolved original face-boundary contact with chord surface",
                        ));
                    }
                }
                censuses.push(census);
            }
        }
    }
    Ok(BoundaryCensus {
        censuses,
        entries,
        identities,
    })
}

fn boxes_disjoint(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    a.iter().zip(b).any(|(x, y)| x[1] < y[0] || y[1] < x[0])
}

/// Require a complete original outer/hole boundary census for a chain cut
/// by one other surface. Contacts proved disjoint from every finite segment
/// are ignored. A contact whose enclosures overlap still requires proof.
pub fn qualify_root_face_path_boundary(
    source: &RootBrep,
    face: usize,
    chain: &[ss::OriginalSsRootEdge],
    support: usize,
    limits: RootChordBoundaryLimits,
) -> Result<()> {
    if !(1..=256).contains(&chain.len()) || support >= 2 {
        return Err(unproved("Invalid boundary census path or support"));
    }
    let f = source
        .topology()
        .faces
        .get(face)
        .ok_or_else(|| unproved("Missing boundary census face"))?;
    let pair = chain[0].curve().source();
    let expected = [pair.first(), pair.second()];
    if expected[support] != &f.surface
        || chain.iter().skip(1).any(|edge| {
            let pair = edge.curve().source();
            [pair.first(), pair.second()] != expected
        })
    {
        return Err(unproved(
            "Path boundary census needs the same ordered surface pair",
        ));
    }
    let path_bounds = chain
        .iter()
        .map(|edge| edge.enclose(limits.geometry).map(|bounds| bounds.world))
        .collect::<nurbs_core::Result<Vec<_>>>()?;
    audit_boundary(
        source,
        face,
        [chain[0].start(), chain[chain.len() - 1].end()],
        support,
        expected[1 - support],
        false,
        None,
        &path_bounds,
        limits,
    )
    .map(|_| ())
}
