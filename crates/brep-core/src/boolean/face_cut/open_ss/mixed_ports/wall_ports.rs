//! Transport an open SS endpoint through the incident side walls.
use super::*;

/// The same algebraic endpoint expressed on an adjacent bounded face.
#[derive(Debug)]
pub struct MixedNeighbourPort {
    pub face: usize,
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    pub uv: [[Q; 2]; 2],
}

pub struct MixedWallCrossing {
    pub edges: [usize; 2],
    pub parameters: [[f64; 2]; 2],
}

pub struct MixedWallIntervals {
    pub crossings: Vec<MixedWallCrossing>,
    /// One entry between each consecutive pair of algebraic stations,
    /// including the two intervals adjacent to original edge endpoints.
    pub inside_face: Vec<bool>,
}

pub struct MixedPortPlane {
    pub ports: [MixedNeighbourPort; 2],
    pub charts: [nurbs_core::analysis::exact_affine_hull::PlanarSurfaceProjection; 2],
}

impl MixedDaughterFaces<'_> {
    /// Transport both ends of the same open branch to a shared plane on
    /// the two adjacent shells, retaining each face's original UV chart.
    pub fn coplanar_port_neighbours(
        &self,
        other: &MixedDaughterFaces<'_>,
        shells: [usize; 2],
        work_per_plane: u64,
    ) -> Result<[MixedPortPlane; 2]> {
        use nurbs_core::analysis::exact_affine_hull::{
            SharedPlanarProjectionOutcome, project_coplanar_surfaces,
        };
        let rims = [self.contours.rim(), other.contours.rim()];
        if !std::ptr::eq(rims[0].ports[0].owner, rims[1].ports[0].owner)
            || rims[0].ports[0].support == rims[1].ports[0].support
        {
            return Err(invalid(
                "Expected both supports of the same mixed SS branch",
            ));
        }
        let [a, b] = self.neighbouring_ports(shells[0])?;
        let [c, d] = other.neighbouring_ports(shells[1])?;
        let project = |ports: [MixedNeighbourPort; 2]| -> Result<MixedPortPlane> {
            let surfaces = std::array::from_fn::<_, 2, _>(|i| {
                rims[i].model.faces[ports[i].face].surface.clone()
            });
            let report = project_coplanar_surfaces(&surfaces, work_per_plane)?;
            let SharedPlanarProjectionOutcome::Projected(projected) = report.outcome else {
                return Err(unproven(
                    "Adjacent mixed port faces lack a shared plane proof",
                ));
            };
            Ok(MixedPortPlane {
                ports,
                charts: projected
                    .try_into()
                    .map_err(|_| invalid("Expected two projected faces"))?,
            })
        };
        Ok([project([a, c])?, project([b, d])?])
    }

    /// Intersect the incoming original edge with every boundary of the
    /// opposing neighbour. Sort only if all root intervals are disjoint.
    pub fn neighbouring_wall_intervals(
        &self,
        other: &MixedDaughterFaces<'_>,
        shells: [usize; 2],
        tolerance: f64,
        cells_per_pair: usize,
        work_per_plane: u64,
    ) -> Result<[MixedWallIntervals; 2]> {
        let planes = self.coplanar_port_neighbours(other, shells, work_per_plane)?;
        let first = self.contours.rim().model;
        let second = other.contours.rim().model;
        let inspect = |plane: MixedPortPlane| -> Result<MixedWallIntervals> {
            let [incoming, adjacent] = plane.ports;
            let chart = &plane.charts[0];
            let project = |curve: &nurbs_core::curve::Curve| -> Result<nurbs_core::curve::Curve> {
                let mut projected = curve.clone();
                let [i, j] = chart.retained_axes;
                for p in &mut projected.control_points {
                    let rational = |axis: usize| {
                        Q::from_float(p[axis])
                            .ok_or_else(|| invalid("Nonfinite wall edge control point"))
                    };
                    let lift = &chart.offset
                        + &chart.slopes[0] * rational(i)?
                        + &chart.slopes[1] * rational(j)?;
                    if lift != rational(chart.omitted_axis)? {
                        return Err(unproven("Wall edge leaves the common carrier plane"));
                    }
                    *p = vec![p[i], p[j], 0.];
                }
                Ok(projected)
            };
            let incoming_curve = project(&first.edges[incoming.edge].curve)?;
            let face = &second.faces[adjacent.face];
            let mut out = Vec::new();
            let mut rings = Vec::new();
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let mut ring = Vec::new();
                for c in &second.loops[wire].coedges {
                    if c.trim().is_some() {
                        return Err(unproven(
                            "Wall crossing needs a full original neighbour edge",
                        ));
                    }
                    let mut boundary = project(&second.edges[c.edge].curve)?;
                    let hit = nurbs_core::intersection::intersect_curve_curve_certified_report(
                        &incoming_curve,
                        &boundary,
                        tolerance,
                        cells_per_pair,
                    )?;
                    if !hit.complete || hit.identical_parameter_overlap {
                        return Err(unproven(
                            "Wall edge pair needs additional crossing or overlap coverage",
                        ));
                    }
                    for crossing in &hit.crossings {
                        if crossing.contact != nurbs_core::intersection::ContactClass::Transverse
                            || [incoming_curve.domain(), boundary.domain()]
                                .into_iter()
                                .zip(crossing.parameters)
                                .any(|(d, r)| r[0] <= d[0] || r[1] >= d[1])
                        {
                            return Err(unproven(
                                "Wall material needs transverse interior crossings",
                            ));
                        }
                    }
                    for p in &mut boundary.control_points {
                        p.truncate(2);
                    }
                    ring.push(if c.reversed {
                        boundary.reverse()?
                    } else {
                        boundary
                    });
                    out.extend(hit.crossings.into_iter().map(|crossing| MixedWallCrossing {
                        edges: [incoming.edge, c.edge],
                        parameters: crossing.parameters,
                    }));
                }
                rings.push(ring);
            }
            out.sort_by(|a, b| a.parameters[0][0].total_cmp(&b.parameters[0][0]));
            if out
                .windows(2)
                .any(|w| w[0].parameters[0][1] >= w[1].parameters[0][0])
            {
                return Err(unproven(
                    "Wall crossings need disjoint source edge intervals",
                ));
            }
            let domain = incoming_curve.domain();
            let knots = &incoming_curve.knots;
            let n = incoming_curve.degree + 1;
            if incoming_curve.periodic
                || knots[..n].iter().any(|t| *t != domain[0])
                || knots[knots.len() - n..].iter().any(|t| *t != domain[1])
            {
                return Err(unproven(
                    "Wall material needs proven original edge endpoint controls",
                ));
            }
            let inside = |p: &[f64]| -> Result<bool> {
                let cert = crate::profile_certificate::certify_point_winding(&rings, [p[0], p[1]])?;
                Ok(cert
                    .windings
                    .iter()
                    .map(|w| w.unsigned_abs() % 2)
                    .sum::<u64>()
                    % 2
                    == 1)
            };
            let start = inside(&incoming_curve.control_points[0])?;
            let inside_face: Vec<_> = (0..=out.len()).map(|i| start ^ (i % 2 == 1)).collect();
            if inside_face.last().copied()
                != Some(inside(incoming_curve.control_points.last().unwrap())?)
            {
                return Err(unproven(
                    "Wall material crossings disagree with endpoint winding",
                ));
            }
            Ok(MixedWallIntervals {
                crossings: out,
                inside_face,
            })
        };
        let [a, b] = planes;
        Ok([inspect(a)?, inspect(b)?])
    }

    pub fn neighbouring_ports(&self, shell: usize) -> Result<[MixedNeighbourPort; 2]> {
        let neighbours = self.neighbouring_rims(shell)?;
        let rim = self.contours.rim();
        let locate = |port: &MixedPort<'_>| -> Result<MixedNeighbourPort> {
            let n = &neighbours[port.coedge];
            bind_face_port(
                rim.model,
                n.face,
                n.wire,
                n.coedge,
                port.edge_parameter.clone(),
            )
        };
        Ok([locate(&rim.ports[0])?, locate(&rim.ports[1])?])
    }
}

