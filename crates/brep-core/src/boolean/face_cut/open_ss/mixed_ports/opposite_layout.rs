//! Placement of the outer walk of a section by a supporting line in target UV.
use super::*;
mod topology;
pub use topology::{TargetEdge, TargetProjection, TargetTopology, TargetVertex};

pub struct PlacedSection {
    /// Original operand shell index, including shells with empty sections.
    pub source_shell: usize,
    pub section: ShellSection,
    pub network: OppositeLoops,
    pub exterior: usize,
    /// Pairs of bounded outer walk and clockwise inner walk.
    pub holes: Vec<(usize, usize)>,
    pub uv_bounds: [[Q; 2]; 2],
}

pub struct OppositeLayout {
    pub topology: TargetTopology,
    pub subdivided_target: TargetTopology,
    pub crossing_parity: Vec<bool>,
    /// Interior UV point of daughter zero strictly beyond every operand shell's
    /// control hull along the affine U projection, when all shells participated.
    pub exterior_witness_uv: Option<[Q; 2]>,
    pub face: usize,
    /// One hole of the target's external region per separated outer walk.
    pub sections: Vec<PlacedSection>,
}

/// A target face partition with an absolute material label on each daughter.
pub struct QualifiedTargetCut {
    source: crate::closed_solid::QualifiedClosedSolid,
    target: crate::closed_solid::QualifiedClosedSolid,
    layout: OppositeLayout,
    parent_reversed: bool,
}

impl QualifiedTargetCut {
    pub fn discover(
        source: &crate::closed_solid::QualifiedClosedSolid,
        target: &crate::closed_solid::QualifiedClosedSolid,
        face: usize,
        limits: ss::ClosedSSBuildLimits,
        directions: &[[f64; 3]],
        seeds: crate::closed_solid::BooleanFaceSeedLimits,
    ) -> Result<Self> {
        let mut owners = target.model().shells.iter().flat_map(|s| &s.faces)
            .filter(|u| u.face == face);
        let parent_reversed = owners.next().ok_or_else(|| invalid("Missing target face use"))?.reversed;
        if owners.next().is_some() {
            return Err(unproven("Target face has multiple shell uses"));
        }
        let layout = discover_opposite_layout(source.model(), target.model(), face, limits)?;
        let witness = layout.exterior_witness_uv.as_ref()
            .ok_or_else(|| unproven("No common exterior witness for source shells"))?;
        let outside = source.classify_face_witness(target.model(), face, witness, directions,
            seeds, target.admission_policy().tolerance_uv)?;
        if outside != Some(false) {
            return Err(unproven("Exterior target daughter lacks a qualified outside seed"));
        }
        // The layout requires strictly disjoint shell footprints. Each regular
        // section arc crosses one embedded material boundary; singular nodes
        // enter the adjacency graph only through their incident open arcs.
        Ok(Self { source: source.clone(), target: target.clone(), layout, parent_reversed })
    }

    /// Install a single shared algebraic vertex and two restricted original
    /// edges for each crossing of a source rim across all participating shells.
    pub fn subdivide_source_rims(&self) -> Result<crate::mixed_root_model::MixedBrep> {
        crate::mixed_root_model::store_section_rims(&self.source, &self.layout.sections, false, false).map(|pair| pair.0)
    }

    /// Install all single regular cuts on the common rim subdivision.
    pub fn subdivide_source_walls(&self) -> Result<crate::mixed_root_model::MixedBrep> {
        crate::mixed_root_model::store_section_rims(&self.source, &self.layout.sections, true, false).map(|pair| pair.0)
    }

    /// Subdivide regular spanning paths and their interior ovals together.
    pub fn subdivide_regular_source_faces(&self) -> Result<crate::mixed_root_model::MixedBrep> {
        crate::mixed_root_model::store_section_rims(&self.source, &self.layout.sections, true, true).map(|pair| pair.0)
    }

    pub(crate) fn operands(&self) -> [&crate::closed_solid::QualifiedClosedSolid; 2] {
        [&self.source, &self.target]
    }

    pub fn layout(&self) -> &OppositeLayout {
        &self.layout
    }

    /// Daughter IDs refer to the complete subdivided target. Orientation
    /// includes both the original shell use and the operation's material rule.
    pub fn selected_faces(
        &self, operation: crate::closed_solid::BooleanMaterialOp,
        target_side: crate::closed_solid::BooleanSourceSide,
    ) -> Vec<brep_topology::FaceUse> {
        use crate::closed_solid::BooleanFaceDisposition::*;
        self.layout.crossing_parity.iter().enumerate().filter_map(|(face, &inside)| {
            let reversed = match operation.face_disposition(target_side, inside) {
                Discard => return None,
                Keep => self.parent_reversed,
                Reverse => !self.parent_reversed,
            };
            Some(brep_topology::FaceUse { face, reversed })
        }).collect()
    }
}

