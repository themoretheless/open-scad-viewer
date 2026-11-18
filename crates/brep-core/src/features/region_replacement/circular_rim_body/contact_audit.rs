use std::collections::{BTreeMap, BTreeSet};

use crate::{Model, Result, boundary_embedding as embedding};

use super::{circular_rim_rooted_boundaries, refused, RootedCircularRim, sew_circular_rim_g2_with_active_candidate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RimFacePairContact {
    Disjoint,
    SharedBoundary,
    SharedVertex(usize),
    SharedVertexPair([usize; 2]),
    LocalizedVertex(usize),
    Unresolved,
}

pub struct RimFaceContactAudit {
    pub pairs: Vec<([usize; 2], RimFacePairContact)>,
    pub total_pairs: usize,
    pub boundary_qualified: bool,
}

impl RimFaceContactAudit {
    pub fn all_pairs_proven(&self) -> bool {
        self.pairs.len() == self.total_pairs
            && self.pairs.iter().all(|(_, contact)| {
                !matches!(
                    contact,
                    RimFacePairContact::LocalizedVertex(_) | RimFacePairContact::Unresolved
                )
            })
    }
}

/// Recompute contact evidence for a circular rim candidate derived from the
/// supplied source. The separate solver passes use their own work limits.
pub fn inspect_circular_rim_face_contacts(
    source: &Model,
    selected: &[usize],
    setback: f64,
    tolerance_uv: f64,
    limits: embedding::Limits,
) -> Result<Option<RimFaceContactAudit>> {
    let (sampled, rooted) = sew_circular_rim_g2_with_active_candidate(source, selected, setback)?;
    let Some(rim) = rooted else {
        return Ok(None);
    };
    rim.inspect_face_contacts(&sampled, tolerance_uv, limits)
        .map(Some)
}

impl RootedCircularRim {
    pub fn inspect_face_contacts(
        &self,
        sampled: &Model,
        tolerance_uv: f64,
        limits: embedding::Limits,
    ) -> Result<RimFaceContactAudit> {
        use RimFacePairContact::{
            Disjoint, LocalizedVertex, SharedBoundary, SharedVertex, Unresolved,
        };
        let rim = self;
        let model = &rim.model;
        let support = embedding::inspect_active_support_pairs(model, limits.contacts)?;
        let mut pairs: BTreeMap<_, _> = support
            .pairs
            .into_iter()
            .map(|(pair, evidence)| {
                let contact = match evidence {
                    embedding::SupportPairEvidence::Disjoint => Disjoint,
                    embedding::SupportPairEvidence::Unresolved => Unresolved,
                };
                (pair, contact)
            })
            .collect();
        let mut record = |pair, evidence| {
            if let Some(contact @ Unresolved) = pairs.get_mut(&pair) {
                *contact = evidence;
            }
        };
        let planar: BTreeSet<_> = rim
            .boundaries
            .iter()
            .flat_map(|boundary| boundary.arcs.iter().map(|arc| arc.planar_face))
            .collect();
        for &face in &planar {
            for other in rim.separate_planar_face_supports(face, limits.trim_cells)? {
                record([face.min(other), face.max(other)], Disjoint);
            }
        }
        for pair in rim.inspect_unmodified_face_contacts(sampled, tolerance_uv, limits)? {
            let evidence = match &pair.boundary {
                Some(crate::face_contacts::SharedBoundary::ExactHull(hull)) => {
                    hull.vertex.map_or(SharedBoundary, SharedVertex)
                }
                Some(_) => SharedBoundary,
                None => Disjoint,
            };
            record(pair.faces, evidence);
        }
        let plane_rows = embedding::inspect_active_plane_row_contacts(model, limits.exact_work)?;
        for (pair, _) in
            plane_rows
                .iter()
                .copied()
                .chain(embedding::inspect_active_height_fiber_seams(
                    model,
                    limits.exact_work,
                )?)
        {
            record(pair, SharedBoundary);
        }
        for boundary in &rim.boundaries {
            let owners: BTreeSet<_> = boundary.arcs.iter().map(|arc| arc.planar_face).collect();
            let owners = owners.into_iter().collect::<Vec<_>>();
            if let [a, b] = owners.as_slice() {
                if rim.prove_planar_wedge_contact([*a, *b], limits.trim_cells)? {
                    record([*a, *b], SharedBoundary);
                    for (pair, contact) in
                        contacts_through_planar_partition(model, [*a, *b], &plane_rows)
                    {
                        record(pair, contact);
                    }
                }
            }
        }
        for (pair, _) in rim.inspect_split_row_contacts(limits.trim_cells, limits.exact_work)? {
            record(pair, SharedBoundary);
        }

        let incidence: Vec<BTreeSet<_>> = model
            .faces
            .iter()
            .map(|f| {
                std::iter::once(f.outer)
                    .chain(f.holes.iter().copied())
                    .flat_map(|wire| &model.loops[wire].coedges)
                    .flat_map(|coedge| model.edges[coedge.edge].vertices)
                    .collect()
            })
            .collect();
        let symbolic: BTreeSet<_> = planar
            .iter()
            .copied()
            .chain(
                rim.boundaries
                    .iter()
                    .map(|boundary| boundary.transition_face),
            )
            .collect();
        let (agreement, trim, charts) =
            embedding::inspect_active_charts(model, tolerance_uv, limits)?;
        let roots = rim.unique_root_contacts()?;
        let joins = agreement.joins.iter().all(|&(face, wire, closed)| {
            if closed == Some(true) {
                return true;
            }
            let mut issues = agreement
                .trimmed_join_issues
                .iter()
                .filter(|i| i.face == face && i.wire == wire)
                .peekable();
            closed == Some(false)
                && issues.peek().is_some()
                && issues.all(|issue| {
                    issue.equal == Some(false)
                        && roots.iter().any(|(join, index)| {
                            join.face == face
                                && join.wire == wire
                                && join.edges == issue.edges
                                && issue.vertex == rim.roots[*index].vertex
                        })
                })
        });
        let mut valid_regions = true;
        for (face, evidence) in trim.faces.iter().enumerate() {
            if evidence
                .as_ref()
                .is_some_and(|r| r.valid == Some(true) && r.winding.first() == Some(&Some(1)))
            {
                continue;
            }
            let f = &model.faces[face];
            if !planar.contains(&face)
                || !f.holes.is_empty()
                || !rim
                    .inspect_planar_contour(face, f.outer, limits.trim_cells)?
                    .simple
            {
                valid_regions = false;
            }
        }
        let boundary_qualified =
            agreement.all_equal && joins && valid_regions && charts.all_faces_injective;

        let planar_bounds: Vec<_> = model
            .faces
            .iter()
            .enumerate()
            .map(|(face, f)| {
                !symbolic.contains(&face)
                    && crate::face_domain::affine_support(&f.surface)
                    && trim.faces[face].as_ref().is_some_and(|r| {
                        r.valid == Some(true) && r.winding.first() == Some(&Some(1))
                    })
                    && agreement
                        .uses
                        .iter()
                        .filter(|entry| entry.face == face)
                        .all(|entry| {
                            entry
                                .decision
                                .as_ref()
                                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal)
                        })
                    && std::iter::once(f.outer)
                        .chain(f.holes.iter().copied())
                        .all(|wire| model.loops[wire].coedges.iter().all(|c| c.trim().is_none()))
            })
            .collect();
        for (&pair @ [a, b], contact) in &mut pairs {
            if *contact != Unresolved {
                continue;
            }
            if incidence[a].is_disjoint(&incidence[b]) {
                for [trimmed, support] in [[a, b], [b, a]] {
                    let periodic = pair.iter().any(|&f| {
                        let s = &model.faces[f].surface;
                        s.periodic_u || s.periodic_v
                    });
                    if !symbolic.contains(&trimmed)
                        && !periodic
                        && rim.separate_numeric_trim_from_support(
                            [trimmed, support],
                            tolerance_uv,
                            limits.contacts.cells_per_pair,
                            limits.contacts.domain_cells_per_pair,
                        )?
                    {
                        *contact = Disjoint;
                        break;
                    }
                }
            } else if let Some(vertex) =
                embedding::inspect_exact_active_vertex_contact(model, pair, limits.exact_work)?
            {
                *contact = SharedVertex(vertex);
            } else if let Some(vertex) = embedding::inspect_active_support_vertex(model, pair)? {
                *contact = LocalizedVertex(vertex);
            } else if planar_bounds[a] || planar_bounds[b] {
                if let Some(vertex) =
                    crate::boundary_hull_contact::contact_vertex_with_planar_bounds(
                        model,
                        pair,
                        [planar_bounds[a], planar_bounds[b]],
                    )
                {
                    *contact =
                        if embedding::exact_vertex_lifts(model, pair, vertex, limits.exact_work)? {
                            SharedVertex(vertex)
                        } else {
                            LocalizedVertex(vertex)
                        };
                }
            }
        }
        Ok(RimFaceContactAudit {
            pairs: pairs.into_iter().collect(),
            total_pairs: support.total_pairs,
            boundary_qualified,
        })
    }
}

