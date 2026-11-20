use brep_core::{
    Model,
    feature_ops::edge_partition::{self, Limits},
};
fn source() -> Model {
    let mut m = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    m.edges[0].curve.weights = vec![1., 3.];
    for wire in &mut m.loops {
        for c in &mut wire.coedges {
            if c.edge == 0 {
                c.pcurve.weights = if c.reversed {
                    vec![3., 1.]
                } else {
                    vec![1., 3.]
                };
            }
        }
    }
    m.validate().unwrap();
    m
}
#[test]
fn actual_shared_cad_edge_children_reprove_the_complete_rational_world_root() {
    let source = source();
    let before = source.clone();
    let split = edge_partition::split(&source, 0, &[0.5], "exact-rational-root", Limits::default())
        .unwrap();
    assert_eq!(split.edges().len(), 2);
    let proof = split.exact_world_root_partition(1000000).unwrap().unwrap();
    assert_eq!(proof.source(), &source.edges[0].curve);
    assert_eq!(proof.range(), source.edges[0].curve.domain());
    proof.reverify(1000000).unwrap();
    assert!(split.exact_world_root_partition(1).unwrap().is_none());
    for &edge in split.edges() {
        assert_eq!(
            split
                .model()
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .filter(|c| c.edge == edge)
                .count(),
            2
        );
    }
    assert!(split.reverify().unwrap().boundary_complete);
    assert_eq!(source, before);
}

#[test]
fn retained_shared_edge_piece_proves_only_its_original_interval() {
    let source = brep_core::cuboid([0.; 3], [4., 8., 16.]).unwrap();
    let split = edge_partition::split(
        &source,
        0,
        &[0.25, 0.75],
        "retained-world-root",
        Limits::default(),
    )
    .unwrap();
    let proof = split
        .exact_world_root_range(1..2, 1_000_000)
        .unwrap()
        .unwrap();
    assert_eq!(proof.source(), &source.edges[0].curve);
    assert_eq!(proof.range(), [0.25, 0.75]);
    proof.reverify(1_000_000).unwrap();
    assert!(split.exact_world_root_range(1..2, 1).unwrap().is_none());
    assert!(split.exact_world_root_range(1..1, 1_000_000).is_err());
    assert_eq!(
        split
            .model()
            .loops
            .iter()
            .flat_map(|wire| &wire.coedges)
            .filter(|use_| use_.edge == split.edges()[1])
            .count(),
        2
    );
}
