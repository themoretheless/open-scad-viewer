//! Redundant contracts for the geometry-independent indexed B-rep topology.
//!
//! The suite repeats the same invariants through four independent surfaces:
//! the Euler operators, the explorer queries, the revision store transaction
//! boundary and the persistent-naming DAG. A regression in one path cannot
//! silently agree with a wrong expectation in another.

use brep_topology::{
    Body, ChangeKind, ChangeProvenance, ChangeSet, Coedge, CoedgeTrim, Edge, EditScope, Face,
    FaceUse, Loop, MAX_COEDGES, MAX_MODEL_ENTITIES, MAX_MODEL_FACES, Model, RevisionState, Shell, TopoId,
    TopoKind, TopologyChange, TopologySnapshot, TopologyStore, Vertex,
};
use std::collections::BTreeMap;

type M = Model<(), (), ()>;
type MutationCase = (&'static str, Box<dyn Fn(&mut M)>);
type ErrorCase<'a> = (
    &'static str,
    Box<dyn Fn() -> Result<M, brep_topology::Error> + 'a>,
);
type ScopedEdit = fn(&mut M) -> brep_topology::Result<EditScope>;

fn tetrahedron() -> M {
    Model {
        vertices: vec![
            Vertex {
                point: [0., 0., 0.],
            },
            Vertex {
                point: [1., 0., 0.],
            },
            Vertex {
                point: [0., 1., 0.],
            },
            Vertex {
                point: [0., 0., 1.],
            },
        ],
        edges: vec![
            Edge {
                degenerate: false,
                vertices: [0, 1],
                curve: (),
            },
            Edge {
                degenerate: false,
                vertices: [1, 2],
                curve: (),
            },
            Edge {
                degenerate: false,
                vertices: [2, 0],
                curve: (),
            },
            Edge {
                degenerate: false,
                vertices: [0, 3],
                curve: (),
            },
            Edge {
                degenerate: false,
                vertices: [1, 3],
                curve: (),
            },
            Edge {
                degenerate: false,
                vertices: [2, 3],
                curve: (),
            },
        ],
        loops: vec![
            Loop {
                coedges: vec![
                    Coedge::new(0, true, ()),
                    Coedge::new(2, true, ()),
                    Coedge::new(1, true, ()),
                ],
            },
            Loop {
                coedges: vec![
                    Coedge::new(0, false, ()),
                    Coedge::new(4, false, ()),
                    Coedge::new(3, true, ()),
                ],
            },
            Loop {
                coedges: vec![
                    Coedge::new(1, false, ()),
                    Coedge::new(5, false, ()),
                    Coedge::new(4, true, ()),
                ],
            },
            Loop {
                coedges: vec![
                    Coedge::new(2, false, ()),
                    Coedge::new(3, false, ()),
                    Coedge::new(5, true, ()),
                ],
            },
        ],
        faces: (0..4)
            .map(|outer| Face {
                surface: (),
                outer,
                holes: vec![],
            })
            .collect(),
        shells: vec![Shell {
            faces: (0..4)
                .map(|face| FaceUse {
                    face,
                    reversed: false,
                })
                .collect(),
            closed: true,
        }],
        bodies: vec![Body {
            outer_shell: 0,
            inner_shells: vec![],
        }],
        tolerance_mm: 1e-7,
    }
}

fn quad() -> M {
    Model {
        vertices: vec![
            Vertex {
                point: [0., 0., 0.],
            },
            Vertex {
                point: [1., 0., 0.],
            },
            Vertex {
                point: [1., 1., 0.],
            },
            Vertex {
                point: [0., 1., 0.],
            },
        ],
        edges: (0..4)
            .map(|edge| Edge {
                degenerate: false,
                vertices: [edge, (edge + 1) % 4],
                curve: (),
            })
            .collect(),
        loops: vec![Loop {
            coedges: (0..4).map(|edge| Coedge::new(edge, false, ())).collect(),
        }],
        faces: vec![Face {
            surface: (),
            outer: 0,
            holes: vec![],
        }],
        shells: vec![Shell {
            faces: vec![FaceUse {
                face: 0,
                reversed: false,
            }],
            closed: false,
        }],
        bodies: vec![],
        tolerance_mm: 1e-7,
    }
}

fn empty_model() -> M {
    Model {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: 1e-7,
    }
}

fn assert_tetra_invariants(model: &M) {
    model.validate_topology().unwrap();
    assert_eq!(model.euler_characteristic(), 2);
    assert_eq!(model.shell_euler_characteristic(0), Some(2));
    assert_eq!(model.shell_genus(0), Some(0));
    assert_eq!(model.genus(), 0);
    assert!(model.boundary_edges().is_empty());
    assert!(model.non_manifold_edges().is_empty());
    assert!(model.isolated_vertices().is_empty());
    assert_eq!(model.connected_face_components(), 1);
    assert_eq!(model.face_loop_counts().len(), model.faces.len());
    for face in 0..model.faces.len() {
        assert_eq!(model.face_edges(face).len(), 3);
        assert_eq!(model.adjacent_faces(face).len(), 3);
    }
    for vertex in 0..model.vertices.len() {
        assert_eq!(model.vertex_edges(vertex).len(), 3);
    }
}

