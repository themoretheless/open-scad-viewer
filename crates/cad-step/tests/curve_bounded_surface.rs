//! ISO 10303-42 curve-bounded surface domains independent of EDGE_CURVE ids.
use cad_step::{export_step_v9, export_step_v10, import_step_v8, import_step_v9, import_step_v10};
const S: &str = include_str!("fixtures/bounded-surface-ap242.step");
fn change(a: &str, b: &str) -> String {
    assert!(S.contains(a), "{a}");
    S.replace(a, b)
}
fn sheet(text: &str) -> brep_core::Model {
    let (m, c, _) = import_step_v9(text).unwrap();
    assert!(c.complete);
    assert!(m.bodies.is_empty());
    assert_eq!(m.shells.len(), 1);
    assert!(!m.shells[0].closed);
    assert_eq!(m.faces.len(), 1);
    assert_eq!(m.faces[0].holes.len(), 1);
    assert_eq!(m.loops.len(), 2);
    m.validate_continuous(100000).unwrap();
    m
}
#[test]
fn standalone_implicit_saddle_uses_world_and_parameter_curves() {
    let m = sheet(S);
    assert_eq!(m.edges.len(), 8);
    let opening = &m.loops[m.faces[0].holes[0]];
    assert_eq!(opening.coedges.len(), 4);
    let uv = &opening.coedges[1].pcurve;
    assert_eq!(uv.evaluate(uv.domain()[0]).unwrap().point, [0.25, 0.75]);
    for vertex in &m.vertices {
        let [x, y, z] = vertex.point;
        assert!((z - x * y / 12.).abs() < 1e-10)
    }
    let (copy, _, report) = import_step_v9(&export_step_v9(&m).unwrap().0).unwrap();
    assert!(report.identity.preserved);
    assert_eq!(m.1, copy.1);
    let (b, _, doc) = import_step_v10(S).unwrap();
    assert_eq!(m.1, b.1);
    assert_eq!(export_step_v10(&doc).unwrap(), S);
    assert!(import_step_v8(S).is_err());
}
#[test]
fn refuses_partial_sets_and_inconsistent_dual_geometry() {
    for (a, b) in [
        ("(#32));", "(#32,#5));"),
        ("#31),.T.", "#31),.F."),
        ("BOUNDARY_CURVE('opening'", "OUTER_BOUNDARY_CURVE('opening'"),
        ("#31),.T.", "#31,#31),.T."),
        ("#5,#16", "#4,#16"),
        (".F.,#20", ".T.,#20"),
        ("#30),.F.", "#30),.T."),
        (
            "#30=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.",
            "#30=COMPOSITE_CURVE_SEGMENT(.DISCONTINUOUS.",
        ),
        ("(0.75,0.75)", "(0.75,1.25)"),
        ("(1.,2.25,0.1875)", "(1.,2.25,1.1875)"),
        (
            "#25=POLYLINE('',(#23,#24));",
            "#50=CARTESIAN_POINT('',(1.,1.5,0.2));\n#25=POLYLINE('',(#23,#50,#24));",
        ),
    ] {
        let t = change(a, b);
        assert!(import_step_v9(&t).is_err(), "accepted {t}");
        assert!(import_step_v10(&t).is_err(), "accepted {t}");
    }
}