/// Vertex IDs belong to the target solid; crossing IDs index the ordered
/// original edge-pair root enclosures of this wall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WallNode {
    Vertex(usize),
    Crossing(usize),
}

pub struct WallEdgeUse {
    pub operand: usize,
    pub edge: usize,
    pub reversed: bool,
    pub nodes: [WallNode; 2],
}

pub struct MixedWallPartition {
    pub target_face: usize,
    /// Crossing that is the original SS endpoint on BOTH operands.
    pub branch_station: usize,
    pub inside_source_face: [bool; 2],
    pub stations: MixedWallIntervals,
    pub loops: [Vec<WallEdgeUse>; 2],
}

impl MixedDaughterFaces<'_> {
    /// Close both sides of a single through-cut against the original target
    /// rim. Each station retains both edge parameters from the certified hit.
    pub fn neighbouring_wall_partitions(
        &self,
        other: &MixedDaughterFaces<'_>,
        shells: [usize; 2],
        tolerance: f64,
        cells_per_pair: usize,
        work_per_plane: u64,
    ) -> Result<[MixedWallPartition; 2]> {
        let stations = self.neighbouring_wall_intervals(
            other,
            shells,
            tolerance,
            cells_per_pair,
            work_per_plane,
        )?;
        let target = other.contours.rim().model;
        let neighbours = self.coplanar_port_neighbours(other, shells, work_per_plane)?;
        let build = |end: usize,
                     stations: MixedWallIntervals,
                     plane: MixedPortPlane|
         -> Result<MixedWallPartition> {
            let port = &plane.ports[1];
            let face = &target.faces[port.face];
            if !face.holes.is_empty() || stations.inside_face != [false, true, false] {
                return Err(unproven(
                    "Single wall partition requires one interior through-cut and no holes",
                ));
            }
            let [a, b] = stations.crossings.as_slice() else {
                return Err(unproven("Expected two wall crossings"));
            };
            if a.edges[1] == b.edges[1] || a.edges[0] != b.edges[0] {
                return Err(unproven("Wall cut must span distinct target edges"));
            }
            // Port binding proves that the original branch endpoint lies on both
            // edges. Completeness of the crossing census makes the unique
            // surviving parameter-box candidate an identity, not a proximity test.
            let ports = [
                &self.contours.rim().ports[end],
                &other.contours.rim().ports[end],
            ];
            let mut candidates = stations.crossings.iter().enumerate().filter(|(_, hit)| {
                (0..2).all(|k| {
                    hit.edges[k] == ports[k].edge
                        && Q::from_float(hit.parameters[k][0])
                            .is_some_and(|lo| lo <= ports[k].edge_parameter[1])
                        && Q::from_float(hit.parameters[k][1])
                            .is_some_and(|hi| hi >= ports[k].edge_parameter[0])
                })
            });
            let (branch_station, _) = candidates
                .next()
                .ok_or_else(|| unproven("Wall misses original SS endpoint"))?;
            if candidates.next().is_some() {
                return Err(unproven("Ambiguous original SS endpoint on wall"));
            }
            let source = self.contours.rim().model;
            let incoming = &source.edges[a.edges[0]].curve;
            let axes = plane.charts[0].retained_axes;
            if !axes.into_iter().any(|k| {
                nurbs_core::curve_coordinate_clock::inspect(incoming, k, cells_per_pair)
                    .is_ok_and(|report| report.proven)
            }) {
                return Err(unproven("Wall partition needs an injective original cut"));
            }
            let mut loops = rim_paths(target, face.outer, [a.edges[1], b.edges[1]])?;
            for (i, walk) in loops.iter_mut().enumerate() {
                walk.push(WallEdgeUse {
                    operand: 0,
                    edge: a.edges[0],
                    reversed: i == 0,
                    nodes: [WallNode::Crossing(1 - i), WallNode::Crossing(i)],
                });
                if (0..walk.len()).any(|k| walk[k].nodes[1] != walk[(k + 1) % walk.len()].nodes[0])
                {
                    return Err(unproven("Disconnected wall partition"));
                }
            }
            let inside_source_face =
                wall_material::classify(source, &plane, target, &stations, &loops)?;
            Ok(MixedWallPartition {
                inside_source_face,
                branch_station,
                target_face: port.face,
                stations,
                loops,
            })
        };
        let [a, b] = stations;
        let [c, d] = neighbours;
        Ok([build(0, a, c)?, build(1, b, d)?])
    }
}