#[test]
fn explorer_queries_agree_with_authored_tetrahedron_and_quad() {
    let tetra = tetrahedron();
    assert_tetra_invariants(&tetra);
    assert_eq!(
        brep_topology::explorer::euler_characteristic(&tetra),
        tetra.euler_characteristic()
    );
    assert_eq!(brep_topology::explorer::genus(&tetra), tetra.genus());

    let quad_model = quad();
    quad_model.validate_topology().unwrap();
    assert_eq!(quad_model.euler_characteristic(), 1);
    assert_eq!(quad_model.boundary_edges().len(), 4);
    assert!(quad_model.non_manifold_edges().is_empty());
    assert_eq!(quad_model.shell_genus(0), None);
    assert_eq!(quad_model.connected_face_components(), 1);
    assert!(quad_model.isolated_vertices().is_empty());
    assert_eq!(quad_model.face_loop_counts(), vec![(0, 1)]);
    assert_eq!(quad_model.adjacent_faces(0), Vec::<usize>::new());

    let empty = empty_model();
    empty.validate_topology().unwrap();
    assert_eq!(empty.euler_characteristic(), 0);
    assert_eq!(empty.connected_face_components(), 0);
    assert_eq!(empty.face_loop_counts(), Vec::<(usize, usize)>::new());
}

#[test]
fn mev_and_kev_roundtrip_every_tetrahedron_edge_at_multiple_parameters() {
    let original = tetrahedron();
    for edge in 0..original.edges.len() {
        for fraction in [0.1, 0.5, 0.9] {
            let point = [fraction, fraction * 0.5, fraction * 0.25];
            let split = original.make_edge_vertex(edge, point, (), ()).unwrap();
            assert_eq!(split.vertices.len(), 5);
            assert_eq!(split.edges.len(), 7);
            assert_eq!(split.faces.len(), 4);
            assert_eq!(split.euler_characteristic(), 2);
            assert_eq!(split.genus(), 0);
            assert!(split.boundary_edges().is_empty());
            assert_eq!(
                split
                    .loops
                    .iter()
                    .flat_map(|loop_| &loop_.coedges)
                    .filter(|coedge| coedge.edge == edge || coedge.edge == original.edges.len())
                    .count(),
                4
            );
            let restored = split
                .kill_edge_vertex(original.edges.len(), original.vertices.len(), ())
                .unwrap();
            assert_eq!(restored, original);
        }
    }
}

#[test]
fn repeated_edge_splits_keep_euler_characteristic_and_manifold_links() {
    let mut model = tetrahedron();
    let mut next_edge = 0;
    for _ in 0..6 {
        let edge = next_edge;
        let middle = [0.5, 0.25, 0.125];
        model = model.make_edge_vertex(edge, middle, (), ()).unwrap();
        assert_eq!(model.euler_characteristic(), 2);
        assert_eq!(model.genus(), 0);
        assert!(model.boundary_edges().is_empty());
        assert!(model.non_manifold_edges().is_empty());
        assert!(model.isolated_vertices().is_empty());
        next_edge += 2;
    }
    assert_eq!(model.vertices.len(), 10);
    assert_eq!(model.faces.len(), 4);
}

#[test]
fn mef_and_kef_roundtrip_and_composed_edits_preserve_chi() {
    let original = quad();
    let split = original.make_edge_face(0, 0, 2, (), ()).unwrap();
    assert_eq!(split.vertices.len(), 4);
    assert_eq!(split.edges.len(), 5);
    assert_eq!(split.faces.len(), 2);
    assert_eq!(split.euler_characteristic(), 1);
    assert_eq!(split.boundary_edges().len(), 4);
    assert_eq!(split.connected_face_components(), 1);
    let restored = split.kill_edge_face(original.edges.len()).unwrap();
    assert_eq!(restored, original);

    let tetra = tetrahedron();
    let split_vertex = tetra.make_edge_vertex(0, [0.5, 0., 0.], (), ()).unwrap();
    let split_face = split_vertex.make_edge_face(0, 0, 2, (), ()).unwrap();
    assert_eq!(split_face.euler_characteristic(), 2);
    assert_eq!(split_face.genus(), 0);
    assert!(split_face.boundary_edges().is_empty());
    let joined = split_face
        .kill_edge_face(split_face.edges.len() - 1)
        .unwrap();
    let restored = joined
        .kill_edge_vertex(tetra.edges.len(), tetra.vertices.len(), ())
        .unwrap();
    assert_eq!(restored, tetra);
}

