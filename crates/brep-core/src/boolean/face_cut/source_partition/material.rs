//! Propagate qualified material seeds across original rims and physical SS arcs.
use super::*;
use crate::closed_solid::{
    BooleanFaceDisposition, BooleanFaceSeedLimits, BooleanMaterialOp, BooleanSourceSide,
    QualifiedClosedSolid,
};
use num_rational::BigRational as Q;

pub struct PartitionMaterial<'a> {
    chains: SectionChains,
    conic_regions: BTreeMap<usize, ConicRegion>,
    cut: &'a QualifiedTargetCut,
    source: SourcePartition,
    source_inside: Vec<bool>,
    target_inside: Vec<bool>,
}

impl<'a> PartitionMaterial<'a> {
    pub fn source(&self) -> &SourcePartition {
        &self.source
    }
    pub fn target(&self) -> &crate::face_cut::TargetTopology {
        &self.cut.layout().subdivided_target
    }
    pub fn source_inside_target(&self) -> &[bool] {
        &self.source_inside
    }
    pub fn target_inside_source(&self) -> &[bool] {
        &self.target_inside
    }

    /// Face IDs belong to the respective whole partition. Each retained use
    /// already includes the original shell orientation and any material flip.
    pub fn selected(
        &self,
        operation: BooleanMaterialOp,
        source_side: BooleanSourceSide,
    ) -> [Vec<FaceUse>; 2] {
        let target_side = match source_side {
            BooleanSourceSide::First => BooleanSourceSide::Second,
            BooleanSourceSide::Second => BooleanSourceSide::First,
        };
        let select = |shells: &[brep_topology::Shell], side, inside: &[bool]| {
            shells
                .iter()
                .flat_map(|s| &s.faces)
                .filter_map(|u| {
                    let flip = match operation.face_disposition(side, inside[u.face]) {
                        BooleanFaceDisposition::Discard => return None,
                        BooleanFaceDisposition::Keep => false,
                        BooleanFaceDisposition::Reverse => true,
                    };
                    Some(FaceUse {
                        face: u.face,
                        reversed: u.reversed ^ flip,
                    })
                })
                .collect()
        };
        [
            select(&self.source.shells, source_side, &self.source_inside),
            select(&self.target().shells, target_side, &self.target_inside),
        ]
    }
}

fn seed(
    owner: &QualifiedClosedSolid,
    other: &QualifiedClosedSolid,
    i: usize,
    directions: &[[f64; 3]],
    limits: BooleanFaceSeedLimits,
) -> Result<Option<bool>> {
    let domain = crate::boolean_robustness::surface_uv_domains(&owner.model().faces[i].surface);
    let uv = domain.map(|[a, b]| {
        (Q::from_float(a).unwrap() + Q::from_float(b).unwrap()) / Q::from_integer(2.into())
    });
    other.classify_face_witness(
        owner.model(),
        i,
        &uv,
        directions,
        limits,
        owner.admission_policy().tolerance_uv,
    )
}

fn propagate<E, S, P, V>(
    t: &brep_topology::Model<E, S, P, V>,
    mut labels: Vec<Option<bool>>,
    crosses: impl Fn(&E) -> bool,
) -> Result<Vec<bool>> {
    let mut uses = vec![[None; 2]; t.edges.len()];
    for shell in &t.shells {
        for u in &shell.faces {
            let f = &t.faces[u.face];
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &t.loops[w].coedges {
                    if uses[c.edge][usize::from(c.reversed ^ u.reversed)]
                        .replace(u.face)
                        .is_some()
                    {
                        return Err(unresolved("Repeated oriented use on material partition"));
                    }
                }
            }
        }
    }
    let mut neighbours = vec![Vec::new(); labels.len()];
    for (edge, ends) in t.edges.iter().zip(uses) {
        let [Some(a), Some(b)] = ends else {
            return Err(unresolved("Open edge on material partition"));
        };
        let toggle = crosses(&edge.curve);
        neighbours[a].push((b, toggle));
        neighbours[b].push((a, toggle));
    }
    let mut queue: Vec<_> = (0..labels.len()).filter(|&i| labels[i].is_some()).collect();
    while let Some(i) = queue.pop() {
        let inside = labels[i].unwrap();
        for &(j, toggle) in &neighbours[i] {
            let next = inside ^ toggle;
            match labels[j] {
                Some(v) if v != next => {
                    return Err(unresolved("Conflicting material across partition edges"));
                }
                Some(_) => (),
                None => {
                    labels[j] = Some(next);
                    queue.push(j);
                }
            }
        }
    }
    labels
        .into_iter()
        .collect::<Option<_>>()
        .ok_or_else(|| unresolved("Disconnected material component lacks a qualified seed"))
}