mod wall_material;
mod exterior;
pub use exterior::{ExteriorWallPatch,ExteriorWallNode,ExteriorWallEdge};
mod volume;
mod uncut;
mod shell;
pub use shell::{MixedTrimmedShell,MixedTrimmedShellFace,MixedShellSegment,MixedShellCurve,MixedShellVertex};
pub use uncut::MixedUncutWall;

pub struct MixedWallCapJoin {
    pub cap_daughter: usize,
    pub cap_use: usize,
    pub wall_loop: usize,
    pub wall_use: usize,
}
pub struct MixedWallCapAssembly<'a> {
    primary: ss::QualifiedSeparatedSsBranches,
    primary_face: usize,
    wall_reversed: [bool; 2],
    source_model: &'a Model,
    target_model: &'a Model,
    source_face: usize,
    opposite_pair: ss::FiberSources,
    opposite_uv: [[[Q; 2]; 4]; 2],
    pub opposite_ports: [MixedNeighbourPort; 2],
    /// Paths between wall endpoints on the opposite original rim, before
    /// adding its interior loops. Crossing indices identify the two walls.
    pub opposite_rim: [Vec<WallEdgeUse>; 2],
    pub inside_opposite_rim: usize,
    pub walls: [MixedWallPartition; 2],
    pub cap_inside: [bool; 3],
    /// One oppositely directed use of the shared original edge fragment on each wall.
    pub joins: [MixedWallCapJoin; 2],
}