fn append(text: &str, block: &str) -> String {
    text.replace("ENDSEC;\nEND-ISO", &format!("{block}\nENDSEC;\nEND-ISO"))
}
fn explicit() -> String {
    let t = change("(#31),.T.", "(#31,#60),.F.");
    append(&t,"#51=CARTESIAN_POINT('',(0.,0.));
#52=CARTESIAN_POINT('',(1.,0.));
#53=CARTESIAN_POINT('',(1.,1.));
#54=CARTESIAN_POINT('',(0.,1.));
#55=POLYLINE('',(#52,#53,#54,#51,#52));
#56=DEFINITIONAL_REPRESENTATION('',(#55),#14);
#57=(BOUNDED_CURVE()BOUNDED_PCURVE()CURVE()GEOMETRIC_REPRESENTATION_ITEM()PCURVE(#5,#56)REPRESENTATION_ITEM(''));
#58=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#57);
#60=OUTER_BOUNDARY_CURVE('outer',(#58),.F.);")
}
#[test]
fn explicit_outer_after_a_hole_can_be_a_single_polyline_on_the_original_support() {
    let t = explicit();
    let m = sheet(&t);
    let outer = &m.loops[m.faces[0].outer];
    let p = &outer.coedges[0].pcurve;
    assert_eq!(p.evaluate(p.domain()[0]).unwrap().point, [1., 0.]);
    let implicit_role = sheet(&t.replace("OUTER_BOUNDARY_CURVE", "BOUNDARY_CURVE"));
    assert_eq!(m.1, implicit_role.1);
    assert!(import_step_v9(&t.replace("#52,#53,#54,#51,#52", "#52,#51,#54,#53,#52")).is_err());
    assert!(import_step_v9(&t.replace("#52,#53,#54,#51,#52", "#52,#54,#53,#51,#52")).is_err());
    let swapped = t
        .replace("OUTER_BOUNDARY_CURVE('outer'", "BOUNDARY_CURVE('outer'")
        .replace("BOUNDARY_CURVE('opening'", "OUTER_BOUNDARY_CURVE('opening'");
    assert!(import_step_v9(&swapped).is_err());
}

#[test]
fn reversed_nested_parent_reverses_segment_order_and_each_local_sense() {
    let t = change("#27,#28,#29,#30", "#52,#29,#30")
        .replace(".F.,#20", ".T.,#20")
        .replace(".T.,#26", ".F.,#26");
    let t = append(
        &t,
        "#51=COMPOSITE_CURVE_ON_SURFACE('',(#28,#27),.F.);
#52=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.F.,#51);",
    );
    assert_eq!(sheet(&t).1, sheet(S).1);
    assert!(import_step_v9(&t.replace("(#28,#27)", "(#52,#27)")).is_err());
}

#[test]
fn independently_authored_advanced_face_agrees_after_a_cyclic_shift() {
    let model = sheet(S);
    let (text, _, _) = export_step_v9(&model).unwrap();
    let line = text
        .lines()
        .find(|l| l.contains("=ADVANCED_FACE("))
        .unwrap();
    let sid = line.rsplit(',').nth(1).unwrap();
    let header = line.replace(&format!(",{sid},"), ",#930,");
    let t = text
        .replace(line, &header)
        .replace("OSCAD_TOPO/4|", "external|");
    let other = format!(
        "#900=(GEOMETRIC_REPRESENTATION_CONTEXT(2)REPRESENTATION_CONTEXT('','2D'));
#901=CARTESIAN_POINT('',(0.,0.));
#902=CARTESIAN_POINT('',(1.,0.));
#903=CARTESIAN_POINT('',(1.,1.));
#904=CARTESIAN_POINT('',(0.,1.));
#905=CARTESIAN_POINT('',(0.25,0.25));
#906=CARTESIAN_POINT('',(0.25,0.75));
#907=CARTESIAN_POINT('',(0.75,0.75));
#908=CARTESIAN_POINT('',(0.75,0.25));
#909=POLYLINE('',(#903,#904,#901,#902,#903));
#910=POLYLINE('',(#908,#905,#906,#907,#908));
#911=DEFINITIONAL_REPRESENTATION('',(#909),#900);
#912=DEFINITIONAL_REPRESENTATION('',(#910),#900);
#913=BOUNDED_PCURVE('',{sid},#911);
#914=BOUNDED_PCURVE('',{sid},#912);
#915=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#913);
#916=COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,.T.,#914);
#917=OUTER_BOUNDARY_CURVE('',(#915),.F.);
#918=BOUNDARY_CURVE('',(#916),.F.);
#930=CURVE_BOUNDED_SURFACE('',{sid},(#918,#917),.F.);"
    );
    let t = append(&t, &other);
    let m = sheet(&t);
    assert_eq!(m.edges.len(), 8);
    let altered = t.replace("(0.75,0.25)", "(0.625,0.25)");
    assert!(
        import_step_v9(&altered)
            .unwrap_err()
            .message
            .contains("hole and face loop disagree")
    );
}