#[test]
fn euler_operators_refuse_invalid_inputs_without_publishing_partial_edits() {
    let original = tetrahedron();
    let before = format!("{original:?}");
    let rejections: Vec<ErrorCase<'_>> = vec![
        (
            "unknown-edge",
            Box::new(|| original.make_edge_vertex(usize::MAX, [0.5, 0., 0.], (), ())),
        ),
        (
            "nan-vertex",
            Box::new(|| original.make_edge_vertex(0, [f64::NAN, 0., 0.], (), ())),
        ),
        (
            "infinite-vertex",
            Box::new(|| original.make_edge_vertex(0, [f64::INFINITY, 0., 0.], (), ())),
        ),
        (
            "kill-non-degree-two",
            Box::new(|| original.kill_edge_vertex(0, 0, ())),
        ),
        (
            "unknown-kill-edge",
            Box::new(|| original.kill_edge_vertex(usize::MAX, 0, ())),
        ),
        (
            "mev-on-quad-open",
            Box::new(|| quad().make_edge_face(usize::MAX, 0, 2, (), ())),
        ),
        (
            "kill-missing-face-edge",
            Box::new(|| quad().kill_edge_face(usize::MAX)),
        ),
    ];
    for (name, run) in rejections {
        assert!(run().is_err(), "{name} unexpectedly succeeded");
        assert_eq!(format!("{original:?}"), before, "{name} mutated source");
    }

    // A trimmed coedge cannot be split by an operator that has no pcurve
    // splitting evidence; the refusal must happen before any mutation.
    let mut trimmed = tetrahedron();
    let trim = CoedgeTrim {
        curve_parameter: [0., 1.],
        pcurve_parameter: [0., 1.],
        periodic_lift: [[0, 0], [0, 0]],
    };
    trimmed.loops[0].coedges[0] = trimmed.loops[0].coedges[0].clone().with_trim(trim).unwrap();
    trimmed.validate_topology().unwrap();
    let before_trimmed = format!("{trimmed:?}");
    assert!(
        trimmed
            .make_edge_vertex(0, [0.5, 0.5, 0.5], (), ())
            .is_err()
    );
    assert_eq!(format!("{trimmed:?}"), before_trimmed);
}

#[test]
fn revision_store_history_cap_undo_redo_and_stale_checkout_contracts() {
    let snapshot = TopologySnapshot::new(tetrahedron(), |point: &[f64; 3]| {
        if point.iter().all(|value| value.is_finite()) {
            Ok(())
        } else {
            Err(brep_topology::Error::new("TEST", "nonfinite vertex"))
        }
    })
    .unwrap();
    let mut store = TopologyStore::new(snapshot);
    assert_eq!(store.revision(), 0);
    assert_eq!(store.history_lengths(), (0, 0));

    for step in 0..40 {
        let tx = store
            .checkout()
            .prepare(|model| {
                model.tolerance_mm = 1e-7 + step as f64 * 1e-10;
                Ok(())
            })
            .unwrap();
        assert_eq!(store.commit(tx).unwrap(), step as u64 + 1);
    }
    assert_eq!(store.history_lengths(), (32, 0));
    for _ in 0..32 {
        assert!(store.undo().unwrap());
    }
    assert!(!store.undo().unwrap());
    assert_eq!(store.history_lengths(), (0, 32));
    for _ in 0..32 {
        assert!(store.redo().unwrap());
    }
    assert!(!store.redo().unwrap());
    assert_eq!(store.revision(), 104);

    let stale = store.checkout();
    let fresh_tx = store
        .checkout()
        .prepare(|model| {
            model.tolerance_mm = 2e-7;
            Ok(())
        })
        .unwrap();
    let revision = store.commit(fresh_tx).unwrap();
    let error = match store.commit(stale.prepare(|_| Ok(())).unwrap()) {
        Err(error) => error,
        Ok(_) => panic!("stale transaction must be refused"),
    };
    assert_eq!(error.code, "BREP_STALE_TRANSACTION");
    assert_eq!(store.revision(), revision);

    let foreign_store = TopologyStore::new(
        TopologySnapshot::new(tetrahedron(), |_point: &[f64; 3]| Ok(())).unwrap(),
    );
    let foreign_tx = foreign_store.checkout().prepare(_noop).unwrap();
    let error = match store.commit(foreign_tx) {
        Err(error) => error,
        Ok(_) => panic!("foreign transaction must be refused"),
    };
    assert_eq!(error.code, "BREP_FOREIGN_TRANSACTION");
    assert_eq!(store.revision(), revision);
    assert_eq!(foreign_store.history_lengths(), (0, 0));

    let error = store
        .checkout()
        .prepare(|model| {
            model.vertices[0].point[0] = f64::NAN;
            Ok(())
        })
        .err()
        .expect("invalid candidate must be refused");
    assert_eq!(store.revision(), revision);
    assert!(!error.message.is_empty());
}

fn _noop(_: &mut M) -> brep_topology::Result<()> {
    Ok(())
}

