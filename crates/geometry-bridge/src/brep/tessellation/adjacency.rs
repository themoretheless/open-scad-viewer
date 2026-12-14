//! Ownership of indexed samples is topological. Different authored edges
//! may separate the same two faces, e.g. the four quadrants of a lens.
pub(in crate::brep) struct BoundaryOwners {
    vertices: Vec<Vec<usize>>,
    edges: Vec<Vec<usize>>,
}
impl BoundaryOwners {
    pub(in crate::brep) fn new(model: &brep_core::Model) -> Self {
        let mut vertices = vec![Vec::new(); model.vertices.len()];
        let mut edges = vec![Vec::new(); model.edges.len()];
        for (i, face) in model.faces.iter().enumerate() {
            let record = |owners: &mut Vec<usize>| {
                if owners.last() != Some(&i) {
                    owners.push(i);
                }
            };
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for c in &model.loops[wire].coedges {
                    record(&mut edges[c.edge]);
                    for v in model.edges[c.edge].vertices {
                        record(&mut vertices[v]);
                    }
                }
            }
        }
        Self { vertices, edges }
    }

    // The edge registry puts model vertices first. At a corner include
    // the complete star, even when the two wires choose different edges.
    pub(super) fn at(&self, position: usize, edge: usize) -> &[usize] {
        self.vertices.get(position).unwrap_or(&self.edges[edge])
    }

    pub(super) fn also_meet(&self, face: usize, a: &[usize], b: &[usize]) -> bool {
        let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        a.iter().any(|&i| i != face && b.binary_search(&i).is_ok())
    }
}
