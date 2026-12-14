use brep_topology::{ChangeKind, ChangeProvenance, ChangeSet, TopoId, TopoKind, TopologyChange};

fn transition(a: TopoId, b: TopoId) -> TopologyChange {
    TopologyChange {
        kind: ChangeKind::Modified,
        topo_kind: TopoKind::Face,
        parents: vec![a],
        children: vec![b],
        provenance: ChangeProvenance {
            operation: "offset".into(),
            operand: None,
            occurrence: "outer".into(),
        },
        role: "face".into(),
        anchor: None,
    }
}

#[test]
fn deep_history_parallel_edges_and_back_links() {
    let ids: Vec<_> = (0..25_000_u32)
        .map(|i| TopoId::derive(TopoKind::Face, "source", "part", "face", &i.to_be_bytes()))
        .collect();
    let mut graph = ChangeSet {
        nodes: ids.iter().map(|&id| (id, TopoKind::Face)).collect(),
        changes: ids.windows(2).map(|p| transition(p[0], p[1])).collect(),
    };
    graph.changes.push(transition(ids[0], ids[1]));
    graph.changes.push(transition(ids[0], ids[700]));
    graph.validate().unwrap();
    graph
        .changes
        .push(transition(*ids.last().unwrap(), ids[200]));
    assert!(graph.validate().unwrap_err().message.contains("acyclic"));
    let mut split = transition(ids[0], ids[1]);
    split.kind = ChangeKind::Split;
    split.children = ids[1..].to_vec();
    graph.changes = vec![split];
    graph.validate().unwrap();
    graph.changes[0].children.push(ids[77]);
    assert!(graph.validate().unwrap_err().message.contains("unique"));
}