impl MixedDaughterFaces<'_> {
    pub fn join_intersection_walls_to_cap<'a>(
        &self,
        cap: &MixedDaughterFaces<'a>,
        source: &'a crate::closed_solid::QualifiedClosedSolid,
        shells: [usize; 2],
        tolerance: f64,
        cells_per_pair: usize,
        work_per_plane: u64,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedWallCapAssembly<'a>> {
        if !std::ptr::eq(self.contours.rim().model, source.model()) {
            return Err(invalid(
                "Wall source differs from qualified material operand",
            ));
        }
        let walls = self.neighbouring_wall_partitions(
            cap,
            shells,
            tolerance,
            cells_per_pair,
            work_per_plane,
        )?;
        let cap_inside =
            cap.material_in_solid(source, self.contours.source_face, directions, limits)?;
        let rim = cap.contours.rim();
        let shell = &rim.model.shells[shells[1]];
        let reverse = |face| -> Result<bool> {
            let mut hits = shell.faces.iter().filter(|f| f.face == face);
            let rev = hits
                .next()
                .ok_or_else(|| unproven("Missing shell face use"))?
                .reversed;
            if hits.next().is_some() {
                return Err(unproven("Ambiguous shell face use"));
            }
            Ok(rev)
        };
        let cap_rev = reverse(cap.contours.source_face)?;
        let join = |end: usize| -> Result<MixedWallCapJoin> {
            let wall = &walls[end];
            let wall_loop = usize::from(!wall.inside_source_face[0]);
            let wall_rev = reverse(wall.target_face)?;
            let mut joined = None;
            for (id, face) in cap.faces.iter().enumerate().filter(|(k, _)| cap_inside[*k]) {
                for (cap_use, c) in face.outer.iter().enumerate() {
                    let MixedBoundaryEdge::Rim { walk, fragment } = c.edge else {
                        continue;
                    };
                    let part = &rim.walks[walk][fragment];
                    if part.edge != rim.ports[end].edge {
                        continue;
                    }
                    let convert = |node| match node {
                        MixedRimNode::Vertex(v) => Some(WallNode::Vertex(v)),
                        MixedRimNode::Port(i) if i == end => {
                            Some(WallNode::Crossing(wall.branch_station))
                        }
                        _ => None,
                    };
                    let [Some(mut start), Some(mut stop)] = part.ends.map(convert) else {
                        continue;
                    };
                    if cap_rev {
                        std::mem::swap(&mut start, &mut stop);
                    }
                    for (wall_use, e) in wall.loops[wall_loop].iter().enumerate() {
                        if e.operand != 1 || e.edge != part.edge {
                            continue;
                        }
                        let nodes = if wall_rev {
                            [e.nodes[1], e.nodes[0]]
                        } else {
                            e.nodes
                        };
                        if nodes == [stop, start]
                            && (c.reversed ^ cap_rev) != (e.reversed ^ wall_rev)
                        {
                            if joined.is_some() {
                                return Err(unproven("Multiple cap matches for a wall fragment"));
                            }
                            joined = Some(MixedWallCapJoin {
                                cap_daughter: id,
                                cap_use,
                                wall_loop,
                                wall_use,
                            });
                        }
                    }
                }
            }
            joined.ok_or_else(|| {
                unproven("Missing opposite cap and wall uses on the retained material")
            })
        };
        let joins = [join(0)?, join(1)?];
        let other_port = |wall: &MixedWallPartition| -> Result<MixedNeighbourPort> {
            let crossing = &wall.stations.crossings[1 - wall.branch_station];
            let edge = crossing.edges[1];
            let mut uses = shell.faces.iter().flat_map(|fu| {
                let f = &rim.model.faces[fu.face];
                std::iter::once(f.outer)
                    .chain(f.holes.iter().copied())
                    .flat_map(move |wire| {
                        rim.model.loops[wire]
                            .coedges
                            .iter()
                            .enumerate()
                            .filter(move |(_, c)| c.edge == edge)
                            .map(move |(index, c)| (fu, wire, index, c))
                    })
            });
            let mut pair = [uses.next(), uses.next()];
            if pair[0].is_some_and(|(u, _, _, _)| u.face != wall.target_face) {
                pair.swap(0, 1);
            }
            let [Some((wall_use, _, _, wc)), Some((other, wire, coedge, c))] = pair else {
                return Err(unproven("Opposite cap needs two original shell edge uses"));
            };
            if uses.next().is_some()
                || wall_use.face != wall.target_face
                || other.face == wall.target_face
                || other.face == cap.contours.source_face
                || c.trim().is_some()
                || (wall_use.reversed ^ wc.reversed) == (other.reversed ^ c.reversed)
            {
                return Err(unproven(
                    "Opposite cap requires a distinct opposing edge use",
                ));
            }
            bind_face_port(
                rim.model,
                other.face,
                wire,
                coedge,
                crossing.parameters[1].map(|x| Q::from_float(x).unwrap()),
            )
        };
        let opposite_ports = [other_port(&walls[0])?, other_port(&walls[1])?];
        if opposite_ports[0].face != opposite_ports[1].face
            || opposite_ports[0].edge == opposite_ports[1].edge
        {
            return Err(unproven(
                "Wall crossings do not reach distinct rims of the same opposite cap",
            ));
        }
        let model = self.contours.rim().model;
        let source_face = self.contours.source_face;
        let opposite_pair = ss::FiberSources::new(
            &model.faces[source_face].surface,
            &rim.model.faces[opposite_ports[0].face].surface,
        )?;
        let source_port = |end: usize| -> Result<[[Q; 2]; 4]> {
            let wall = &walls[end];
            let crossing = &wall.stations.crossings[1 - wall.branch_station];
            let original = &self.contours.rim().ports[end];
            let surface = bind_face_port(
                model,
                source_face,
                original.wire,
                original.coedge,
                crossing.parameters[0].map(|x| Q::from_float(x).unwrap()),
            )?;
            let [u, v] = surface.uv;
            let [s, t] = opposite_ports[end].uv.clone();
            Ok([u, v, s, t])
        };
        let opposite_face = &rim.model.faces[opposite_ports[0].face];
        rectangular_rim_sides(
            rim.model,
            opposite_ports[0].face,
            crate::boolean_robustness::surface_uv_domains(&opposite_face.surface),
        )?;
        let opposite_rim = rim_paths(
            rim.model,
            opposite_face.outer,
            [opposite_ports[0].edge, opposite_ports[1].edge],
        )?;
        let opposite_reversed = reverse(opposite_ports[0].face)?;
        let matching_path = |end: usize| -> Result<usize> {
            let wall = &walls[end];
            let opposite_station = 1 - wall.branch_station;
            let wall_reversed = reverse(wall.target_face)?;
            let kept = &wall.loops[usize::from(!wall.inside_source_face[0])];
            let mut found = None;
            for w in kept
                .iter()
                .filter(|w| w.operand == 1 && w.edge == opposite_ports[end].edge)
            {
                let translate = |node| match node {
                    WallNode::Crossing(id) if id == opposite_station => {
                        Some(WallNode::Crossing(end))
                    }
                    WallNode::Vertex(v) => Some(WallNode::Vertex(v)),
                    _ => None,
                };
                let [Some(a), Some(b)] = w.nodes.map(translate) else {
                    continue;
                };
                let required = if wall_reversed == opposite_reversed {
                    [b, a]
                } else {
                    [a, b]
                };
                for (path, uses) in opposite_rim.iter().enumerate() {
                    if uses.iter().any(|c| {
                        c.edge == w.edge
                            && c.nodes == required
                            && (c.reversed ^ opposite_reversed) != (w.reversed ^ wall_reversed)
                    }) {
                        if found.replace(path).is_some() {
                            return Err(unproven("Repeated opposite-cap rim join"));
                        }
                    }
                }
            }
            found.ok_or_else(|| unproven("Missing retained opposite-cap rim join"))
        };
        let inside_opposite_rim = matching_path(0)?;
        if matching_path(1)? != inside_opposite_rim {
            return Err(unproven("Wall ends select different opposite-cap rims"));
        }
        let opposite_uv = [source_port(0)?, source_port(1)?];
        Ok(MixedWallCapAssembly {
            primary: self.contours.rim().ports[0].owner.clone(),
            primary_face: cap.contours.source_face,
            wall_reversed: [
                reverse(walls[0].target_face)?,
                reverse(walls[1].target_face)?,
            ],
            source_model: source.model(),
            target_model: rim.model,
            source_face,
            opposite_rim,
            inside_opposite_rim,
            opposite_pair,
            opposite_uv,
            opposite_ports,
            walls,
            cap_inside,
            joins,
        })
    }
}

