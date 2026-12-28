//! model identity operations: prepare_face_identity.
use super::{ancestry::Pieces, *};
use std::collections::HashMap;

impl Model {
    pub(super) fn prepare_face_identity(&self, face: &Face, key: String) -> FaceIdentityRegion {
        let plane = Self::axis_plane(&face.surface);
        let triangles = plane
            .and_then(|(axis, _, _)| self.face_region(face, axis))
            .map(|region| {
                region
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|triangle| {
                        [
                            region.positions[triangle[0] as usize],
                            region.positions[triangle[1] as usize],
                            region.positions[triangle[2] as usize],
                        ]
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        for point in triangles.iter().flatten() {
            for axis in 0..2 {
                bounds[0][axis] = bounds[0][axis].min(point[axis]);
                bounds[1][axis] = bounds[1][axis].max(point[axis]);
            }
        }
        FaceIdentityRegion {
            key,
            plane,
            triangles,
            bounds,
        }
    }
    pub(super) fn face_relation(
        target: &FaceIdentityRegion,
        candidate: &FaceIdentityRegion,
    ) -> bool {
        if target.key == candidate.key {
            return true;
        }
        // Conservative planar-region evidence; general correspondence must
        // come from operation provenance, not guessed centroid proximity.
        let (Some((axis, coordinate, _)), Some((other_axis, other_coordinate, _))) =
            (target.plane, candidate.plane)
        else {
            return false;
        };
        if axis != other_axis || coordinate != other_coordinate {
            return false;
        }
        if (0..2).any(|axis| {
            target.bounds[1][axis].min(candidate.bounds[1][axis])
                <= target.bounds[0][axis].max(candidate.bounds[0][axis])
        }) {
            return false;
        }
        target.triangles.iter().any(|a| {
            candidate
                .triangles
                .iter()
                .any(|b| Self::triangles_overlap(*a, *b))
        })
    }
    pub(crate) fn record_relations(
        records: &mut Vec<TopologyLineageRecord>,
        entity_kind: &str,
        source_ids: &[TopoId],
        target_ids: &[TopoId],
        relations: &[Vec<usize>],
    ) {
        let mut children = vec![Vec::new(); source_ids.len()];
        for (child, parents) in relations.iter().enumerate() {
            for &parent in parents {
                children[parent].push(child);
            }
        }
        let mut record = |operation: &str, parents: Vec<TopoId>, children: Vec<TopoId>| {
            records.push(TopologyLineageRecord {
                operation: operation.into(),
                entity_kind: entity_kind.into(),
                parents,
                children,
            });
        };
        for (parent, children) in source_ids.iter().zip(&children) {
            if children.len() > 1 {
                let children = children.iter().map(|&child| target_ids[child]).collect();
                record("split", vec![*parent], children);
            }
        }
        for (child, parents) in target_ids.iter().zip(relations) {
            let parent_ids: Vec<_> = parents.iter().map(|&parent| source_ids[parent]).collect();
            if parent_ids.len() > 1 {
                record("merge", parent_ids, vec![*child]);
            } else if parent_ids.len() == 1
                && parent_ids[0] != *child
                && children[parents[0]].len() == 1
            {
                record("persist", parent_ids, vec![*child]);
            }
        }
    }
    pub(super) fn preserve_unique_ids<'a>(
        target: &mut [TopoId],
        sources: impl Iterator<Item = (&'a [TopoId], &'a [TopoId])>,
    ) {
        let mut matches = BTreeMap::<TopoId, BTreeSet<TopoId>>::new();
        for (geometry_ids, authored_ids) in sources {
            for (geometry, authored) in geometry_ids.iter().zip(authored_ids) {
                matches.entry(*geometry).or_default().insert(*authored);
            }
        }
        let candidates: Vec<_> = target
            .iter()
            .map(|geometry| {
                matches
                    .get(geometry)
                    .and_then(|parents| (parents.len() == 1).then(|| *parents.first().unwrap()))
            })
            .collect();
        let mut counts = BTreeMap::<TopoId, usize>::new();
        for id in candidates.iter().flatten() {
            *counts.entry(*id).or_default() += 1;
        }
        let mut occupied = target.iter().copied().collect::<BTreeSet<_>>();
        for (id, candidate) in target.iter_mut().zip(candidates) {
            if let Some(candidate) = candidate
                && counts[&candidate] == 1
                && (candidate == *id || !occupied.contains(&candidate))
            {
                occupied.remove(id);
                occupied.insert(candidate);
                *id = candidate;
            }
        }
    }
    /// Source entities every vertex, edge and face is made of, by the present
    /// geometry keys of this model.
    fn source_parents(&self, sources: &[&Model], geometries: &[Model]) -> [Parents; 3] {
        let mut vertices = vec![BTreeSet::new(); self.vertices.len()];
        let mut edges = vec![BTreeSet::new(); self.edges.len()];
        let mut faces = vec![BTreeSet::new(); self.faces.len()];
        let places = index(self.vertices.iter().map(|vertex| place(vertex.point)));
        let edge_keys = index(self.1.edges.iter().copied());
        let face_keys = index(self.1.faces.iter().copied());
        let regions = self.identity_regions(&self.1.faces);
        let pieces = Pieces::new(self);
        for (source, geometry) in sources.iter().zip(geometries) {
            let others = index(source.vertices.iter().map(|vertex| place(vertex.point)));
            for (at, mine) in &others {
                let targets = places.get(at).map_or(&[][..], |found| found);
                // As many vertices at one place as before are the same ones in
                // the same order: unsewn sheets may touch in a point.
                if targets.len() == mine.len() {
                    for (&target, &other) in targets.iter().zip(mine) {
                        vertices[target].insert(source.1.vertices[other]);
                    }
                    continue;
                }
                for &target in targets {
                    vertices[target].extend(mine.iter().map(|&other| source.1.vertices[other]));
                }
            }
            let mut cut = Vec::new();
            for (other, (key, id)) in geometry.1.edges.iter().zip(&source.1.edges).enumerate() {
                match edge_keys.get(key) {
                    Some(whole) => whole.iter().for_each(|&target| {
                        edges[target].insert(*id);
                    }),
                    None => cut.push(other),
                }
            }
            let others = Pieces::new(source);
            for [target, other] in pieces
                .collinear_edges(&others)
                .into_iter()
                .chain(pieces.shared_edges(&others, &cut))
            {
                edges[target].insert(source.1.edges[other]);
            }
            let mut cut = Vec::new();
            for (other, (key, id)) in geometry.1.faces.iter().zip(&source.1.faces).enumerate() {
                match face_keys.get(key) {
                    Some(whole) => whole.iter().for_each(|&target| {
                        faces[target].insert(*id);
                    }),
                    None => cut.push(other),
                }
            }
            for (other, region) in source
                .identity_regions(&geometry.1.faces)
                .iter()
                .enumerate()
            {
                for (target, mine) in regions.iter().enumerate() {
                    if Self::face_relation(mine, region) {
                        faces[target].insert(source.1.faces[other]);
                    }
                }
            }
            for [target, other] in pieces.shared_faces(&others, &cut) {
                faces[target].insert(source.1.faces[other]);
            }
        }
        [vertices, edges, faces]
    }

    fn identity_regions(&self, keys: &[TopoId]) -> Vec<FaceIdentityRegion> {
        self.faces
            .iter()
            .zip(keys)
            .map(|(face, key)| self.prepare_face_identity(face, key.to_string()))
            .collect()
    }

    pub fn inherit_topology_ids(&mut self, sources: &[&Model]) {
        let inherited_lineage: Vec<_> = sources
            .iter()
            .flat_map(|source| source.1.lineage.iter().cloned())
            .collect();
        self.rebuild_topology_ids();
        self.1.lineage = inherited_lineage;
        // Authored IDs can differ from the geometry after explicit transforms.
        let geometries: Vec<_> = sources
            .iter()
            .map(|source| {
                let mut geometry = (*source).clone();
                geometry.rebuild_topology_ids();
                geometry
            })
            .collect();
        let parents = self.source_parents(sources, &geometries);
        macro_rules! preserve {
            ($kind:ident) => {
                Self::preserve_unique_ids(
                    &mut self.1.$kind,
                    sources.iter().zip(&geometries).map(|(source, geometry)| {
                        (geometry.1.$kind.as_slice(), source.1.$kind.as_slice())
                    }),
                );
            };
        }
        preserve!(vertices);
        preserve!(edges);
        preserve!(loops);
        preserve!(faces);
        preserve!(shells);
        preserve!(bodies);
        for (kind, parents, target_ids) in [
            ("vertex", &parents[0], &self.1.vertices),
            ("edge", &parents[1], &self.1.edges),
            ("face", &parents[2], &self.1.faces),
        ] {
            let parent_ids: Vec<_> = parents
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let relations: Vec<Vec<usize>> = parents
                .iter()
                .map(|set| {
                    set.iter()
                        .filter_map(|parent| parent_ids.binary_search(parent).ok())
                        .collect()
                })
                .collect();
            Self::record_relations(
                &mut self.1.lineage,
                kind,
                &parent_ids,
                target_ids,
                &relations,
            );
        }
        self.refresh_change_set(sources);
    }
}

type Parents = Vec<BTreeSet<TopoId>>;

/// Exact bits of a point; both zeros are one coordinate.
fn place(point: [f64; 3]) -> [u64; 3] {
    point.map(|value| (value + 0.).to_bits())
}

fn index<K: Eq + std::hash::Hash>(keys: impl Iterator<Item = K>) -> HashMap<K, Vec<usize>> {
    let mut out: HashMap<K, Vec<usize>> = HashMap::new();
    for (position, key) in keys.enumerate() {
        out.entry(key).or_default().push(position);
    }
    out
}
