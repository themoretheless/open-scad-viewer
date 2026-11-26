use nurbs_core::ss_intersection as ss;
#[path = "common/periodic_ss_wire.rs"]
mod fixture;
use fixture::wire;

#[test]
fn noncontractible_periodic_boundary_has_relative_material_transitions() {
    let wire = wire();
    wire.reverify().unwrap();
    assert!(ss::qualify_original_ss_winding(&wire, 0, [0.25, 0.25], Default::default()).is_err());
    for (a, b, odd) in [
        ([0.25, 0.25], [0.25, 0.75], true),
        ([3.99, 0.25], [4.01, 0.75], true),
        ([0.1, 0.25], [3.9, 0.25], false),
        ([8.25, 0.25], [8.25, 0.75], true),
    ] {
        let proof =
            ss::qualify_original_ss_path_parity(&wire, 0, a, b, Default::default()).unwrap();
        assert_eq!(proof.odd_crossings(), odd, "{a:?} -> {b:?}");
        proof.reverify().unwrap();
        let reversed =
            ss::qualify_original_ss_path_parity(&wire, 0, b, a, Default::default()).unwrap();
        assert_eq!(reversed.odd_crossings(), odd);
    }
    assert!(
        ss::qualify_original_ss_path_parity(
            &wire,
            0,
            [0.25, 0.5],
            [0.25, 0.75],
            ss::OriginalSsPathLimits {
                max_segments: 4,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        ss::qualify_original_ss_path_parity(
            &wire,
            0,
            [0.25, 0.25],
            [8.25, 0.75],
            ss::OriginalSsPathLimits {
                max_periodic_copies: 1,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn periodic_path_certifies_the_entire_target_box() {
    let wire = wire();
    let from = [3.9, 0.25];
    for (target, odd) in [
        ([[3.875, 4.125], [0.625, 0.875]], true),
        ([[3.875, 4.125], [0.125, 0.375]], false),
        ([[3.875, 4.125], [0.25, 0.25]], false),
        ([[7.875, 8.125], [0.625, 0.875]], true),
    ] {
        let proof = ss::qualify_original_ss_path_box_parity(&wire, 0, from, target, Default::default()).unwrap();
        assert_eq!(proof.odd_crossings(), odd);
        proof.reverify().unwrap();
    }
    let touching = [[3.875, 4.125], [0.5, 0.875]];
    assert!(ss::qualify_original_ss_path_box_parity(
        &wire, 0, from, touching, ss::OriginalSsPathLimits { max_segments: 64, ..Default::default() },
    ).is_err());
}

#[test]
fn planar_projection_reports_an_interior_boundary_station() {
    let wire = wire();
    let error = wire.winding_box(1, [[0.67, 0.68]; 2], Default::default()).unwrap_err();
    assert_eq!(error.message, "Original UV winding query contains an interior boundary station");
}

#[test]
fn unordered_periodic_fragments_preserve_seam_bindings() {
    let original = wire();
    let mut edges = original.edges().to_vec();
    edges.reverse();
    for edge in edges.iter_mut().step_by(2) {
        *edge = ss::OriginalSsRootEdge::new(edge.end().clone(), edge.start().clone()).unwrap();
    }
    assert!(ss::OriginalSsRootWire::assemble_unoriented_cycles(edges[1..].to_vec()).is_err());
    assert!(ss::OriginalSsRootWire::assemble_unoriented_cycles(vec![edges[0].clone(); 2]).is_err());
    let mut branched = edges.clone();
    branched.push(edges[0].clone());
    assert!(ss::OriginalSsRootWire::assemble_unoriented_cycles(branched).is_err());
    let upper = fixture::wire_at_height(1.5);
    let mut mixed = upper.edges().to_vec();
    mixed.extend_from_slice(&edges);
    mixed.rotate_left(2);
    let separate = ss::OriginalSsRootWire::assemble_unoriented_cycles(mixed).unwrap();
    assert_eq!(separate.len(), 2);
    for cycle in separate { cycle.reverify().unwrap(); }
    let cycles = ss::OriginalSsRootWire::assemble_unoriented_cycles(edges).unwrap();
    assert_eq!(cycles.len(), 1);
    cycles[0].reverify().unwrap();
    assert_eq!(cycles[0].edges().len(), original.edges().len());
    assert!(cycles[0].edges().iter().flat_map(|e| [e.start(), e.end()])
        .any(|port| port.phase() == [1, 0, 0, 0]));
    let parity = ss::qualify_original_ss_path_parity(&cycles[0], 0,
        [3.99, 0.25], [4.01, 0.75], Default::default()).unwrap();
    assert!(parity.odd_crossings());
    parity.reverify().unwrap();
}

#[test]
fn independent_periodic_fragments_reconcile_before_ordering() {
    let independent = |height| {
        let source = fixture::wire_at_height(height);
        let copy = fixture::wire_at_height(height);
        source.edges().iter().enumerate().map(|(i, edge)| {
            if i % 2 == 0 { edge.clone() } else {
                let other = &copy.edges()[i];
                ss::OriginalSsRootEdge::new(other.end().clone(), other.start().clone()).unwrap()
            }
        }).collect::<Vec<_>>()
    };
    let mut edges = independent(1.);
    edges.extend(independent(1. + 1. / 1048576.));
    edges.reverse();
    assert!(ss::OriginalSsRootWire::assemble_unoriented_cycles(edges.clone()).is_err());
    assert!(ss::OriginalSsRootWire::assemble_reconciled_cycles(edges.clone(), Default::default(), 0).is_err());
    let cycles = ss::OriginalSsRootWire::assemble_reconciled_cycles(edges, Default::default(), 1024).unwrap();
    assert_eq!(cycles.len(), 2);
    for cycle in cycles {
        cycle.reverify().unwrap();
        assert!(cycle.edges().iter().flat_map(|e| [e.start(), e.end()])
            .any(|port| port.phase() == [1, 0, 0, 0]));
    }
}