fn bind_face_port(
    model: &Model,
    face: usize,
    wire: usize,
    coedge: usize,
    parameter: [Q; 2],
) -> Result<MixedNeighbourPort> {
    let c = &model.loops[wire].coedges[coedge];
    let pc = &c.pcurve;
    if c.trim().is_some()
        || pc.degree != 1
        || pc.periodic
        || pc.control_points.len() != 2
        || pc.weights[0] != pc.weights[1]
    {
        return Err(unproven("Neighbour port needs an affine pcurve"));
    }
    let p = &pc.control_points[usize::from(c.reversed)];
    let q = &pc.control_points[usize::from(!c.reversed)];
    let fixed = (0..2)
        .find(|&k| p[k] == q[k])
        .ok_or_else(|| unproven("Neighbour port needs an isoparametric edge"))?;
    let varying = 1 - fixed;
    let edge = &model.edges[c.edge].curve;
    let domain = edge.domain();
    let reverse = [q[varying], p[varying]] == domain;
    let iso = model.faces[face]
        .surface
        .iso(if fixed == 0 { Axis::U } else { Axis::V }, p[fixed])?;
    if (!reverse && [p[varying], q[varying]] != domain)
        || (if reverse { iso.reverse()? } else { iso }) != *edge
    {
        return Err(unproven(
            "Neighbour face does not reproduce the original edge clock",
        ));
    }
    let value = Q::from_float(p[fixed]).unwrap();
    let mut uv = std::array::from_fn(|_| [value.clone(), value.clone()]);
    uv[varying] = if reverse {
        let sum = Q::from_float(domain[0]).unwrap() + Q::from_float(domain[1]).unwrap();
        [&sum - &parameter[1], &sum - &parameter[0]]
    } else {
        parameter
    };
    Ok(MixedNeighbourPort {
        face,
        wire,
        coedge,
        edge: c.edge,
        uv,
    })
}

impl MixedWallCapAssembly<'_> {
    /// Issue a complete single-arc proof in a strip and bind its two ends
    /// to the opposite-cap crossings on the original, possibly permuted charts.
    pub fn trace_opposite_cap(&self) -> Result<(ss::QualifiedOriginalStripArc, [usize; 2])> {
        let [a, b] = [self.opposite_pair.first(), self.opposite_pair.second()]
            .map(crate::boolean_robustness::surface_uv_domains);
        let natural = [a[0], a[1], b[0], b[1]];
        for axis in 0..2 {
            for fraction in [0.25, 0.5, 0.75, 0.125, 0.375, 0.625, 0.875] {
                for shore in 0..2 {
                    let mut domain = natural;
                    let [lo, hi] = natural[axis];
                    domain[axis][shore] = lo + (hi - lo) * fraction;
                    let Ok(arc) =
                        ss::QualifiedOriginalStripArc::qualify(&self.opposite_pair, domain, axis)
                    else {
                        continue;
                    };
                    let ends = [arc.station(0., 96)?, arc.station(1., 96)?];
                    let matches = |wall: usize, end: usize| {
                        (0..4).all(|k| {
                            let root = &ends[end][k];
                            let hit = &self.opposite_uv[wall][k];
                            // A fixed endpoint coordinate must reproduce the exact rim.
                            if hit[0] == hit[1] {
                                root[0] == hit[0] && root[1] == hit[1]
                            } else {
                                root[0] >= hit[0] && root[1] <= hit[1]
                            }
                        })
                    };
                    for order in [[0, 1], [1, 0]] {
                        if matches(0, order[0]) && matches(1, order[1]) {
                            return Ok((arc, order));
                        }
                    }
                }
            }
        }
        Err(unproven(
            "Opposite-cap crossings need an original through-arc proof",
        ))
    }
}

