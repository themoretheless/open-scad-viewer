use super::{RootedCircularRim, refused};
use crate::{Model, Result, boundary_hull_contact, face_domain::FaceDomain};
use nurbs_core::{
    surface_contact_search::{self, DomainClassification, DomainClassifier},
    surface_injectivity, surface_linear_monotonicity,
    trim_domain::{Location, exact_loop_joins},
};
use std::collections::{BTreeMap, BTreeSet};

type Pair = [usize; 2];

pub struct CircularRimEmbeddingAudit {
    pub injective_faces: usize,
    pub disjoint_pairs: usize,
    pub confined_contacts: usize,
    pub unresolved_pairs: Vec<[usize; 2]>,
}

pub struct CircularRimCurvatureAudit {
    pub limit_per_mm: f64,
    pub upper_per_mm: Option<f64>,
    pub unresolved_faces: Vec<usize>,
    pub exceeding_faces: Vec<usize>,
}

impl RootedCircularRim {
    /// Enclose curvature over every whole support, including its retained trim.
    pub fn audit_curvature(&self) -> Result<CircularRimCurvatureAudit> {
        use crate::face_curvature::{Decision, Limits, inspect_natural_support};

        let limit_per_mm = 10.;
        let mut upper = 0_f64;
        let mut unresolved_faces = Vec::new();
        let mut exceeding_faces = Vec::new();
        for (index, face) in self.model.faces.iter().enumerate() {
            let report = inspect_natural_support(
                &face.surface,
                limit_per_mm,
                self.model.tolerance_mm,
                1e-8,
                Limits {
                    cells: 50_000,
                    domain_cells: 1_000_000,
                    shape_cells: 1_000_000,
                },
            )?;
            match (report.decision, report.absolute_curvature_upper) {
                (Decision::Within, Some(bound)) if bound <= limit_per_mm => upper = upper.max(bound),
                (Decision::Exceeds, _) => exceeding_faces.push(index),
                _ => unresolved_faces.push(index),
            }
        }
        Ok(CircularRimCurvatureAudit {
            limit_per_mm,
            upper_per_mm: (unresolved_faces.is_empty() && exceeding_faces.is_empty()).then_some(upper),
            unresolved_faces,
            exceeding_faces,
        })
    }
}

fn pair(a: usize, b: usize) -> Pair {
    [a.min(b), a.max(b)]
}

fn outer_edges(model: &Model, face: usize) -> BTreeSet<usize> {
    model.loops[model.faces[face].outer]
        .coedges
        .iter()
        .map(|c| c.edge)
        .collect()
}

fn vertices(model: &Model, edges: &BTreeSet<usize>) -> BTreeSet<usize> {
    edges
        .iter()
        .flat_map(|&e| model.edges[e].vertices)
        .collect()
}

// Symbolic trims use their whole chart, a conservative superset. Only
// wholly numeric authored loops with exact closure may prune a search cell.
struct Domain(Option<FaceDomain>);

impl DomainClassifier for Domain {
    fn classify_domain(
        &self,
        rectangle: [[f64; 2]; 2],
        max_cells: usize,
    ) -> Result<DomainClassification> {
        let (location, cells) = match &self.0 {
            Some(domain) => {
                let r = domain.classify(rectangle, max_cells)?;
                (r.location, r.cells)
            }
            None => (Location::Inside, 0),
        };
        Ok(DomainClassification { location, cells })
    }
}

impl RootedCircularRim {
    /// Recompute chart injectivity and pair coverage on the actual candidate.
    /// Unresolved entries do not admit the operation to the editor.
    pub fn audit_embedding(&self) -> Result<CircularRimEmbeddingAudit> {
        let model = &self.model;
        model.validate_active_edge_geometry()?;
        for root in &self.roots {
            if !root.reverify(model)? {
                return Err(refused("Circular rim root does not match the audited body"));
            }
        }
        let count = model.faces.len();
        if !(1..=64).contains(&count) {
            return Err(refused("Circular rim embedding audit needs 1..64 faces"));
        }
        let mut injective_faces = 0;
        let mut incidence = Vec::new();
        let mut domains = Vec::new();
        for (index, face) in model.faces.iter().enumerate() {
            let surface = &face.surface;
            injective_faces += usize::from(
                surface_injectivity::certify_chart(surface, 1024)?.proven
                    || surface_linear_monotonicity::inspect_candidate(surface, 2048)?.certified,
            );
            let mut exact = true;
            let mut endpoints = BTreeSet::new();
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let coedges = &model.loops[wire].coedges;
                endpoints.extend(coedges.iter().flat_map(|c| model.edges[c.edge].vertices));
                if coedges.iter().any(|c| c.trim().is_some()) {
                    exact = false;
                } else if exact {
                    let curves: Vec<_> = coedges.iter().map(|c| c.pcurve.clone()).collect();
                    exact = exact_loop_joins(&curves)? == Some(true);
                }
            }
            incidence.push(endpoints);
            domains.push(Domain(if exact {
                Some(FaceDomain::new(model, index, 1e-8)?)
            } else {
                None
            }));
        }