#[test]
fn history_restore_rejects_over_budget_or_mixed_admission_policy() {
    let base = tetrahedron();
    let policy_a = TopologySnapshot::new(base.clone(), |_point: &[f64; 3]| Ok(())).unwrap();
    let policy_b = TopologySnapshot::new(base, |_point: &[f64; 3]| Ok(())).unwrap();
    assert!(!policy_a.same_admission_policy(&policy_b));
    let too_many = vec![policy_a.clone(); 33];
    let error = TopologyStore::from_history(policy_a.clone(), too_many, vec![])
        .err()
        .expect("over-budget history must be refused");
    assert_eq!(error.code, "BREP_RESOURCE_LIMIT");
    let error = TopologyStore::from_history(policy_a.clone(), vec![policy_b], vec![])
        .err()
        .expect("mixed policy history must be refused");
    assert_eq!(error.code, "BREP_HISTORY_POLICY_MISMATCH");
    let restored =
        TopologyStore::from_history(policy_a.clone(), vec![policy_a.clone()], vec![]).unwrap();
    assert_eq!(restored.history_lengths(), (1, 0));
    assert!(restored.snapshot().model().validate_topology().is_ok());
}

#[test]
fn scoped_edit_admission_matches_full_admission_for_valid_and_invalid_edits() {
    let base = tetrahedron();
    let snapshot = TopologySnapshot::new(base.clone(), |_point: &[f64; 3]| Ok(())).unwrap();
    let candidates: [(&str, ScopedEdit); 4] = [
        ("tolerance", |model| {
            model.tolerance_mm = 2e-7;
            Ok(EditScope::none())
        }),
        ("vertex-move", |model| {
            model.vertices[0].point = [0.5, 0.5, 0.5];
            Ok(EditScope::none().vertex(0))
        }),
        ("missing-face", |model| {
            model.shells[0].faces.pop();
            Ok(EditScope::full())
        }),
        ("reversed-coedge", |model| {
            model.loops[0].coedges[0].reversed = !model.loops[0].coedges[0].reversed;
            Ok(EditScope::full())
        }),
    ];
    for (name, edit) in candidates {
        let scoped = snapshot.try_edit_scoped(edit);
        let mut candidate = base.clone();
        let scope = edit(&mut candidate).unwrap();
        let full = candidate.validate_topology();
        match (scoped, full) {
            (Ok(_), Ok(())) => {}
            (Err(scoped_error), Err(full_error)) => {
                assert_eq!(scoped_error.code, full_error.code, "{name}");
                assert_eq!(scoped_error.message, full_error.message, "{name}");
            }
            (scoped, full) => panic!(
                "{name}: scoped_ok={} full={full:?} scope={scope:?}",
                scoped.is_ok()
            ),
        }
    }
}

#[test]
fn topo_id_display_parse_and_legacy_migration_are_total_and_reject_malformed_inputs() {
    for kind in [
        TopoKind::Vertex,
        TopoKind::Edge,
        TopoKind::Loop,
        TopoKind::Face,
        TopoKind::Shell,
        TopoKind::Body,
        TopoKind::ControlPoint,
    ] {
        let id = TopoId::derive(kind, "op", "occurrence", "role", b"geometry");
        let text = id.to_string();
        assert_eq!(TopoId::parse(&text).unwrap(), id);
        assert_eq!(text.split(':').next(), Some(kind.prefix()));
        assert_eq!(TopoKind::from_prefix(kind.prefix()), Some(kind));
        assert_eq!(TopoKind::parse(kind.as_str()), Some(kind));
    }
    let first = TopoId::derive(TopoKind::Face, "op", "a", "role", b"g");
    let second = TopoId::derive(TopoKind::Face, "op", "b", "role", b"g");
    assert_ne!(first, second);
    assert_ne!(
        TopoId::derive(TopoKind::Edge, "op", "a", "role", b"g").kind(),
        TopoKind::Face
    );

    for malformed in [
        "",
        "f",
        "q:00000000000000000000000000000000",
        "f:0000000000000000000000000000000",
        "f:000000000000000000000000000000000",
        "f:0000000000000000000000000000000g",
        "f:ABCDEF00000000000000000000000000",
    ] {
        assert!(TopoId::parse(malformed).is_err(), "{malformed:?}");
    }
    let legacy = "f:0123456789abcdef";
    assert!(TopoId::parse(legacy).is_err());
    let migrated = TopoId::migrate_legacy(legacy).unwrap();
    assert_eq!(migrated.kind(), TopoKind::Face);
    assert_eq!(TopoId::parse(&migrated.to_string()).unwrap(), migrated);
    assert_eq!(migrated, TopoId::migrate_legacy(legacy).unwrap());
    assert!(TopoId::migrate_legacy("f:0123456789abcde").is_err());
    assert!(TopoId::migrate_legacy("x:0123456789abcdef").is_err());
}