fn rim_paths(target: &Model, wire: usize, edges: [usize; 2]) -> Result<[Vec<WallEdgeUse>; 2]> {
    let mut rim = Vec::new();
    for c in &target.loops[wire].coedges {
        let vertices = target.edges[c.edge].vertices;
        let start = WallNode::Vertex(vertices[usize::from(c.reversed)]);
        let end = WallNode::Vertex(vertices[usize::from(!c.reversed)]);
        let mut fragment = |nodes| {
            rim.push(WallEdgeUse {
                operand: 1,
                edge: c.edge,
                reversed: c.reversed,
                nodes,
            })
        };
        if let Some(i) = edges.iter().position(|edge| *edge == c.edge) {
            fragment([start, WallNode::Crossing(i)]);
            fragment([WallNode::Crossing(i), end]);
        } else {
            fragment([start, end]);
        }
    }
    let seek = |rim: &[WallEdgeUse], id| -> Result<usize> {
        let mut it = rim
            .iter()
            .enumerate()
            .filter(|(_, e)| e.nodes[0] == WallNode::Crossing(id));
        let (index, _) = it
            .next()
            .ok_or_else(|| unproven("Missing wall crossing on outer rim"))?;
        if it.next().is_some() {
            return Err(unproven("Repeated wall crossing on outer rim"));
        }
        Ok(index)
    };
    let first = seek(&rim, 0)?;
    rim.rotate_left(first);
    let second = seek(&rim, 1)?;
    let tail = rim.split_off(second);
    let paths = [rim, tail];
    for (i, path) in paths.iter().enumerate() {
        if path.first().map(|e| e.nodes[0]) != Some(WallNode::Crossing(i))
            || path.last().map(|e| e.nodes[1]) != Some(WallNode::Crossing(1 - i))
            || path.windows(2).any(|p| p[0].nodes[1] != p[1].nodes[0])
        {
            return Err(unproven("Disconnected original boundary path"));
        }
    }
    Ok(paths)
}

/// Original geometry used in sequence around the open-arc roof patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixedRoofEdge {
    CapArc {
        opposite: bool,
        reversed: bool,
    },
    OriginalRim {
        wall: usize,
        edge: usize,
        reversed: bool,
    },
}
pub struct MixedRoofStrip<'a> {
    pub primary: &'a ss::QualifiedSeparatedSsBranches,
    pub opposite: &'a ss::QualifiedOriginalStripArc,
    pub walls: &'a [MixedWallPartition; 2],
    pub boundary: [MixedRoofEdge; 4],
    pub witness: [Q; 2],
}

pub struct MixedOppositeCap {
    source_partition: ss::QualifiedSeparatedSsBranches,
    source_window: (usize, [[f64; 2]; 2]),
    pub arc: ss::QualifiedOriginalStripArc,
    pub wall_ends: [usize; 2],
    pub oval: ss::OriginalSsRootWire,
    /// The oval is a hole in this outer path, and also bounds a disk.
    pub hole_in_path: usize,
    pub retained_path: usize,
    pub retain_disk: bool,
    /// Reverse the native oval traversal when using it as a hole of the cap.
    pub reverse_hole: bool,
}

impl MixedWallCapAssembly<'_> {
    pub fn trim_opposite_cap(
        &self,
        source: &crate::closed_solid::QualifiedClosedSolid,
        target: &crate::closed_solid::QualifiedClosedSolid,
        discovery: ss::ClosedSSBuildLimits,
        distance_cells: usize,
    ) -> Result<MixedOppositeCap> {
        if !std::ptr::eq(source.model(), self.source_model)
            || !std::ptr::eq(target.model(), self.target_model)
        {
            return Err(invalid(
                "Opposite cap must use the original bounded material operands",
            ));
        }
        let face = self.opposite_ports[0].face;
        let cap = &target
            .model()
            .faces
            .get(face)
            .ok_or_else(|| invalid("Missing opposite cap"))?
            .surface;
        if source
            .model()
            .faces
            .get(self.source_face)
            .map(|f| &f.surface)
            != Some(self.opposite_pair.first())
            || cap != self.opposite_pair.second()
        {
            return Err(invalid(
                "Opposite cap operands differ from the original supports",
            ));
        }
        if !additional_solid_faces(cap, source, self.source_face, distance_cells)?.is_empty() {
            return Err(unproven("Opposite cap needs additional material cuts"));
        }
        let (arc, wall_ends) = self.trace_opposite_cap()?;
        let (partition, swapped) = arc.complete_partition(discovery)?;
        if partition.closed_branches().branches().len() != 1 {
            return Err(unproven("Opposite cap needs a multiple-cycle arrangement"));
        }
        let cycle =
            ss::order_closed_fiber_cycle(partition.closed_branches(), 0, Default::default())?;
        let oval = if swapped {
            cycle.to_second_transposed_wire(arc.source(), Default::default())?
        } else {
            cycle.to_root_wire(Default::default())?
        };
        let (axis, shore, _) = partition.closed_shore(1)?;
        let native_axis = if swapped { 1 - axis } else { axis };
        let sides = rectangular_rim_sides(
            target.model(),
            face,
            crate::boolean_robustness::surface_uv_domains(cap),
        )?;
        let coedge =
            sides[native_axis][shore].ok_or_else(|| unproven("Missing closed-side cap rim"))?;
        let wire = target.model().faces[face].outer;
        let edge = target.model().loops[wire].coedges[coedge].edge;
        let mut paths = self
            .opposite_rim
            .iter()
            .enumerate()
            .filter(|(_, path)| path.iter().any(|e| e.edge == edge));
        let (hole_in_path, _) = paths
            .next()
            .ok_or_else(|| unproven("Missing closed-side cap path"))?;
        if paths.next().is_some() {
            return Err(unproven("Closed-side rim spans both cap paths"));
        }
        let (winding, witness) = root_wire_witness(&oval, 1)?;
        let seed = source.classify_face_witness(
            target.model(),
            face,
            &witness.map(|x| Q::from_float(x).unwrap()),
            &[[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]],
            Default::default(),
            target.admission_policy().tolerance_uv,
        )?;
        let retain_disk = hole_in_path != self.inside_opposite_rim;
        if seed != Some(retain_disk) {
            return Err(unproven(
                "Opposite-cap oval disagrees with independent solid membership",
            ));
        }
        let reverse_hole = positive_rim(target.model(), wire) == (winding > 0);
        Ok(MixedOppositeCap {
            source_window: partition.open_source_window(),
            source_partition: partition,
            arc,
            wall_ends,
            oval,
            hole_in_path,
            retained_path: self.inside_opposite_rim,
            retain_disk,
            reverse_hole,
        })
    }
}

