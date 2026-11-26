pub fn open_patch(source: &brep_core::Model, faces: &[usize]) -> brep_core::Model {
    let mut model = source.clone();
    model.faces = faces.iter().map(|&id| source.faces[id].clone()).collect();
    model.loops.clear();
    model.edges.clear();
    model.vertices.clear();
    let mut vertices = std::collections::BTreeMap::new();
    let mut edges = std::collections::BTreeMap::new();
    let mut loops = Vec::new();
    for face in &mut model.0.faces {
        let mut wire = source.loops[face.outer].clone();
        face.outer = loops.len();
        for coedge in &mut wire.coedges {
            coedge.edge = *edges.entry(coedge.edge).or_insert_with(|| {
                let mut edge = source.edges[coedge.edge].clone();
                edge.vertices = edge.vertices.map(|v| {
                    *vertices.entry(v).or_insert_with(|| {
                        let index = model.0.vertices.len();
                        model.0.vertices.push(source.vertices[v].clone());
                        index
                    })
                });
                let index = model.0.edges.len();
                model.0.edges.push(edge);
                index
            });
        }
        loops.push(wire);
    }
    model.loops = loops;
    model.shells[0].faces = faces.iter().map(|&id| &source.shells[0].faces[id]).enumerate()
        .map(|(face, use_)| brep_core::FaceUse { face, reversed: use_.reversed })
        .collect();
    model.shells[0].closed = false;
    model.bodies.clear();
    model.rebuild_topology_ids();
    model
}
