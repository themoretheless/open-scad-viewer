//! AP242 table indirection, grouped topology, shape context, and replica output.
use cad_step::step_interchange::{
    export_tessellated_replica as export, export_tessellated_replica_fragment as fragment,
    import_ap242_tessellated_lod0 as read,
};
const S: &str = include_str!("fixtures/tessellated-ap242.step");

#[test]
fn shared_coordinates_expand_only_used_points_with_local_normals() {
    let doc = read(S).unwrap();
    let [shell, fan, crease, solid] = doc.lod0_shells.as_slice() else {
        panic!()
    };
    assert_eq!(shell.source_kind, "shell");
    assert_eq!(shell.vertex_count(), 7);
    assert_eq!(shell.faces[0].triangles, [[0, 1, 2], [2, 1, 3]]);
    assert_eq!(
        shell.faces[0].positions,
        [[0., 0., 0.], [10., 0., 0.], [0., 10., 0.], [10., 10., 0.]]
    );
    assert_eq!(shell.faces[0].normals, [[0., 0., 1.]]);
    assert_eq!(
        shell.faces[1].positions,
        [[0., 0., 0.], [0., 0., 10.], [10., 0., 0.]]
    );
    assert_eq!(shell.faces[1].triangles, [[0, 2, 1]]);
    assert_eq!(fan.source_kind, "surface-set");
    assert_eq!(fan.faces[0].triangles, [[0, 1, 2], [0, 2, 3]]);
    let f = &crease.faces[0];
    assert_eq!(f.positions[0], f.positions[3]);
    assert_eq!(f.normals[0], [0., 0., 1.]);
    assert_eq!(f.normals[3], [0., -1., 0.]);
    assert_eq!(f.triangles, [[0, 1, 2], [3, 4, 5]]);
    assert_eq!(solid.source_kind, "solid");
    assert_eq!(solid.triangle_count(), 4);
    assert!(
        doc.lod0_shells
            .iter()
            .all(|s| s.declared_tolerance == Some(0.125))
    );
    assert!(
        doc.diagnostics
            .iter()
            .all(|d| format!("{:?}", d.code) == "DriftNotAssessed")
    );
}

#[test]
fn normalized_replica_is_byte_stable_in_millimetres() {
    for mut lod in read(S).unwrap().lod0_shells {
        lod.faces[0].name = "грань 'A' \\ top".into();
        let out = export(&lod).unwrap();
        assert!(out.contains("COORDINATES_LIST('',"));
        assert!(out.contains("TESSELLATED_SHAPE_REPRESENTATION("));
        assert!(!out.contains(".CENTI."));
        let again = read(&out).unwrap().lod0_shells.pop().unwrap();
        assert_eq!(again.source_kind, lod.source_kind);
        assert_eq!(again.faces.len(), lod.faces.len());
        assert_eq!(again.declared_tolerance, lod.declared_tolerance);
        for (a, b) in again.faces.iter().zip(&lod.faces) {
            assert_eq!(a.positions, b.positions);
            assert_eq!(a.normals, b.normals);
            assert_eq!(a.triangles, b.triangles);
            assert_eq!(a.name, b.name);
        }
        assert_eq!(export(&again).unwrap(), out);
    }
}

#[test]
fn links_resolve_by_face_ownership_and_cannot_be_silently_dropped() {
    let src=S.replace("$,(4,1,3,2)", "#22,(4,1,3,2)").replace("(#7),$","(#7),#24")
        .replace("ENDSEC;\nEND-ISO","#22=ADVANCED_FACE('',(),#25,.T.);\n#23=CLOSED_SHELL('',(#22));\n#24=MANIFOLD_SOLID_BREP('',#23);\n#25=PLANE('',#26);\n#26=AXIS2_PLACEMENT_3D('',#27,$,$);\n#27=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO");
    let doc = read(&src).unwrap();
    let s = &doc.lod0_shells[0];
    assert_eq!(s.exact_brep_entity_ids, [24]);
    assert_eq!(s.faces[0].geometric_link, Some(22));
    assert!(export(s).is_err());
    assert!(fragment(s, 20).is_err());
    assert!(
        fragment(s, 100)
            .unwrap()
            .contains(",#22,(),((1,2,3),(3,2,4))")
    );
    let solid = &doc.lod0_shells[3];
    assert_eq!(solid.linked_entity_id, Some(24));
    assert!(export(solid).is_err());
    let on_support = read(&src.replace("#22,(4,1,3,2)", "#25,(4,1,3,2)")).unwrap();
    let support = &on_support.lod0_shells[0];
    assert!(support.exact_brep_entity_ids.is_empty());
    assert!(export(support).is_err());
}

#[test]
fn rejects_inconsistent_tables_context_conflicts_and_invalid_replicas() {
    for (from, to) in [
        ("'pool',6", "'pool',5"),
        ("4,1,3,2", "4,1,3,7"),
        ("4,1,3,2", "4,1,3"),
        ("'band',#1,4", "'band',#1,3"),
        ("((1,2,3,4))", "((1,2,3,5))"),
        ("(4,1,3,2)", "()"),
        ("((1,2,3,4))", "()"),
        ("((1,2,3,4))", "((1,2))"),
        ("(4,1,3,2)", "(4,1,3,1)"),
        ("(0.,0.,1.)),$", "(0.,0.,0.)),$"),
        ("(0.,0.,1.)),$", "(0.,0.,1.),(0.,0.,1.)),$"),
        ("(#2,#3),$", "(#2,#3),#5"),
        ("(#2,#3)", "(#2,#2)"),
        ("(#7),$", "(#7),#99"),
        (
            "#14=APPLICATION",
            "#22=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#10))REPRESENTATION_CONTEXT('','3D'));\n#23=TESSELLATED_SHAPE_REPRESENTATION('',(#4),#22);\n#14=APPLICATION",
        ),
    ] {
        assert!(S.contains(from), "{from}");
        assert!(read(&S.replacen(from, to, 1)).is_err(), "{from} to {to}");
    }
    let mut s = read(S).unwrap().lod0_shells.pop().unwrap();
    assert!(fragment(&s, usize::MAX).is_err());
    s.faces[0].triangles[0][1] = u32::MAX;
    assert!(export(&s).is_err());
}