impl MixedWallCapAssembly<'_> {
    /// Keep the original roof domains on the two outward sides of the slab.
    /// Each cap separates its own three regions. The common strip gives an
    /// interior sign for both, independently of the cap parameterization.
    pub fn exterior_roof_regions<'a>(
        &'a self,
        cap: &'a MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<[(MixedDaughterFaces<'a>, [bool; 3]); 2]> {
        use num_traits::ToPrimitive;
        let carriers = [self.primary.source().second(), cap.arc.source().second()];
        let parallel = (0..3).any(|axis| {
            let levels = carriers.map(|s| s.control_points[0][0][axis]);
            levels[0] != levels[1] && carriers.iter().zip(levels).all(|(s, z)|
                s.control_points.iter().flatten().all(|point| point[axis] == z))
        });
        if !parallel {
            return Err(unproven("Exterior roof selection requires separated parallel cap planes"));
        }
        let strip = self.intersection_roof_strip(cap, target, directions, limits)?;
        let [u, v] = strip.witness.each_ref().map(|q| q.to_f64());
        let (u,v) = u.zip(v).ok_or_else(|| unproven("Roof witness exceeds finite UV"))?;
        let uv = [u,v];
        let exact = uv.map(|x| Q::from_float(x).unwrap());
        if target.classify_face_witness(self.source_model, self.source_face, &exact,
            directions, limits, target.admission_policy().tolerance_uv)? != Some(true) {
            return Err(unproven("Rounded roof witness leaves the slab"));
        }
        let partition = |owner: &'a ss::QualifiedSeparatedSsBranches| -> Result<_> {
            let faces = mixed_face_contours(self.source_model, self.source_face, owner, 0, 64)?
                .into_faces_automatic()?;
            let inside_sign = owner.on_positive_side_of_other(0,uv)?;
            let exterior = faces.positive_sides(false)?.map(|sign| sign != inside_sign);
            Ok((faces, exterior))
        };
        Ok([partition(&self.primary)?, partition(&cap.source_partition)?])
    }
}

impl MixedWallCapAssembly<'_> {
    /// The two simple transverse graphs run across one common source window.
    /// Strictly separated cap carriers prevent any exchange of their order.
    pub fn intersection_roof_strip<'a>(
        &'a self,
        cap: &'a MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedRoofStrip<'a>> {
        if !std::ptr::eq(target.model(), self.target_model)
            || cap.arc.source().first() != self.opposite_pair.first()
            || cap.arc.source().second() != self.opposite_pair.second()
        {
            return Err(invalid("Roof strip operands differ from their SS sources"));
        }
        let (axis, window) = self.primary.open_source_window();
        if cap.source_window != (axis, window) {
            return Err(unproven(
                "Open arcs need a common closed-branch-free source strip",
            ));
        }
        let remaining = additional_solid_faces(
            self.opposite_pair.first(),
            target,
            self.primary_face,
            limits.material.distance_cells,
        )?;
        if remaining != [self.opposite_ports[0].face] {
            return Err(unproven("Additional boundary needs roof strip coverage"));
        }
        let cap_bounds = |s: &nurbs_core::surface::Surface, k: usize| {
            s.control_points
                .iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| {
                    [a.min(p[k]), b.max(p[k])]
                })
        };
        if !(0..3).any(|k| {
            let a = cap_bounds(self.primary.source().second(), k);
            let b = cap_bounds(cap.arc.source().second(), k);
            a[1] < b[0] || b[1] < a[0]
        }) {
            return Err(unproven("Roof cap carriers lack strict separation"));
        }
        let primary = self.primary.open_parameter_bounds_at(0.5, 96)?;
        let opposite = cap.arc.station(0.5, 96)?;
        let clock = 1 - axis;
        if primary[clock][0] != primary[clock][1] || primary[clock] != opposite[clock] {
            return Err(unproven("Roof arcs lack a common transverse clock"));
        }
        let (left, right) = if primary[axis][1] < opposite[axis][0] {
            (&primary, &opposite)
        } else if opposite[axis][1] < primary[axis][0] {
            (&opposite, &primary)
        } else {
            return Err(unproven("Roof arcs are not strictly ordered at station"));
        };
        let mut witness = std::array::from_fn(|k| primary[k][0].clone());
        witness[axis] = (&left[axis][1] + &right[axis][0]) / Q::from_integer(2.into());
        if target.classify_face_witness(
            self.source_model,
            self.source_face,
            &witness,
            directions,
            limits,
            target.admission_policy().tolerance_uv,
        )? != Some(true)
        {
            return Err(unproven("Open-arc roof strip lies outside target material"));
        }
        let wall_edge = |wall: usize, from_primary: bool| {
            let w = &self.walls[wall];
            let hit = w.branch_station;
            MixedRoofEdge::OriginalRim {
                wall,
                edge: w.stations.crossings[hit].edges[0],
                reversed: if from_primary { hit == 1 } else { hit == 0 },
            }
        };
        let mut boundary = [
            MixedRoofEdge::CapArc {
                opposite: false,
                reversed: false,
            },
            wall_edge(1, true),
            MixedRoofEdge::CapArc {
                opposite: true,
                reversed: cap.wall_ends[1] == 1,
            },
            wall_edge(0, false),
        ];
        // Orient the whole cycle from both retained, outward-facing wall uses.
        let mut flip = None;
        for e in &boundary {
            let MixedRoofEdge::OriginalRim {
                wall,
                edge,
                reversed,
            } = e
            else {
                continue;
            };
            let w = &self.walls[*wall];
            let walk = &w.loops[usize::from(!w.inside_source_face[0])];
            let mut matches = walk
                .iter()
                .filter(|other| other.operand == 0 && other.edge == *edge);
            let other = matches
                .next()
                .ok_or_else(|| unproven("Roof fragment has no retained wall use"))?;
            if matches.next().is_some() {
                return Err(unproven("Ambiguous wall use of roof fragment"));
            }
            let needs_flip = *reversed == (other.reversed ^ self.wall_reversed[*wall]);
            if flip.replace(needs_flip).is_some_and(|f| f != needs_flip) {
                return Err(unproven("Walls disagree on roof strip orientation"));
            }
        }
        if flip == Some(true) {
            boundary.reverse();
            for e in &mut boundary {
                let (MixedRoofEdge::OriginalRim { reversed, .. }
                | MixedRoofEdge::CapArc { reversed, .. }) = e;
                *reversed = !*reversed;
            }
        }
        Ok(MixedRoofStrip {
            primary: &self.primary,
            opposite: &cap.arc,
            walls: &self.walls,
            witness,
            boundary,
        })
    }
}