#[test]
fn change_set_validation_accepts_every_kind_and_rejects_broken_relations() {
    let ids: Vec<TopoId> = (0..12)
        .map(|index| TopoId::derive(TopoKind::Face, "test", &index.to_string(), "face", b"g"))
        .collect();
    let mut nodes = BTreeMap::new();
    for id in &ids {
        nodes.insert(*id, TopoKind::Face);
    }
    let provenance = |operation: &str| ChangeProvenance {
        operation: operation.into(),
        operand: None,
        occurrence: operation.into(),
    };
    let change = |kind: ChangeKind, parents: Vec<TopoId>, children: Vec<TopoId>| TopologyChange {
        kind,
        topo_kind: TopoKind::Face,
        parents,
        children,
        provenance: provenance(kind.as_str()),
        role: "face".into(),
        anchor: None,
    };
    let valid = ChangeSet {
        nodes: nodes.clone(),
        changes: vec![
            change(ChangeKind::Generated, vec![], vec![ids[0]]),
            change(ChangeKind::Persisted, vec![ids[0]], vec![ids[0]]),
            change(ChangeKind::Modified, vec![ids[0]], vec![ids[1]]),
            change(ChangeKind::Split, vec![ids[1]], vec![ids[2], ids[3]]),
            change(ChangeKind::Merge, vec![ids[2], ids[3]], vec![ids[4]]),
            change(ChangeKind::Deleted, vec![ids[4]], vec![]),
        ],
    };
    valid.validate().unwrap();

    let invalid = [
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![change(ChangeKind::Modified, vec![ids[0]], vec![])],
        },
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![change(ChangeKind::Generated, vec![ids[0]], vec![ids[1]])],
        },
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![change(ChangeKind::Persisted, vec![ids[0]], vec![ids[1]])],
        },
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![change(
                ChangeKind::Split,
                vec![ids[0]],
                vec![ids[0], ids[0]],
            )],
        },
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![TopologyChange {
                provenance: ChangeProvenance {
                    operation: String::new(),
                    operand: None,
                    occurrence: "x".into(),
                },
                ..change(ChangeKind::Generated, vec![], vec![ids[0]])
            }],
        },
        ChangeSet {
            nodes: BTreeMap::new(),
            changes: vec![change(ChangeKind::Generated, vec![], vec![ids[0]])],
        },
        ChangeSet {
            nodes: nodes.clone(),
            changes: vec![change(ChangeKind::Generated, vec![], vec![ids[0], ids[1]])],
        },
    ];
    for (index, invalid) in invalid.iter().enumerate() {
        assert!(invalid.validate().is_err(), "invalid change set {index}");
    }
}

#[test]
#[cfg(feature = "codec")]
fn topology_wire_roundtrip_is_exact_and_rejects_structural_tampering() {
    for model in [tetrahedron(), quad(), empty_model()] {
        let encoded = value_codec::to_string(&model).unwrap();
        let restored: M = value_codec::from_str_strict(&encoded).unwrap();
        assert_eq!(restored, model);
        assert_eq!(value_codec::to_string(&restored).unwrap(), encoded);

        let mut tampered = value_codec::to_value(&model).unwrap();
        tampered
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), value_codec::json!(1));
        assert!(
            <M as value_codec::Deserialize>::from_value(tampered).is_err(),
            "unknown field was accepted"
        );

        let mut missing = value_codec::to_value(&model).unwrap();
        missing.as_object_mut().unwrap().remove("shells");
        assert!(
            <M as value_codec::Deserialize>::from_value(missing).is_err(),
            "missing field was accepted"
        );
    }

    // The versioned tolerance context and the legacy scalar must agree when
    // both are present.
    let mut conflicting = value_codec::to_value(tetrahedron()).unwrap();
    *conflicting.get_mut("toleranceMm").unwrap() = value_codec::json!(2e-6);
    assert!(
        <M as value_codec::Deserialize>::from_value(conflicting).is_err(),
        "conflicting tolerances were accepted"
    );

    // Removing the context leaves the legacy field readable, and the
    // canonical re-encoding restores the context.
    let mut legacy = value_codec::to_value(tetrahedron()).unwrap();
    legacy.as_object_mut().unwrap().remove("toleranceContext");
    let restored: M = value_codec::Deserialize::from_value(legacy).unwrap();
    assert_eq!(restored, tetrahedron());
    let canonical = value_codec::Serialize::to_value(&restored);
    assert!(canonical.get("toleranceMm").is_some());
    assert!(canonical.get("toleranceContext").is_some());
}

