//! Source-owned half-edge permutations using exact contact rotations.
use super::*;
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct OwnedOriginalCarrierCycles {
    graph: Arc<OwnedOriginalCarrierGraph>,
    limits: ContactPortOrderLimits,
    rotations: Vec<Vec<usize>>,
    successor: Vec<usize>,
    cycles: Vec<Vec<usize>>,
}
fn halfedge(p: OriginalCarrierIncidence) -> usize {
    2 * p.carrier + usize::from(p.direction < 0)
}
type CycleData = (Vec<Vec<usize>>, Vec<usize>, Vec<Vec<usize>>);
fn derive(graph: &OwnedOriginalCarrierGraph, limits: ContactPortOrderLimits) -> Result<CycleData> {
    graph.reverify_source()?;
    let mut rotations = Vec::new();
    for (vertex, incidence) in graph.vertices().iter().zip(graph.incidence()) {
        let rotation = match vertex {
            OriginalCarrierVertex::Contact(group) => {
                let order =
                    own_original_contact_port_order(graph.owner().atlas().clone(), *group, limits)?;
                let mut rotation = Vec::new();
                for port in order.ports() {
                    let matches=incidence.iter().filter(|p| {
                        if p.direction!=port.direction {return false;}
                        let carrier=&graph.owner().carriers()[p.carrier];
                        if carrier.source!=port.source {return false;}
                        let cut=&carrier.cuts[usize::from(p.direction<0)];
                        matches!(cut,OriginalCarrierCut::Contact{parameter_group,point_group} if *parameter_group==port.parameter_group && point_group==group)
                    }).copied().collect::<Vec<_>>();
                    if matches.len() != 1 {
                        return Err(refused(
                            "Contact rotation is not bijective with original carrier ends",
                        ));
                    }
                    rotation.push(halfedge(matches[0]));
                }
                if rotation.len() != incidence.len() {
                    return Err(refused(
                        "Original endpoint branch is missing from contact rotation",
                    ));
                }
                rotation
            }
            OriginalCarrierVertex::RationalEndpoint(_) => {
                if incidence.len() > 2 {
                    return Err(refused(
                        "Original endpoint needs a complete geometric branch rotation",
                    ));
                }
                incidence.iter().copied().map(halfedge).collect()
            }
        };
        rotations.push(rotation);
    }
    let n = 2 * graph.ends().len();
    let mut successor = vec![usize::MAX; n];
    for h in 0..n {
        let target = graph.ends()[h / 2][if h % 2 == 0 { 1 } else { 0 }];
        let rotation = &rotations[target];
        let twin = h ^ 1;
        let position = rotation
            .iter()
            .position(|p| *p == twin)
            .ok_or_else(|| refused("Original half-edge has no target twin"))?;
        successor[h] = rotation[(position + rotation.len() - 1) % rotation.len()];
    }
    let mut indegree = vec![0; n];
    for next in &successor {
        indegree[*next] += 1;
    }
    if indegree.iter().any(|d| *d != 1) {
        return Err(refused("Original face successor is not a permutation"));
    }
    let mut visited = vec![false; n];
    let mut cycles = Vec::new();
    for start in 0..n {
        if visited[start] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut h = start;
        while !visited[h] {
            visited[h] = true;
            cycle.push(h);
            h = successor[h];
        }
        if h != start {
            return Err(refused("Original face cycle joins an earlier orbit"));
        }
        cycles.push(cycle);
    }
    Ok((rotations, successor, cycles))
}
impl OwnedOriginalCarrierCycles {
    pub fn graph(&self) -> &Arc<OwnedOriginalCarrierGraph> {
        &self.graph
    }
    /// Half-edge 2*k follows original carrier k, 2*k+1 reverses it.
    pub fn rotations(&self) -> &[Vec<usize>] {
        &self.rotations
    }
    pub fn successor(&self) -> &[usize] {
        &self.successor
    }
    /// Oriented boundary walks; disconnected face components are not grouped.
    pub fn cycles(&self) -> &[Vec<usize>] {
        &self.cycles
    }
    /// A rational point in the left sector of each oriented walk, in cycle
    /// order. An exact transverse intersection census keeps the witness in
    /// that sector even when the arrangement includes open source curves.
    pub fn left_sector_points(&self, limits: OriginalBoundaryAssemblyLimits) -> Result<Vec<[Q; 2]>> {
        if limits.parameter_refinements > 512 || limits.radius_halvings > 512 {
            return Err(refused("Invalid sector witness allowance"));
        }
        let owner = self.graph.owner();
        self.cycles.iter().map(|walk| {
            for &half in walk {
                let carrier = &owner.carriers()[half / 2];
                let spans = cells(&owner.atlas().sources()[carrier.source])?
                    .into_iter().map(|cell| (cell.net, cell.domain)).collect::<Vec<_>>();
                let parameter = arithmetic::carrier_sides::interior(&spans, [
                    automatic_boundaries::bound(owner, carrier.source, &carrier.cuts[0])?,
                    automatic_boundaries::bound(owner, carrier.source, &carrier.cuts[1])?,
                ], limits.parameter_refinements);
                let Ok(t) = parameter else { continue; };
                let mut radius = Q::one();
                for _ in 0..=limits.radius_halvings {
                    if let Ok(points) = carrier_sides::transverse_points(
                        owner, carrier.source, &t, &radius, limits.parameter_refinements,
                    ) {
                        return Ok(points[half % 2].clone());
                    }
                    radius /= Q::from_integer(2.into());
                }
            }
            Err(refused("No certified transverse point for original boundary walk"))
        }).collect()
    }
    /// Trace the interface of a selection in walk order. This is a topological
    /// operation; the caller is responsible for the material labels and for
    /// assigning the same label to walks bounding the same physical region.
    pub fn selected_boundaries(&self, selected_walks: &[bool]) -> Result<Vec<Vec<usize>>> {
        if selected_walks.len() != self.cycles.len() {
            return Err(refused("Each original boundary walk needs one selection"));
        }
        let mut left = vec![0; self.successor.len()];
        for (walk, &selected) in self.cycles.iter().zip(selected_walks) {
            for &dart in walk {
                left[dart] = i64::from(selected);
            }
        }
        let (_, _, boundaries) = filled_selection::Halfedges {
            count: left.len(),
            rotations: &self.rotations,
            side: |h: usize| [left[h], left[h ^ 1]],
            arrive: |h: usize| (self.graph.ends()[h / 2][1 - h % 2], h ^ 1),
            messages: &filled_boundaries::MESSAGES,
        }.select()?;
        Ok(boundaries)
    }
    /// Materialize selected walks as oriented rational NURBS wires when the
    /// carrier cuts admit exact rational parameters and binary curve controls.
    pub fn selected_pcurve_wires(&self, selected_walks: &[bool]) -> Result<Vec<Vec<Curve>>> {
        let boundaries = self.selected_boundaries(selected_walks)?;
        let owner = self.graph.owner();
        let mut source_counts = vec![0; owner.atlas().sources().len()];
        for carrier in owner.carriers() {
            source_counts[carrier.source] += 1;
        }
        boundaries.into_iter().map(|walk| {
            let mut wire = Vec::new();
            for dart in walk {
                let carrier = &owner.carriers()[dart / 2];
                let curve = &owner.atlas().sources()[carrier.source];
                let mut interval = curve.domain().map(|t| Q::from_float(t).unwrap());
                if source_counts[carrier.source] > 1 {
                    for (end, cut) in interval.iter_mut().zip(&carrier.cuts) {
                        let value = automatic_boundaries::bound(owner, carrier.source, cut)?;
                        if value.value.len() <= 1 {
                            *end = value.value.first().cloned().unwrap_or_else(Q::zero);
                            continue;
                        }
                        let root = if value.interval[0] == value.interval[1] {
                            value.interval[0].clone()
                        } else if value.primitive.len() == 2 && !value.primitive[1].is_zero() {
                            -&value.primitive[0] / &value.primitive[1]
                        } else {
                            return Err(refused("Selected carrier needs an algebraic parameter cut"));
                        };
                        *end = value.value.iter().rev()
                            .fold(Q::zero(), |acc, coefficient| acc * &root + coefficient);
                    }
                }
                if dart % 2 == 1 { interval.swap(0, 1); }
                wire.extend(crate::profile::pcurve_trim::restrict_pcurve(curve, interval)?);
            }
            Ok(wire)
        }).collect()
    }
    /// Group a bounded planar selection into faces, outer wire first. The
    /// complete winding vector identifies which material region borders each
    /// wire, including islands nested inside holes.
    pub fn selected_face_wires(
        &self, selected: &[bool], limits: OriginalBoundaryAssemblyLimits,
    ) -> Result<Vec<Vec<Vec<Curve>>>> {
        use std::collections::{BTreeMap, BTreeSet};
        let boundaries = self.selected_boundaries(selected)?;
        let wires = self.selected_pcurve_wires(selected)?;
        let mut signatures = Vec::new();
        for (point, &keep) in self.left_sector_points(limits)?.iter().zip(selected) {
            let winding = if wires.is_empty() {
                Vec::new()
            } else {
                certify_rational_point_winding(&wires, point.clone().map(|q| ratio(&q)))?.windings
            };
            if winding.iter().any(|&w| !(-1..=1).contains(&w))
                || winding.iter().sum::<i64>() != i64::from(keep) {
                return Err(refused("Selected walks disagree with bounded material winding"));
            }
            signatures.push(winding);
        }
        let mut incident = vec![0; self.successor.len()];
        for (index, walk) in self.cycles.iter().enumerate() {
            for &h in walk { incident[h] = index; }
        }
        let mut regions = BTreeMap::new();
        for (index, walk) in boundaries.iter().enumerate() {
            let signature = &signatures[incident[walk[0]]];
            let mut vertices = BTreeSet::new();
            for &h in walk {
                if &signatures[incident[h]] != signature
                    || !vertices.insert(self.graph.ends()[h / 2][h % 2]) {
                    return Err(refused("Selected wire has ambiguous region or repeated vertex"));
                }
            }
            let (outer, holes) = regions.entry(signature).or_insert((None, Vec::new()));
            match signature[index] {
                1 if outer.is_none() => *outer = Some(index),
                0 => holes.push(index),
                _ => return Err(refused("Selected face has ambiguous outer boundary")),
            }
        }
        regions.into_values().map(|(outer, holes)| {
            let outer = outer.ok_or_else(|| refused("Selected holes have no enclosing outer wire"))?;
            Ok(std::iter::once(outer).chain(holes).map(|i| wires[i].clone()).collect())
        }).collect()
    }
    pub fn reverify_source(&self) -> Result<()> {
        let (rotations, successor, cycles) = derive(&self.graph, self.limits)?;
        if rotations != self.rotations || successor != self.successor || cycles != self.cycles {
            return Err(refused(
                "Original contact rotations or boundary walks changed",
            ));
        }
        Ok(())
    }
}
/// Construct left-side boundary walks from exact original contact rotations.
/// Walks retain bridges and both loop sides. Winding, holes and filled-face
/// selection require further proof; these walks alone never admit material.
pub fn own_original_carrier_cycles(
    graph: Arc<OwnedOriginalCarrierGraph>,
    limits: ContactPortOrderLimits,
) -> Result<OwnedOriginalCarrierCycles> {
    let (rotations, successor, cycles) = derive(&graph, limits)?;
    Ok(OwnedOriginalCarrierCycles {
        graph,
        limits,
        rotations,
        successor,
        cycles,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_walk_replay_rejects_permutation_and_rotation_tampering() {
        let source = Curve::from_polyline(vec![vec![0., 0.], vec![1., 1.]]).unwrap();
        let a = Arc::new(
            assemble_original_contact_atlas(&[source], 1e-12, ContactAtlasLimits::default())
                .unwrap(),
        );
        let carriers = Arc::new(own_original_carriers(a).unwrap());
        let graph = Arc::new(own_original_carrier_graph(carriers).unwrap());
        let c = own_original_carrier_cycles(graph, ContactPortOrderLimits::default()).unwrap();
        c.reverify_source().unwrap();
        let mut bad = c.clone();
        bad.successor[0] = 0;
        assert!(bad.reverify_source().is_err());
        let mut bad = c.clone();
        bad.rotations[0].clear();
        assert!(bad.reverify_source().is_err());
        let mut bad = c;
        bad.cycles[0].reverse();
        assert!(bad.reverify_source().is_err());
    }
}
