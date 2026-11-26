//! Complete transverse boundary-intersection graphs for admitted original
//! carriers and trims. No retained-solid or ordinary-Model authoring authority.
use super::*;
use nurbs_core::{ss_intersection as ss, trim_domain::Location};
use std::sync::Arc;
mod bounds;
mod events;
mod mixed_contours;
mod mixed_endpoints;
mod mixed_face_paths;
mod mixed_shell;
pub use mixed_contours::{
    ExactMixedCoedge, ExactMixedCoedgeOrigin, ExactMixedContour, ExactMixedFaceContours,
    ExactMixedFaceRegion, ExactMixedRegionMaterial, certify_mixed_face_contours,
    certify_mixed_face_regions, certify_mixed_region_material,
};
pub use mixed_endpoints::ExactMixedEndpoint;
pub use mixed_face_paths::{ExactMixedFaceCut, ExactMixedFaceCutEnd, certify_mixed_face_cut_paths};
pub use mixed_shell::{
    ExactMixedBooleanShell, ExactMixedShellCoedge, ExactMixedShellFace, author_mixed_boolean_model, author_mixed_boolean_with_flux,
    certify_mixed_boolean_shell,
};
mod pairs;
mod physical;
use physical::Physical;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NurbsGraphLimits {
    /// Existing source-atlas gates retain their own bounded proof budgets.
    pub source_depth: u8,
    /// Shared face-root queries and trim anchor classifications.
    pub max_cells: usize,
    /// Shared SS discovery/replays, physical endpoints and anchor roots.
    pub max_rectangles: usize,
    /// Reported exact queried trim-edge/carrier identity work.
    pub max_exact_work: u64,
    /// Distinct curve/carrier roots, including those outside actual trims.
    pub max_roots: usize,
}
impl Default for NurbsGraphLimits {
    fn default() -> Self {
        Self {
            source_depth: 1,
            max_cells: 1000000,
            max_rectangles: 1000000,
            max_exact_work: 1000000,
            max_roots: 512,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OriginalRootKey {
    pub operand: usize,
    pub edge: usize,
    pub other_face: usize,
    /// Rank in the complete strictly ordered original curve/surface census.
    pub rank: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub enum GraphEndpoint {
    Natural { branch: usize, end: usize },
    Boundary(OriginalRootKey),
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalGraphEvent {
    pub key: OriginalRootKey,
    pub branch: usize,
    /// All original fiber charts whose root enclosure can contain this point.
    pub charts: Vec<usize>,
    pub parameter_box: [[f64; 2]; 4],
    pub station: [f64; 2],
    pub inside_other: bool,
    /// Original edge traversal against the oriented other face.
    pub crossing_sign: i8,
    pub edge_parameter: [f64; 2],
    /// Certified original root enclosure, never an authored/snapped vertex.
    pub world_box: [[f64; 2]; 3],
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalGraphPiece {
    pub branch: usize,
    pub endpoints: [GraphEndpoint; 2],
    /// A verified root enclosure, not a midpoint containment guess.
    pub anchor: f64,
    pub anchor_box: [[f64; 2]; 4],
    /// Membership in the two FACE trim domains, not inside-solid labels.
    pub inside: [bool; 2],
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalFacePairGraph {
    pub faces: [usize; 2],
    pub separating_axis: Option<usize>,
    pub source_order_swapped: bool,
    pub branches: Vec<ss::OriginalPhysicalFiberBranch>,
    pub events: Vec<OriginalGraphEvent>,
    /// ALL pieces, including those excluded by actual original trims.
    pub pieces: Vec<OriginalGraphPiece>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalIntersectionArc {
    pub pair: usize,
    pub piece: usize,
    pub vertices: [usize; 2],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalIntersectionCycle {
    /// Signed one-based arc IDs in traversal order. This is not a
    /// material-left or outward orientation for Boolean authoring.
    pub arcs: Vec<i32>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NurbsGraphWork {
    pub cells: usize,
    /// Charged discovery/replay/endpoint/anchor rectangles. Failed physical
    /// assembly reserves its complete offered endpoint allowance.
    /// Injectivity/source-atlas gates retain their own fixed native bounds.
    pub rectangles: usize,
    pub exact_work: u64,
    pub queries: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct NurbsIntersectionGraphCertificate {
    pub version: u32,
    pub sources: [String; 2],
    pub limits: NurbsGraphLimits,
    pub atlases: [SourceAtlasCertificate; 2],
    pub face_bounds: [Vec<[[f64; 2]; 3]>; 2],
    pub pairs: Vec<OriginalFacePairGraph>,
    pub vertices: Vec<OriginalRootKey>,
    pub arcs: Vec<OriginalIntersectionArc>,
    pub cycles: Vec<OriginalIntersectionCycle>,
    pub work: NurbsGraphWork,
}
pub struct QualifiedNurbsIntersectionGraph {
    certificate: NurbsIntersectionGraphCertificate,
}
impl QualifiedNurbsIntersectionGraph {
    pub fn certificate(&self) -> &NurbsIntersectionGraphCertificate {
        &self.certificate
    }
    pub fn vertex_enclosure(&self, vertex: usize) -> Result<[[f64; 2]; 3]> {
        let key = self
            .certificate
            .vertices
            .get(vertex)
            .ok_or_else(|| fail("missing original intersection vertex"))?;
        self.certificate
            .pairs
            .iter()
            .flat_map(|p| &p.events)
            .find(|e| &e.key == key)
            .map(|e| e.world_box)
            .ok_or_else(|| fail("original vertex lost its source root enclosure"))
    }
    pub fn reverify(&self, a: &Model, b: &Model) -> Result<()> {
        verify_nurbs_intersection_graph(a, b, &self.certificate).map(|_| ())
    }
}
struct Build<'a> {
    models: [&'a Model; 2],
    limits: NurbsGraphLimits,
    work: NurbsGraphWork,
    queries: BTreeMap<(usize, usize, usize), Arc<crate::face_crossings::Report>>,
    proved_lifts: BTreeSet<(usize, usize, usize)>,
}
fn axis(a: ss::FiberAxis) -> usize {
    match a {
        ss::FiberAxis::FirstU => 0,
        ss::FiberAxis::FirstV => 1,
        ss::FiberAxis::SecondU => 2,
        ss::FiberAxis::SecondV => 3,
    }
}
fn image(f: &ss::QualifiedFiber) -> [[f64; 2]; 4] {
    let mut b = f.domain();
    let mut j = 0;
    for k in 0..4 {
        if k != axis(f.free_axis()) {
            b[k] = f.report().root_image.unwrap()[j];
            j += 1;
        }
    }
    b
}
impl Build<'_> {
    fn cells(&self) -> Result<usize> {
        self.limits
            .max_cells
            .checked_sub(self.work.cells)
            .filter(|&n| n > 0)
            .map(|n| n.min(100000))
            .ok_or_else(|| fail("intersection graph cell budget exhausted"))
    }
    fn rectangles(&self) -> Result<usize> {
        self.limits
            .max_rectangles
            .checked_sub(self.work.rectangles)
            .filter(|&n| n > 0)
            .map(|n| n.min(100000))
            .ok_or_else(|| fail("intersection graph rectangle budget exhausted"))
    }
}
/// Original finite BRep edge events bound to an ordered mixed-clock SS arc.
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalMixedArcEvent {
    pub root: OriginalRootKey,
    pub component: usize,
    pub segment: usize,
    pub station: [f64; 2],
    pub parameter_box: [[f64; 2]; 4],
    pub inside_other: bool,
    pub crossing_sign: i8,
    pub edge_parameter: [f64; 2],
    pub world_box: [[f64; 2]; 3],
}

/// Census actual original trim events for a face pair and locate them on
/// complete embedded open arcs, with no nearest-segment matching.
pub fn certify_mixed_face_pair_events(
    models: [&Model; 2],
    faces: [usize; 2],
    limits: NurbsGraphLimits,
) -> Result<Vec<OriginalMixedArcEvent>> {
    Ok(mixed_face_pair(models, faces, limits, false)?.0)
}

#[derive(Clone, Debug, PartialEq)]
pub enum OriginalMixedEndpoint {
    ArcVertex { component: usize, vertex: usize },
    Boundary(OriginalRootKey),
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalMixedArcPiece {
    pub component: usize,
    pub segment: usize,
    pub endpoints: [OriginalMixedEndpoint; 2],
    pub exact_endpoints: [Option<ExactMixedEndpoint>; 2],
    /// Consecutive exact world and two UV line segments on affine knot cells.
    pub exact_trace: Option<Vec<ExactMixedEndpoint>>,
    pub inside: [bool; 2],
    pub anchor_box: [[f64; 2]; 4],
}

/// Partition every embedded segment using all original finite boundary
/// events, retaining the two trim labels and exact endpoint ownership.
pub fn certify_mixed_face_pair_pieces(
    models: [&Model; 2],
    faces: [usize; 2],
    limits: NurbsGraphLimits,
) -> Result<Vec<OriginalMixedArcPiece>> {
    Ok(mixed_face_pair(models, faces, limits, true)?.1)
}

fn mixed_face_pair(
    models: [&Model; 2],
    faces: [usize; 2],
    limits: NurbsGraphLimits,
    partition: bool,
) -> Result<(Vec<OriginalMixedArcEvent>, Vec<OriginalMixedArcPiece>)> {
    for (model, face) in models.iter().zip(faces) {
        model.validate()?;
        if model.faces.get(face).is_none() {
            return Err(fail("missing mixed intersection face"));
        }
    }
    let mut build = Build {
        models,
        limits,
        work: Default::default(),
        queries: Default::default(),
        proved_lifts: Default::default(),
    };
    mixed_face_pair_with_build(&mut build, faces, partition)
}

fn mixed_face_pair_with_build(
    build: &mut Build<'_>,
    faces: [usize; 2],
    partition: bool,
) -> Result<(Vec<OriginalMixedArcEvent>, Vec<OriginalMixedArcPiece>)> {
    let models = build.models;
    let source = ss::FiberSources::new(
        &models[0].faces[faces[0]].surface,
        &models[1].faces[faces[1]].surface,
    )?;
    let discovered = ss::discover_fiber_surfaces(
        &source,
        ss::FiberDiscoveryLimits {
            coverage: ss::CoverageLimits {
                max_cells: 4096,
                max_rectangles: build.rectangles()?,
                max_depth: 24,
            },
            max_fibers: 64,
        },
    )?;
    build.work.rectangles += discovered.report().rectangles;
    let atlas = discovered
        .into_atlas()
        .ok_or_else(|| fail("mixed arc original atlas remains unproved"))?;
    let linked = ss::connect_discovered_fiber_atlas(
        Arc::new(atlas),
        ss::DiscoveredComponentLimits {
            max_rectangles: build.rectangles()?,
            max_bridges: 64,
        },
    )?;
    build.work.rectangles += linked.rectangles();
    let owner = Arc::new(
        linked
            .into_components()
            .ok_or_else(|| fail("mixed arc components remain unproved"))?,
    );
    if owner.components().is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut arcs = Vec::new();
    let mut segments = Vec::new();
    for component in 0..owner.components().len() {
        let replay = owner.rectangles();
        // Each endpoint census and transition search has its own allowance.
        let work = build.rectangles()?.saturating_sub(replay).saturating_sub(1) / 3;
        let work = work.min(1024);
        if work == 0 {
            return Err(fail(
                "mixed arc replay and endpoint rectangle budget exhausted",
            ));
        }
        build.work.rectangles += 3 * work + replay;
        let arc = ss::QualifiedEmbeddedOpenFiberArc::qualify(
            owner.clone(),
            component,
            work,
            Default::default(),
        )?;
        for (segment, edge) in arc.edges().iter().enumerate() {
            let enclosure = edge.enclose(ss::OriginalSsCurveLimits {
                native_rectangles: build.rectangles()?,
                ..Default::default()
            })?;
            build.work.rectangles += enclosure.native_rectangles;
            segments.push((
                component,
                segment,
                axis(edge.curve().free_axis()),
                enclosure.uv,
            ));
        }
        arcs.push(arc);
    }
    let events = events::collect_with_locations(build, faces, |_side, _edge, _rank, point| {
        let mut candidates = segments.iter().filter(|(_, _, _, uv)| {
            (0..4).all(|k| uv[k][0] <= point[k][1] && point[k][0] <= uv[k][1])
        });
        let &(component, segment, clock, uv) = candidates
            .next()
            .ok_or_else(|| fail("original boundary root misses all mixed arc segments"))?;
        if candidates.next().is_some() {
            return Err(fail(
                "original boundary root has multiple possible mixed arc segments",
            ));
        }
        Ok((
            component,
            vec![segment],
            [
                uv[clock][0].max(point[clock][0]),
                uv[clock][1].min(point[clock][1]),
            ],
        ))
    })?;
    let events: Vec<_> = events
        .into_iter()
        .map(|event| OriginalMixedArcEvent {
            root: event.key,
            component: event.branch,
            segment: event.charts[0],
            station: event.station,
            parameter_box: event.parameter_box,
            inside_other: event.inside_other,
            crossing_sign: event.crossing_sign,
            edge_parameter: event.edge_parameter,
            world_box: event.world_box,
        })
        .collect();
    let pieces = if partition {
        mixed_pieces(build, faces, &arcs, &events)?
    } else {
        Vec::new()
    };
    Ok((events, pieces))
}

fn mixed_pieces(
    build: &mut Build<'_>,
    faces: [usize; 2],
    arcs: &[ss::QualifiedEmbeddedOpenFiberArc],
    events: &[OriginalMixedArcEvent],
) -> Result<Vec<OriginalMixedArcPiece>> {
    use num_rational::BigRational;
    use num_traits::ToPrimitive;
    let domains = [
        crate::face_domain::FaceDomain::new(build.models[0], faces[0], 1e-8)?,
        crate::face_domain::FaceDomain::new(build.models[1], faces[1], 1e-8)?,
    ];
    let mut pieces = Vec::new();
    for (component, arc) in arcs.iter().enumerate() {
        for (segment, edge) in arc.edges().iter().enumerate() {
            let [low, high] = edge.parameter_bounds();
            let mut nodes = Vec::new();
            let make_vertex = |vertex| OriginalMixedEndpoint::ArcVertex { component, vertex };
            let mut start = make_vertex(segment + usize::from(!edge.forward()));
            let mut finish = make_vertex(segment + usize::from(edge.forward()));
            let station_low = low
                .to_f64()
                .ok_or_else(|| fail("mixed arc endpoint overflow"))?;
            let station_high = high
                .to_f64()
                .ok_or_else(|| fail("mixed arc endpoint overflow"))?;
            let q = |x| BigRational::from_float(x).unwrap();
            for event in events
                .iter()
                .filter(|event| event.component == component && event.segment == segment)
            {
                let [a, b] = event.station;
                let endpoint = OriginalMixedEndpoint::Boundary(event.root.clone());
                if a == b && q(a) == low && matches!(start, OriginalMixedEndpoint::ArcVertex { .. })
                {
                    start = endpoint;
                } else if a == b
                    && q(b) == high
                    && matches!(finish, OriginalMixedEndpoint::ArcVertex { .. })
                {
                    finish = endpoint;
                } else if low < q(a) && q(b) < high {
                    nodes.push((event.station, endpoint));
                } else {
                    return Err(fail(
                        "mixed trim event is not proved interior or exactly at a segment end",
                    ));
                }
            }
            nodes.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            let inner_low = if q(station_low) < low {
                station_low.next_up()
            } else {
                station_low
            };
            let inner_high = if q(station_high) > high {
                station_high.next_down()
            } else {
                station_high
            };
            nodes.insert(0, ([inner_low; 2], start));
            nodes.push(([inner_high; 2], finish));
            if !edge.forward() {
                nodes.reverse();
            }
            for ends in nodes.windows(2) {
                let (lo, hi) = if edge.forward() {
                    (ends[0].0[1], ends[1].0[0])
                } else {
                    (ends[1].0[1], ends[0].0[0])
                };
                let t = lo * 0.5 + hi * 0.5;
                if !(lo < t && t < hi) {
                    return Err(fail(
                        "mixed trim interval has no strictly ordered interior station",
                    ));
                }
                let bounds = edge.curve().enclose(
                    [t; 2],
                    ss::OriginalSsCurveLimits {
                        native_rectangles: build.rectangles()?,
                        ..Default::default()
                    },
                )?;
                build.work.rectangles += bounds.native_rectangles;
                let mut inside = [false; 2];
                for side in 0..2 {
                    let report = domains[side].classify(
                        [bounds.uv[2 * side], bounds.uv[2 * side + 1]],
                        build.cells()?,
                    )?;
                    build.work.cells += report.cells;
                    inside[side] = match (report.location, report.winding) {
                        (Location::Inside, Some(1)) => true,
                        (Location::Outside, Some(0)) => false,
                        _ => return Err(fail("mixed arc trim station remains unclassified")),
                    };
                }
                let mut exact_endpoints = [None, None];
                if inside == [true, true] {
                    for (index, (_, endpoint)) in ends.iter().enumerate() {
                        let root_box = match endpoint {
                            OriginalMixedEndpoint::Boundary(key) => {
                                events
                                    .iter()
                                    .find(|event| event.root == *key)
                                    .ok_or_else(|| fail("missing mixed boundary event box"))?
                                    .parameter_box
                            }
                            OriginalMixedEndpoint::ArcVertex { .. } => {
                                let port = if index == 0 { edge.start() } else { edge.end() };
                                let enclosure =
                                    port.point().enclose(ss::OriginalSsCurveLimits {
                                        native_rectangles: build.rectangles()?,
                                        ..Default::default()
                                    })?;
                                build.work.rectangles += enclosure.native_rectangles;
                                enclosure.uv
                            }
                        };
                        exact_endpoints[index] = mixed_endpoints::recover(
                            [
                                &build.models[0].faces[faces[0]].surface,
                                &build.models[1].faces[faces[1]].surface,
                            ],
                            root_box,
                        );
                    }
                }
                let exact_trace = match &exact_endpoints {
                    [Some(a), Some(b)] => mixed_endpoints::trace(
                        [
                            &build.models[0].faces[faces[0]].surface,
                            &build.models[1].faces[faces[1]].surface,
                        ],
                        edge.curve().coordinate_domain(),
                        axis(edge.curve().free_axis()),
                        [a, b],
                    ),
                    _ => None,
                };
                pieces.push(OriginalMixedArcPiece {
                    component,
                    segment,
                    endpoints: [ends[0].1.clone(), ends[1].1.clone()],
                    exact_endpoints,
                    exact_trace,
                    inside,
                    anchor_box: bounds.uv,
                });
            }
        }
    }
    Ok(pieces)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OriginalMixedNetworkVertex {
    OriginalRoot(OriginalRootKey),
    ArcJoint {
        faces: [usize; 2],
        component: usize,
        vertex: usize,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalMixedNetworkArc {
    pub faces: [usize; 2],
    pub piece: OriginalMixedArcPiece,
    pub vertices: [usize; 2],
}
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalMixedIntersectionNetwork {
    pub vertices: Vec<OriginalMixedNetworkVertex>,
    pub arcs: Vec<OriginalMixedNetworkArc>,
    pub cycles: Vec<OriginalIntersectionCycle>,
}

/// Prove the active contour network over all source face pairs. Join
/// different pairs only through identical original edge/root identities.
pub fn certify_mixed_intersection_network(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
) -> Result<OriginalMixedIntersectionNetwork> {
    for model in models {
        model.validate()?;
        if !(1..=16).contains(&model.faces.len()) {
            return Err(fail("mixed intersection network face budget exhausted"));
        }
        atlas::boolean::source_boundary(model)?;
        certify_source_atlas(model, limits.source_depth)?;
    }
    let bounds = [bounds::model(models[0])?, bounds::model(models[1])?];
    let mut build = Build {
        models,
        limits,
        work: Default::default(),
        queries: Default::default(),
        proved_lifts: Default::default(),
    };
    let mut output = OriginalMixedIntersectionNetwork {
        vertices: Vec::new(),
        arcs: Vec::new(),
        cycles: Vec::new(),
    };
    let mut index = BTreeMap::new();
    for (a, first) in bounds[0].iter().enumerate() {
        for (b, second) in bounds[1].iter().enumerate() {
            if (0..3)
                .any(|axis| first[axis][1] < second[axis][0] || second[axis][1] < first[axis][0])
            {
                continue;
            }
            let faces = [a, b];
            let (events, pieces) =
                mixed_face_pair_with_build(&mut build, faces, true).map_err(|error| {
                    fail(&format!(
                        "mixed network face pair {faces:?}: {}",
                        error.message
                    ))
                })?;
            for piece in pieces
                .into_iter()
                .filter(|piece| piece.inside == [true, true])
            {
                let mut ends = [0; 2];
                for (end, index_out) in piece.endpoints.iter().zip(&mut ends) {
                    let key = match end {
                        OriginalMixedEndpoint::ArcVertex { component, vertex } => {
                            OriginalMixedNetworkVertex::ArcJoint {
                                faces,
                                component: *component,
                                vertex: *vertex,
                            }
                        }
                        OriginalMixedEndpoint::Boundary(key) => {
                            if !events
                                .iter()
                                .any(|event| event.root == *key && event.inside_other)
                            {
                                return Err(fail(
                                    "mixed network boundary endpoint lacks strict other-face membership",
                                ));
                            }
                            OriginalMixedNetworkVertex::OriginalRoot(key.clone())
                        }
                    };
                    *index_out = *index.entry(key.clone()).or_insert_with(|| {
                        let id = output.vertices.len();
                        output.vertices.push(key);
                        id
                    });
                }
                if ends[0] == ends[1] {
                    return Err(fail("mixed network arc cannot reuse its endpoint"));
                }
                output.arcs.push(OriginalMixedNetworkArc {
                    faces,
                    piece,
                    vertices: ends,
                });
            }
        }
    }
    let edges = output
        .arcs
        .iter()
        .map(|arc| arc.vertices)
        .collect::<Vec<_>>();
    output.cycles = pairs::walk_cycles(&edges, output.vertices.len())?;
    Ok(output)
}

mod build;
pub use build::{certify_nurbs_intersection_graph, verify_nurbs_intersection_graph};

/// Proposal-only sampling. Every resulting saved curve needs a fresh exact
/// coefficient identity; root enclosures alone never authorize authoring.
pub(super) fn proposal_samples(
    models: [&Model; 2],
    graph: &QualifiedNurbsIntersectionGraph,
    pair: usize,
    requests: &[(usize, f64)],
) -> Result<Vec<[[f64; 2]; 4]>> {
    if requests.len() > 256 {
        return Err(fail("arc proposal sample budget exceeded"));
    }
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let c = graph.certificate();
    let faces = c
        .pairs
        .get(pair)
        .ok_or_else(|| fail("missing proposal face pair"))?
        .faces;
    let mut build = Build {
        models,
        limits: c.limits,
        work: Default::default(),
        queries: Default::default(),
        proved_lifts: Default::default(),
    };
    let owner = physical::construct(&mut build, faces)?;
    let mut out = Vec::new();
    for &(branch, t) in requests {
        let mut point = owner.native.station(branch, t, build.rectangles()?)?;
        build.work.rectangles += point.report().rectangles;
        for _ in 0..8 {
            let raw = image(&point);
            let free = axis(point.free_axis());
            let old = point.domain();
            if (0..4)
                .filter(|&k| k != free)
                .all(|k| raw[k][1] - raw[k][0] < 1e-11)
            {
                break;
            }
            let proposed = std::array::from_fn(|k| {
                if k == free {
                    raw[k]
                } else {
                    let pad = (old[k][1] - old[k][0]) * 0.125;
                    [
                        (raw[k][0] - pad).max(old[k][0]),
                        (raw[k][1] + pad).min(old[k][1]),
                    ]
                }
            });
            let attempt = point.source().certify(
                proposed,
                point.free_axis(),
                ss::FiberLimits {
                    max_rectangles: build.rectangles()?,
                    preconditioner: None,
                },
            )?;
            build.work.rectangles += attempt.report().rectangles;
            let Some(next) = attempt.into_fiber() else {
                break;
            };
            point = next;
        }
        out.push(owner.canonical(image(&point)));
    }
    Ok(out)
}