#[test]
#[cfg(feature = "codec")]
fn persistent_naming_wire_roundtrip_preserves_ids_and_change_sets() {
    for kind in [
        TopoKind::Vertex,
        TopoKind::Edge,
        TopoKind::Loop,
        TopoKind::Face,
        TopoKind::Shell,
        TopoKind::Body,
        TopoKind::ControlPoint,
    ] {
        let id = TopoId::derive(kind, "op", "occurrence", "role", b"signature");
        let encoded = value_codec::to_string(&id).unwrap();
        let restored: TopoId = value_codec::from_str_strict(&encoded).unwrap();
        assert_eq!(restored, id);
        assert_eq!(restored.kind(), kind);
        assert_eq!(value_codec::to_string(&restored).unwrap(), encoded);
    }

    let parent = TopoId::derive(TopoKind::Face, "op", "parent", "face", b"g");
    let child = TopoId::derive(TopoKind::Face, "op", "child", "face", b"g");
    let mut nodes = BTreeMap::new();
    nodes.insert(parent, TopoKind::Face);
    nodes.insert(child, TopoKind::Face);
    let change_set = ChangeSet {
        nodes,
        changes: vec![
            TopologyChange {
                kind: ChangeKind::Generated,
                topo_kind: TopoKind::Face,
                parents: vec![],
                children: vec![parent],
                provenance: ChangeProvenance {
                    operation: "generated".into(),
                    operand: None,
                    occurrence: "parent".into(),
                },
                role: "face".into(),
                anchor: None,
            },
            TopologyChange {
                kind: ChangeKind::Modified,
                topo_kind: TopoKind::Face,
                parents: vec![parent],
                children: vec![child],
                provenance: ChangeProvenance {
                    operation: "modified".into(),
                    operand: Some("boolean".into()),
                    occurrence: "child".into(),
                },
                role: "face".into(),
                anchor: Some("anchor".into()),
            },
        ],
    };
    change_set.validate().unwrap();
    let encoded = value_codec::to_string(&change_set).unwrap();
    let restored: ChangeSet = value_codec::from_str_strict(&encoded).unwrap();
    assert_eq!(restored, change_set);
    assert_eq!(value_codec::to_string(&restored).unwrap(), encoded);
    restored.validate().unwrap();
}

#[test]
fn resource_ceilings_are_refused_before_dereferencing_entities() {
    let mut too_many_vertices = empty_model();
    too_many_vertices.vertices = vec![Vertex { point: [0.; 3] }; MAX_MODEL_ENTITIES + 1];
    assert_eq!(
        too_many_vertices.validate_topology().unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );

    let mut too_many_faces = empty_model();
    too_many_faces.faces = (0..MAX_MODEL_FACES + 1)
        .map(|outer| Face {
            surface: (),
            outer,
            holes: vec![],
        })
        .collect();
    assert_eq!(
        too_many_faces.validate_topology().unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );

    let mut too_many_coedges = empty_model();
    too_many_coedges.loops = vec![Loop {
        coedges: vec![Coedge::new(usize::MAX, false, ()); MAX_COEDGES + 1],
    }];
    assert_eq!(
        too_many_coedges.validate_topology().unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );

    // Exactly at each ceiling is still processed (and then rejected for the
    // dangling references, not for the resource limit).
    let mut at_limit = empty_model();
    at_limit.vertices = vec![Vertex { point: [0.; 3] }; MAX_MODEL_ENTITIES];
    assert_ne!(
        at_limit.validate_topology().unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );
}

#[test]
fn coedge_trim_validation_and_codec_are_strict() {
    let valid = CoedgeTrim {
        curve_parameter: [0., 2.],
        pcurve_parameter: [-1., 3.],
        periodic_lift: [[0, 1], [-2, 0]],
    };
    valid.validate().unwrap();
    let coedge = Coedge::new(0, true, ()).with_trim(valid).unwrap();
    assert_eq!(coedge.trim(), Some(valid));
    assert_eq!(coedge.clone().with_trim(valid).unwrap().trim(), Some(valid));

    for invalid in [
        CoedgeTrim {
            curve_parameter: [f64::NAN, 1.],
            ..valid
        },
        CoedgeTrim {
            curve_parameter: [1., 1.],
            ..valid
        },
        CoedgeTrim {
            pcurve_parameter: [f64::INFINITY, 1.],
            ..valid
        },
        CoedgeTrim {
            pcurve_parameter: [2., 2.],
            ..valid
        },
    ] {
        assert!(invalid.validate().is_err(), "{invalid:?}");
        assert!(
            Coedge::new(0, false, ()).with_trim(invalid).is_err(),
            "{invalid:?}"
        );
    }

    #[cfg(feature = "codec")]
    {
        let encoded = value_codec::to_string(&coedge).unwrap();
        let restored: Coedge<()> = value_codec::from_str_strict(&encoded).unwrap();
        assert_eq!(restored, coedge);
        let mut value = value_codec::from_str::<value_codec::Value>(&encoded).unwrap();
        value["trim"]["curveParameter"] = value_codec::json!([1., 1.]);
        assert!(
            <Coedge<()> as value_codec::Deserialize>::from_value(value).is_err(),
            "empty trim interval was accepted"
        );
    }
}