pub struct MixedRoofAnnulus {
    pub regions: MixedCycleRegions,
    pub outer: usize,
    pub hole: usize,
    pub reverse_outer: bool,
    pub reverse_hole: bool,
    pub witness: [f64; 2],
}

impl MixedWallCapAssembly<'_> {
    pub fn intersection_roof_annulus(
        &self,
        cap: &MixedOppositeCap,
        target: &crate::closed_solid::QualifiedClosedSolid,
        directions: &[[f64; 3]],
        limits: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<MixedRoofAnnulus> {
        // This proof also excludes any third target face entering the roof.
        self.intersection_roof_strip(cap, target, directions, limits)?;
        let primary_cycle =
            ss::order_closed_fiber_cycle(self.primary.closed_branches(), 0, Default::default())?;
        let primary = primary_cycle.to_root_wire(Default::default())?;
        let regions = MixedCycleRegions::from_wires(
            vec![primary, cap.oval.clone()],
            vec![self.primary_face, self.opposite_ports[0].face],
            Default::default(),
        )?;
        let (outer, hole) = match regions.parents() {
            [None, Some(0)] => (0, 1),
            [Some(1), None] => (1, 0),
            _ => return Err(unproven("Roof cycles do not bound one annulus")),
        };
        let (hole_w, center) = root_wire_witness(&regions.wires()[hole], 0)?;
        let outer_wire = &regions.wires()[outer];
        let outer_w =
            ss::qualify_original_ss_winding(outer_wire, 0, center, Default::default())?.winding();
        if outer_w.abs() != 1 {
            return Err(unproven("Inner roof witness lacks outer winding"));
        }
        let mut witness = None;
        'ports: for edge in outer_wire.edges() {
            let b = edge.start().point().enclose(Default::default())?.uv;
            let p = [(b[0][0] + b[0][1]) * 0.5, (b[1][0] + b[1][1]) * 0.5];
            for k in 1..=8 {
                let alpha = 0.5_f64.powi(k);
                let uv = std::array::from_fn(|i| p[i] + alpha * (center[i] - p[i]));
                if regions.region_at(uv).ok() == Some(Some(outer)) {
                    witness = Some(uv);
                    break 'ports;
                }
            }
        }
        let witness = witness
            .ok_or_else(|| unproven("No separated interior witness for the roof annulus"))?;
        if target.classify_face_witness(
            self.source_model,
            self.source_face,
            &witness.map(|x| Q::from_float(x).unwrap()),
            directions,
            limits,
            target.admission_policy().tolerance_uv,
        )? != Some(true)
        {
            return Err(unproven("Roof annulus is outside the target material"));
        }
        let mut uses = self
            .source_model
            .shells
            .iter()
            .flat_map(|s| &s.faces)
            .filter(|f| f.face == self.source_face);
        let face = uses
            .next()
            .ok_or_else(|| unproven("Missing source roof shell use"))?;
        if uses.next().is_some() {
            return Err(unproven("Ambiguous source roof shell use"));
        }
        let positive = positive_rim(
            self.source_model,
            self.source_model.faces[self.source_face].outer,
        ) ^ face.reversed;
        Ok(MixedRoofAnnulus {
            regions,
            outer,
            hole,
            witness,
            reverse_outer: (outer_w > 0) != positive,
            reverse_hole: (hole_w > 0) == positive,
        })
    }
}

// Callers have already proved a full rectangular UV rim.
fn positive_rim(model: &Model, wire: usize) -> bool {
    let mut twice_area = Q::from_integer(0.into());
    for c in &model.loops[wire].coedges {
        let points = &c.pcurve.control_points;
        let q = |x| Q::from_float(x).unwrap();
        twice_area += q(points[0][0]) * q(points[1][1]) - q(points[0][1]) * q(points[1][0]);
    }
    twice_area > Q::from_integer(0.into())
}