/// Every point where a wall meets the plane belongs to its exact contact
/// row on one of the two owner faces. With disjoint planar interiors, the
/// row can meet the second face only along their common outer boundary.
fn contacts_through_planar_partition(
    model: &Model,
    planes: [usize; 2],
    rows: &[([usize; 2], usize)],
) -> Vec<([usize; 2], RimFacePairContact)> {
    use RimFacePairContact::{SharedVertex, SharedVertexPair};

    let outer_edges = planes.map(|plane| {
        model.loops[model.faces[plane].outer]
            .coedges
            .iter()
            .map(|coedge| coedge.edge)
            .collect::<BTreeSet<_>>()
    });
    let vertices = |edges: &BTreeSet<usize>| -> BTreeSet<usize> {
        edges
            .iter()
            .flat_map(|&edge| model.edges[edge].vertices)
            .collect()
    };
    let shared_edges: BTreeSet<_> = outer_edges[0]
        .intersection(&outer_edges[1])
        .copied()
        .collect();
    let shared_vertices = vertices(&shared_edges);
    let plane_vertices = outer_edges.each_ref().map(vertices);
    // Isolated shared vertices would also be possible contact locations.
    if !plane_vertices[0]
        .intersection(&plane_vertices[1])
        .all(|v| shared_vertices.contains(v))
    {
        return Vec::new();
    }
    let mut results = Vec::new();
    for (i, &plane) in planes.iter().enumerate() {
        let neighbor = planes[1 - i];
        for &(pair, edge) in rows {
            let wall = if pair[0] == plane {
                pair[1]
            } else if pair[1] == plane {
                pair[0]
            } else {
                continue;
            };
            if wall == neighbor || !outer_edges[i].contains(&edge) || shared_edges.contains(&edge) {
                continue;
            }
            // Both the row and dividing edges belong to the same proven
            // simple contour. They can meet only at their common ends.
            let nodes: BTreeSet<_> = model.edges[edge]
                .vertices
                .into_iter()
                .filter(|v| shared_vertices.contains(v))
                .collect();
            let nodes = nodes.into_iter().collect::<Vec<_>>();
            let contact = match nodes.as_slice() {
                [] => RimFacePairContact::Disjoint,
                [one] => SharedVertex(*one),
                [one, two] => SharedVertexPair([*one, *two]),
                _ => continue,
            };
            results.push(([neighbor.min(wall), neighbor.max(wall)], contact));
        }
    }
    results
}