#[test]
fn validation_refuses_duplicate_ownership_and_bad_vertices() {
    let base = tetrahedron();
    let cases: Vec<MutationCase> = vec![
        (
            "nan-vertex",
            Box::new(|m| m.vertices[0].point = [f64::NAN, 0., 0.]),
        ),
        (
            "infinite-vertex",
            Box::new(|m| m.vertices[0].point = [f64::INFINITY, 0., 0.]),
        ),
        (
            "huge-vertex",
            Box::new(|m| m.vertices[0].point = [1e6 + 1., 0., 0.]),
        ),
        ("dangling-loop", Box::new(|m| m.faces[0].outer = usize::MAX)),
        (
            "dangling-edge",
            Box::new(|m| m.loops[0].coedges[0].edge = usize::MAX),
        ),
        (
            "dangling-shell",
            Box::new(|m| m.bodies[0].outer_shell = usize::MAX),
        ),
        (
            "dangling-inner-shell",
            Box::new(|m| m.bodies[0].inner_shells.push(usize::MAX)),
        ),
        (
            "same-shell-inner",
            Box::new(|m| {
                let outer = m.bodies[0].outer_shell;
                m.bodies[0].inner_shells.push(outer);
            }),
        ),
        (
            "duplicate-face-use",
            Box::new(|m| {
                let duplicate = m.shells[0].faces[0].clone();
                m.shells[0].faces.push(duplicate);
            }),
        ),
        (
            "closed-shell-missing-face",
            Box::new(|m| {
                m.shells[0].faces.pop();
            }),
        ),
        ("negative-tolerance", Box::new(|m| m.tolerance_mm = -1.)),
        ("too-large-tolerance", Box::new(|m| m.tolerance_mm = 1e-1)),
        (
            "duplicate-coedge",
            Box::new(|m| {
                let duplicate = m.loops[0].coedges[0].clone();
                m.loops[0].coedges.push(duplicate);
            }),
        ),
    ];
    for (name, corrupt) in cases {
        let mut model = base.clone();
        corrupt(&mut model);
        let error = model.validate_topology().unwrap_err();
        assert_eq!(error.code, "BREP_INVALID_TOPOLOGY", "{name}: {error:?}");
        assert!(!error.message.is_empty(), "{name}");
        base.validate_topology().unwrap();
    }
}

#[test]
fn custom_vertex_admission_is_applied_before_incremental_scopes() {
    let base = tetrahedron();
    let snapshot = TopologySnapshot::new_with_model_validation(
        base.clone(),
        |point: &[f64; 3]| {
            if point[0] > -1. {
                Ok(())
            } else {
                Err(brep_topology::Error::new(
                    "TEST_VERTEX_REJECTED",
                    "vertex rejected by owner policy",
                ))
            }
        },
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        snapshot
            .try_edit_scoped(|model| {
                model.vertices[0].point = [-5., 0., 0.];
                Ok(EditScope::full())
            })
            .err()
            .expect("owner policy rejection")
            .code,
        "TEST_VERTEX_REJECTED"
    );
    assert_eq!(
        snapshot
            .try_edit_scoped(|model| {
                model.vertices[0].point = [5., 0., 0.];
                Ok(EditScope::full())
            })
            .unwrap()
            .model()
            .vertices[0]
            .point,
        [5., 0., 0.]
    );
}

#[test]
fn multi_component_and_isolated_entity_explorer_invariants() {
    let mut model = tetrahedron();
    // Append an independent tetrahedron with remapped indices.
    let offset = model.vertices.len();
    let second = tetrahedron();
    let vertex_offset = model.vertices.len();
    let edge_offset = model.edges.len();
    let loop_offset = model.loops.len();
    let face_offset = model.faces.len();
    model.vertices.extend(second.vertices.clone());
    for edge in &second.edges {
        let mut edge = edge.clone();
        edge.vertices = edge.vertices.map(|v| v + vertex_offset);
        model.edges.push(edge);
    }
    for loop_ in &second.loops {
        let mut loop_ = loop_.clone();
        for coedge in &mut loop_.coedges {
            coedge.edge += edge_offset;
        }
        model.loops.push(loop_);
    }
    for face in &second.faces {
        let mut face = face.clone();
        face.outer += loop_offset;
        face.holes = face.holes.iter().map(|h| h + loop_offset).collect();
        model.faces.push(face);
    }
    let mut second_shell = second.shells[0].clone();
    for face_use in &mut second_shell.faces {
        face_use.face += face_offset;
    }
    model.shells.push(second_shell);
    model.bodies.push(Body {
        outer_shell: 1,
        inner_shells: vec![],
    });
    model.validate_topology().unwrap();
    assert_eq!(model.connected_face_components(), 2);
    assert_eq!(model.euler_characteristic(), 4);
    assert_eq!(model.genus(), 0);
    assert!(model.boundary_edges().is_empty());
    assert!(model.non_manifold_edges().is_empty());
    assert!(model.isolated_vertices().is_empty());

    model.vertices.push(Vertex {
        point: [9., 9., 9.],
    });
    assert_eq!(model.isolated_vertices(), vec![offset * 2]);
    assert_eq!(model.connected_face_components(), 2);
}