pub fn discover_opposite_layout(
    source: &Model,
    target: &Model,
    face: usize,
    limits: ss::ClosedSSBuildLimits,
) -> Result<OppositeLayout> {
    source.validate()?;
    target.validate()?;
    let s = &target
        .faces
        .get(face)
        .ok_or_else(|| invalid("Missing target face"))?
        .surface;
    let (axes, frame) = [[0, 1], [0, 2], [1, 0], [1, 2], [2, 0], [2, 1]]
        .into_iter()
        .find_map(|axes| {
            nurbs_core::surface_injectivity::affine_graph_frame(s, axes)
                .ok()
                .map(|frame| (axes, frame))
        })
        .ok_or_else(|| unproven("Target has no proved separable affine projection"))?;
    let domain = [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
    .map(|r| r.map(|v| Q::from_float(v).unwrap()));
    let mut sections: Vec<PlacedSection> = Vec::new();
    for (id, shell) in source.shells.iter().enumerate() {
        let section = discover_shell_section(source, id, target, face, limits)?;
        if section.paths.is_empty() && section.interior_wires.is_empty() {
            continue;
        }
        if section.cycles.len() != 1 {
            return Err(unproven(
                "Multiple rim cycles require further nesting proofs",
            ));
        }
        let network = section.opposite_boundary_walks()?;
        let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for fu in &shell.faces {
            let b = shell_section::control_bounds(&source.faces[fu.face].surface)?;
            for k in 0..3 {
                hull[k][0] = hull[k][0].min(b[k][0]);
                hull[k][1] = hull[k][1].max(b[k][1]);
            }
        }
        let uv_bounds = std::array::from_fn(|k| {
            let mut r = hull[axes[k]].map(|v| {
                &domain[k][0]
                    + (Q::from_float(v).unwrap() - &frame[k]) * (&domain[k][1] - &domain[k][0])
                        / &frame[k + 2]
            });
            r.sort();
            r
        });
        if !(0..2).all(|k| domain[k][0] < uv_bounds[k][0] && uv_bounds[k][1] < domain[k][1]) {
            return Err(unproven(
                "Section reaches the outer rim of the target chart",
            ));
        }
        if sections.iter().any(|p| {
            !(0..2)
                .any(|k| p.uv_bounds[k][1] < uv_bounds[k][0] || uv_bounds[k][1] < p.uv_bounds[k][0])
        }) {
            return Err(unproven("Section footprints require a nesting proof"));
        }
        let mut exterior = None;
        for (edge, geom) in network.edges.iter().enumerate() {
            let SectionCurve::Path(path) = geom.curve else {
                continue;
            };
            let p = &section.paths[path];
            let ShellPathGeometry::Charts(charts) = &p.path else {
                continue;
            };
            let b = shell_section::control_bounds(&source.faces[p.face].surface)?;
            for fixed in 0..2 {
                let k = axes[fixed];
                if b[k][0] != b[k][1] {
                    continue;
                }
                let min = b[k][0] == hull[k][0];
                if !min && b[k][1] != hull[k][1] {
                    continue;
                }
                let along = 2 + 1 - fixed;
                let a = charts.parameter_station(0, 0., Default::default())?[along];
                let z =
                    charts.parameter_station(charts.spans().len() - 1, 1., Default::default())?
                        [along];
                let forward = if a[1] < z[0] {
                    true
                } else if z[1] < a[0] {
                    false
                } else {
                    continue;
                };
                let uv_min = min == (frame[fixed + 2] > Q::from_integer(0.into()));
                // A walk along +V has its left side at smaller U;
                // along +U the left side is at larger V.
                let left_is_min = forward == (fixed == 0);
                let exterior_use = SectionUse {
                    edge,
                    reversed: left_is_min != uv_min,
                };
                let walk = network
                    .walks
                    .iter()
                    .position(|w| w.contains(&exterior_use))
                    .ok_or_else(|| unproven("Supporting edge missing from target walks"))?;
                if exterior.replace(walk).is_some_and(|old| old != walk) {
                    return Err(unproven("Exterior witnesses disagree"));
                }
            }
        }
        let exterior = exterior.ok_or_else(|| unproven("No supporting section edge"))?;
        let mut holes = Vec::new();
        if !section.interior_wires.is_empty() {
            if section.interior_wires.len() != 1 || !section.crossing_patches.is_empty() {
                return Err(unproven("Compound oval nesting remains unresolved"));
            }
            let wire = &section.interior_wires[0].1;
            let (winding, _) = root_wire_witness(wire, 1)?;
            let cw = network
                .walks
                .iter()
                .position(|w| {
                    w.iter().all(|u| {
                        matches!(
                            network.edges[u.edge].curve,
                            SectionCurve::InteriorEdge { wire: 0, .. }
                        ) && u.reversed == (winding > 0)
                    })
                })
                .ok_or_else(|| unproven("Missing clockwise oval walk"))?;
            let parent = network
                .walks
                .iter()
                .enumerate()
                .find(|(id, w)| {
                    *id != exterior
                        && w.iter()
                            .all(|u| matches!(network.edges[u.edge].curve, SectionCurve::Path(_)))
                })
                .map(|(id, _)| id)
                .ok_or_else(|| unproven("Missing bounded compound walk"))?;
            if !encloses_oval(&section, &network, parent, wire)? {
                return Err(unproven("Oval lies outside the compound region"));
            }
            holes.push((parent, cw));
        }
        sections.push(PlacedSection {
            source_shell: id,
            section,
            network,
            uv_bounds,
            exterior,
            holes,
        });
    }
    let exterior_witness_uv = if sections.len() == source.shells.len() {
        sections.iter().map(|section| &section.uv_bounds[0][0]).min().map(|left| {
            let two = Q::from_integer(2.into());
            [(&domain[0][0] + left) / &two, (&domain[1][0] + &domain[1][1]) / two]
        })
    } else {
        None
    };
    let topology = topology::store(target, face, &sections)?;
    let crossing_parity = topology::crossing_parity(&topology)?;
    let subdivided_target = topology::install(target, face, &topology)?;
    Ok(OppositeLayout {
        subdivided_target,
        topology,
        crossing_parity,
        exterior_witness_uv,
        face,
        sections,
    })
}

type UvBox = [[f64; 2]; 2];

fn hull(a: UvBox, b: UvBox) -> UvBox {
    std::array::from_fn(|k| [a[k][0].min(b[k][0]), a[k][1].max(b[k][1])])
}
fn separate(a: UvBox, b: UvBox) -> bool {
    (0..2).any(|k| a[k][1] < b[k][0] || b[k][1] < a[k][0])
}
fn middle(a: UvBox) -> [Q; 2] {
    a.map(|[lo, hi]| {
        (Q::from_float(lo).unwrap() + Q::from_float(hi).unwrap()) / Q::from_integer(2.into())
    })
}

/// Compute the winding of a multi-face walk about a point on the oval.
/// Each original arc and its chord stay in the same convex UV enclosure.
/// Endpoint boxes at a cross-face join contain the same proved rim root.
fn encloses_oval(
    section: &ShellSection,
    net: &OppositeLoops,
    walk: usize,
    wire: &ss::OriginalSsRootWire,
) -> Result<bool> {
    let uv = |b: [[f64; 2]; 4]| [b[2], b[3]];
    let oval_edges = wire
        .edges()
        .iter()
        .map(|e| e.enclose(Default::default()).map(|b| uv(b.uv)))
        .collect::<nurbs_core::Result<Vec<_>>>()?;
    let query = uv(wire.edges()[0]
        .start()
        .point()
        .enclose(Default::default())?
        .uv);
    let mut polygon = Vec::new();
    let mut joins = Vec::new();
    for u in &net.walks[walk] {
        let SectionCurve::Path(id) = net.edges[u.edge].curve else {
            return Err(unproven("Expected charted outer cycle for oval placement"));
        };
        let ShellPathGeometry::Charts(path) = &section.paths[id].path else {
            return Err(unproven("Missing source charts for oval winding"));
        };
        let edges = path.root_edges(Default::default())?;
        for index in 0..edges.len() {
            let e = &edges[if u.reversed {
                edges.len() - 1 - index
            } else {
                index
            }];
            let ends = if u.reversed {
                [e.end(), e.start()]
            } else {
                [e.start(), e.end()]
            };
            let a = uv(ends[0].point().enclose(Default::default())?.uv);
            let b = uv(ends[1].point().enclose(Default::default())?.uv);
            let tube = hull(hull(a, b), uv(e.enclose(Default::default())?.uv));
            if !separate(tube, query) || !oval_edges.iter().all(|&r| separate(tube, r)) {
                return Err(unproven(
                    "Oval and compound boundary require tighter UV separation",
                ));
            }
            polygon.extend([middle(a), middle(b)]);
            joins.push([a, b]);
        }
    }
    for (a, b) in joins.iter().zip(joins.iter().cycle().skip(1)) {
        if !separate(hull(a[1], b[0]), query) {
            return Err(unproven("Unresolved target winding join"));
        }
    }
    let p = middle(query);
    let mut winding = 0i32;
    for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        let det = (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0]);
        let zero = Q::from_integer(0.into());
        if a[1] <= p[1] && p[1] < b[1] && det > zero {
            winding += 1;
        }
        if b[1] <= p[1] && p[1] < a[1] && det < zero {
            winding -= 1;
        }
    }
    match winding {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(unproven("Unexpected winding of bounded target region")),
    }
}