        let mut disjoint = BTreeSet::new();
        let mut confined = BTreeSet::new();
        let boundaries = super::circular_rim_rooted_boundaries(model, &self.roots)?;
        let planes: BTreeSet<_> = boundaries
            .iter()
            .flat_map(|b| &b.arcs)
            .map(|a| a.planar_face)
            .collect();
        for &face in &planes {
            disjoint.extend(
                self.separate_planar_face_supports(face, 100_000)?
                    .into_iter()
                    .map(|other| pair(face, other)),
            );
        }
        let rows = boundary_hull_contact::inspect_shared_height_edges(model)?;
        confined.extend(rows.iter().map(|(faces, _)| *faces));
        confined.extend(
            boundary_hull_contact::inspect_full_edge_contacts(model, 1e-8)?
                .into_iter()
                .map(|c| c.faces),
        );
        confined.extend(
            boundary_hull_contact::inspect_shared_height_seams(model)?
                .into_iter()
                .map(|(faces, _)| faces),
        );
        confined.extend(
            boundary_hull_contact::inspect_shared_height_vertices(model)?
                .into_iter()
                .map(|(faces, _)| faces),
        );
        confined.extend(
            self.inspect_split_row_contacts(100_000, 1_000_000)?
                .into_iter()
                .map(|(faces, _)| faces),
        );
        for &a in &planes {
            for &b in planes.range((std::ops::Bound::Excluded(a), std::ops::Bound::Unbounded)) {
                if self.prove_planar_wedge_contact([a, b], 100_000)? {
                    confined.insert([a, b]);
                    for (faces, has_vertex) in partition_contacts(model, [a, b], &rows) {
                        if has_vertex {
                            confined.insert(faces);
                        } else {
                            disjoint.insert(faces);
                        }
                    }
                }
            }
        }
        let mut unresolved_pairs = Vec::new();
        for a in 0..count {
            for b in a + 1..count {
                let key = [a, b];
                if disjoint.contains(&key) || confined.contains(&key) {
                    continue;
                }
                let s = [&model.faces[a].surface, &model.faces[b].surface];
                let proven = surface_contact_search::search(s[0], s[1], 128)?.absence_proven
                    || (incidence[a].is_disjoint(&incidence[b])
                        && surface_contact_search::search_domains(
                            s[0],
                            s[1],
                            [&domains[a], &domains[b]],
                            4096,
                            200_000,
                        )?
                        .absence_proven);
                if proven {
                    disjoint.insert(key);
                } else {
                    unresolved_pairs.push(key);
                }
            }
        }
        if !disjoint.is_disjoint(&confined) {
            return Err(refused("Conflicting circular rim contact evidence"));
        }
        Ok(CircularRimEmbeddingAudit {
            injective_faces,
            disjoint_pairs: disjoint.len(),
            confined_contacts: confined.len(),
            unresolved_pairs,
        })
    }
}

fn partition_contacts(model: &Model, planes: Pair, rows: &[(Pair, usize)]) -> BTreeMap<Pair, bool> {
    let outer = planes.map(|f| outer_edges(model, f));
    let dividing: BTreeSet<_> = outer[0].intersection(&outer[1]).copied().collect();
    let ends = vertices(model, &dividing);
    if !vertices(model, &outer[0])
        .intersection(&vertices(model, &outer[1]))
        .all(|v| ends.contains(v))
    {
        return BTreeMap::new();
    }
    let mut contacts = BTreeMap::new();
    for (i, [owner, neighbor]) in [planes, [planes[1], planes[0]]].into_iter().enumerate() {
        for &(faces, edge) in rows {
            if faces.contains(&owner)
                && !faces.contains(&neighbor)
                && outer[i].contains(&edge)
                && !dividing.contains(&edge)
            {
                let wall = faces[usize::from(faces[0] == owner)];
                let has_vertex = model.edges[edge].vertices.iter().any(|v| ends.contains(v));
                contacts
                    .entry(pair(wall, neighbor))
                    .and_modify(|old| *old |= has_vertex)
                    .or_insert(has_vertex);
            }
        }
    }
    contacts
}