impl super::RootedCircularRim {
    /// Reuse trim-aware contact results only for unchanged faces. A rooted
    /// line changes its contour even when the serialized coedge is unchanged.
    pub fn inspect_unmodified_face_contacts(
        &self, sampled: &Model, tolerance_uv: f64, limits: crate::boundary_embedding::Limits,
    ) -> Result<Vec<crate::face_contacts::Pair>> {
        let symbolic: BTreeSet<_> = circular_rim_rooted_boundaries(&self.model, &self.roots)?
            .into_iter().flat_map(|boundary| {
                boundary.arcs.into_iter().map(|arc| arc.edge)
                    .chain(boundary.lines.into_iter().map(|line| line.edge))
            }).collect();
        let unchanged: Vec<_> = self.model.faces.iter().enumerate().map(|(i, face)| {
            if sampled.faces.get(i) != Some(face) {
                return false;
            }
            std::iter::once(face.outer).chain(face.holes.iter().copied()).all(|wire| {
                let coedges = &self.model.loops[wire].coedges;
                sampled.loops.get(wire) == Some(&self.model.loops[wire])
                    && coedges.iter().all(|c| {
                        if symbolic.contains(&c.edge) {
                            return false;
                        }
                        let edge = &self.model.edges[c.edge];
                        sampled.edges.get(c.edge) == Some(edge)
                            && edge.vertices.iter().all(|&v| {
                                sampled.vertices.get(v) == self.model.vertices.get(v)
                            })
                    })
            })
        }).collect();
        let evidence = crate::boundary_embedding::inspect_local_contacts(sampled, tolerance_uv, limits)?;
        Ok(evidence.intersections.pairs.pairs.into_iter().filter(|pair| {
            pair.faces.iter().all(|&face| unchanged.get(face) == Some(&true))
                && matches!(pair.reason, "pair-disjoint" | "shared-boundary")
        }).collect())
    }

    /// Prove that an unmodified numeric trim misses a complete support
    /// without constructing the support face's root-valued trim.
    pub fn separate_numeric_trim_from_support(
        &self, [trimmed, support]: [usize; 2], tolerance_uv: f64,
        cells: usize, domain_cells: usize,
    ) -> Result<bool> {
        let model = &self.model;
        model.validate_active_edge_geometry()?;
        ensure!(trimmed != support && trimmed < model.faces.len() && support < model.faces.len());
        let boundaries = circular_rim_rooted_boundaries(model, &self.roots)?;
        let f = &model.faces[trimmed];
        ensure!(std::iter::once(f.outer).chain(f.holes.iter().copied()).all(|wire| {
            model.loops[wire].coedges.iter().all(|coedge| {
                !boundaries.iter().any(|b| b.arcs.iter().any(|arc| arc.edge == coedge.edge)
                    || b.lines.iter().any(|line| line.edge == coedge.edge))
            })
        }));
        let report = crate::boundary_embedding::inspect_trim_against_support(
            model, [trimmed, support], tolerance_uv, cells, domain_cells,
        )?;
        Ok(report.absence_proven)
    }

}