#[test]
fn revision_store_history_edges_and_redo_reset_contracts() {
    let snapshot = TopologySnapshot::new(tetrahedron(), |_point: &[f64; 3]| Ok(())).unwrap();
    let mut store = TopologyStore::new(snapshot);
    let tx = store
        .checkout()
        .prepare(|model| {
            model.tolerance_mm = 2e-7;
            Ok(())
        })
        .unwrap();
    let first = store.commit(tx).unwrap();
    assert!(store.undo().unwrap());
    assert_eq!(store.history_lengths(), (0, 1));
    let tx = store
        .checkout()
        .prepare(|model| {
            model.tolerance_mm = 3e-7;
            Ok(())
        })
        .unwrap();
    let second = store.commit(tx).unwrap();
    assert_eq!(second, first + 2);
    assert_eq!(store.history_lengths(), (1, 0), "commit must clear redo");

    let cancelled = store
        .checkout()
        .prepare(|model| {
            model.tolerance_mm = 4e-7;
            Ok(())
        })
        .unwrap();
    let revision = store.revision();
    let history = store.history_lengths();
    let error = match store.commit_with_check(cancelled, |_| {
        Err(brep_topology::Error::new(
            "OPERATION_CANCELLED",
            "cancelled before publication",
        ))
    }) {
        Err(error) => error,
        Ok(_) => panic!("cancelled commit must fail"),
    };
    assert_eq!(error.code, "OPERATION_CANCELLED");
    assert_eq!(store.revision(), revision);
    assert_eq!(store.history_lengths(), history);

    // A no-op commit still advances the revision but stores a snapshot.
    let tx = store.checkout().prepare(|_| Ok(())).unwrap();
    let next = store.commit(tx).unwrap();
    assert_eq!(next, revision + 1);
    assert_eq!(store.history_lengths(), (2, 0));
}

#[test]
fn persistent_naming_kind_spelling_and_ordering_are_total() {
    let kinds = [
        TopoKind::Vertex,
        TopoKind::Edge,
        TopoKind::Loop,
        TopoKind::Face,
        TopoKind::Shell,
        TopoKind::Body,
        TopoKind::ControlPoint,
    ];
    for kind in kinds {
        assert_eq!(TopoKind::parse(kind.as_str()), Some(kind));
        assert_eq!(TopoKind::from_prefix(kind.prefix()), Some(kind));
        assert!(!kind.as_str().is_empty());
        assert!(!kind.prefix().is_empty());
    }
    assert_eq!(TopoKind::parse("unknown"), None);
    assert_eq!(TopoKind::from_prefix("x"), None);
    for (spelling, kind) in [
        ("persisted", ChangeKind::Persisted),
        ("generated", ChangeKind::Generated),
        ("modified", ChangeKind::Modified),
        ("split", ChangeKind::Split),
        ("merge", ChangeKind::Merge),
        ("deleted", ChangeKind::Deleted),
    ] {
        assert_eq!(ChangeKind::parse(spelling), Some(kind));
        assert_eq!(kind.as_str(), spelling);
    }
    assert_eq!(ChangeKind::parse("changed"), None);

    let a = TopoId::derive(TopoKind::Face, "op", "a", "face", b"g");
    let b = TopoId::derive(TopoKind::Face, "op", "b", "face", b"g");
    assert_ne!(a, b);
    assert_eq!(a, TopoId::derive(TopoKind::Face, "op", "a", "face", b"g"));
    assert_eq!(b, TopoId::derive(TopoKind::Face, "op", "b", "face", b"g"));
    let mut ids = std::collections::BTreeMap::new();
    ids.insert(b, TopoKind::Face);
    ids.insert(a, TopoKind::Face);
    assert_eq!(ids.len(), 2);
    assert!(ids.contains_key(&a) && ids.contains_key(&b));
}

#[test]
fn change_set_rejects_cycles_and_kind_mismatches() {
    let a = TopoId::derive(TopoKind::Face, "test", "a", "face", b"g");
    let b = TopoId::derive(TopoKind::Face, "test", "b", "face", b"g");
    let mut nodes = BTreeMap::new();
    nodes.insert(a, TopoKind::Face);
    nodes.insert(b, TopoKind::Face);
    let provenance = ChangeProvenance {
        operation: "op".into(),
        operand: None,
        occurrence: "occ".into(),
    };
    let cycle = ChangeSet {
        nodes: nodes.clone(),
        changes: vec![
            TopologyChange {
                kind: ChangeKind::Generated,
                topo_kind: TopoKind::Face,
                parents: vec![],
                children: vec![a],
                provenance: provenance.clone(),
                role: "face".into(),
                anchor: None,
            },
            TopologyChange {
                kind: ChangeKind::Modified,
                topo_kind: TopoKind::Face,
                parents: vec![a],
                children: vec![b],
                provenance: provenance.clone(),
                role: "face".into(),
                anchor: None,
            },
            TopologyChange {
                kind: ChangeKind::Modified,
                topo_kind: TopoKind::Face,
                parents: vec![b],
                children: vec![a],
                provenance: provenance.clone(),
                role: "face".into(),
                anchor: None,
            },
        ],
    };
    assert!(cycle.validate().is_err(), "cycle accepted");

    let mismatched = ChangeSet {
        nodes: {
            let mut nodes = nodes.clone();
            nodes.insert(a, TopoKind::Edge);
            nodes
        },
        changes: vec![TopologyChange {
            kind: ChangeKind::Generated,
            topo_kind: TopoKind::Face,
            parents: vec![],
            children: vec![a],
            provenance,
            role: "face".into(),
            anchor: None,
        }],
    };
    assert!(mismatched.validate().is_err(), "kind mismatch accepted");
}