fn separated(
    source: &crate::Surface,
    source_bounds: [[f64; 2]; 3],
    target: &crate::Surface,
    bounds: [[f64; 2]; 3],
) -> bool {
    (0..3).any(|k| bounds[k][1] < source_bounds[k][0] || source_bounds[k][1] < bounds[k][0])
        || crate::control_hull_separation::inspect(source, target, 64).0
}

impl QualifiedTargetCut {
    /// Original [source, target] face IDs without a strict separation proof.
    /// Ordered by target, then source. Touching carriers remain candidates.
    pub fn candidate_face_pairs(
        source: &QualifiedClosedSolid,
        target: &QualifiedClosedSolid,
    ) -> Result<Vec<[usize; 2]>> {
        let sources = source
            .model()
            .faces
            .iter()
            .map(|face| Ok((&face.surface, control_bounds(&face.surface)?)))
            .collect::<Result<Vec<_>>>()?;
        let mut pairs = Vec::new();
        for (j, target_face) in target.model().faces.iter().enumerate() {
            let bounds = control_bounds(&target_face.surface)?;
            for (i, &(surface, source_bounds)) in sources.iter().enumerate() {
                if !separated(surface, source_bounds, &target_face.surface, bounds) {
                    pairs.push([i, j]);
                }
            }
        }
        Ok(pairs)
    }

    pub fn candidate_target_faces(
        source: &QualifiedClosedSolid,
        target: &QualifiedClosedSolid,
    ) -> Result<Vec<usize>> {
        let mut faces: Vec<_> = Self::candidate_face_pairs(source, target)?
            .into_iter()
            .map(|pair| pair[1])
            .collect();
        faces.dedup();
        Ok(faces)
    }

    pub fn classify_partitions(
        &self,
        directions: &[[f64; 3]],
        limits: BooleanFaceSeedLimits,
    ) -> Result<PartitionMaterial<'_>> {
        let [a, b] = self.operands();
        let layout = self.layout();
        let (partition, chains, conic_regions) = self.partition_with_chains()?;
        let mut source_seeds = vec![None; partition.faces.len()];
        let mut target_seeds = vec![None; layout.subdivided_target.faces.len()];
        for (i, &label) in layout.crossing_parity.iter().enumerate() {
            target_seeds[i] = Some(label);
        }
        let source_bounds = a
            .model()
            .faces
            .iter()
            .map(|f| control_bounds(&f.surface))
            .collect::<Result<Vec<_>>>()?;
        let mut next = layout.topology.faces.len();
        for (j, target) in b.model().faces.iter().enumerate() {
            let bounds = control_bounds(&target.surface)?;
            for (i, source) in a.model().faces.iter().enumerate() {
                let disjoint =
                    separated(&source.surface, source_bounds[i], &target.surface, bounds);
                if j != layout.face && !disjoint {
                    return Err(unresolved(
                        "An additional target face requires a section census",
                    ));
                }
                if j == layout.face && disjoint {
                    source_seeds[i] = seed(a, b, i, directions, limits)?;
                }
            }
            if j != layout.face {
                target_seeds[next] = seed(b, a, j, directions, limits)?;
                next += 1;
            }
        }
        let source_inside = propagate(&partition, source_seeds, |e| {
            matches!(e, Conic { .. } | Regular(MixedEdge::Root(_)))
        })?;
        let target_inside = propagate(&layout.subdivided_target, target_seeds, |e| {
            matches!(e, crate::face_cut::TargetEdge::Section { .. })
        })?;
        Ok(PartitionMaterial {
            conic_regions,
            chains,
            cut: self,
            source: partition,
            source_inside,
            target_inside,
        })
    }
}

#[path = "material/seams.rs"]
mod seams;
pub use seams::{OperandIndex, SewnProjection, SewnTopology};

#[path = "material/volume.rs"]
mod volume;
pub use volume::PartitionVolume;

#[path = "material/nesting.rs"]
mod nesting;
pub use nesting::OrientedShells;

#[path = "material/boundary_flux.rs"]
mod boundary_flux;
pub(crate) use boundary_flux::ArcCover;
pub use boundary_flux::{BoundaryFlux, BoundaryFluxRefinement};
