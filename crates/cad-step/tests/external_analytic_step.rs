//! AP242 exported with the independent OCCT 8 STEP writer. 20 x 10 x 3 box,
//! through bores at (4,5) and (16,5), radii 1 and 2. The driver in
//! scripts/cad_kernel_direct.py constructs this case without this fixture.
use brep_core::{
    Model,
    analysis::mass_properties,
    retained_uv_boolean::{join_faces_at_edge, split_face_at_vertices},
};
use cad_step::{export_step_v9, import_step_v9};
const FILE: &str = include_str!("fixtures/two-bores-ap242.step");

fn check(m: &Model, faces: usize) {
    m.validate_continuous(1_000_000).unwrap();
    assert_eq!(m.faces.len(), faces);
    assert_eq!(m.bodies.len(), 1);
    assert!(m.shells.iter().all(|s| s.closed));
    assert!(m.persistent_naming_complete());
    let props = mass_properties(m, 1e-6, 1_000_000).unwrap();
    assert!((props.signed_volume_mm3 - (600. - 15. * std::f64::consts::PI)).abs() < 1e-7);
    assert!((props.surface_area_mm2 - (580. + 8. * std::f64::consts::PI)).abs() < 1e-7);
    assert_eq!(m.faces.iter().map(|f| f.holes.len()).sum::<usize>(), 4);
}
#[test]
fn occt_part_survives_split_and_merge_and_step_history() {
    let (m, _, _) = import_step_v9(FILE).unwrap();
    check(&m, 8);
    assert!(
        m.faces
            .iter()
            .flat_map(|f| f.surface.control_points.iter().flatten().flatten())
            .all(|x| x.abs() <= 25.)
    );
    let (index, f) = m
        .faces
        .iter()
        .enumerate()
        .find(|(_, f)| f.holes.len() == 2)
        .unwrap();
    let start = |i: usize| {
        let c = &m.loops[f.outer].coedges[i];
        m.edges[c.edge].vertices[usize::from(c.reversed)]
    };
    let split = split_face_at_vertices(&m, index, [start(0), start(2)]).unwrap();
    check(&split, 9);
    assert_eq!(split.faces[index].holes.len(), 1);
    assert_eq!(split.faces.last().unwrap().holes.len(), 1);
    let text = export_step_v9(&split).unwrap().0;
    assert!(text.contains("PARAMETRIC_REPRESENTATION_CONTEXT()"));
    let (copy, _, report) = import_step_v9(&text).unwrap();
    assert!(report.identity.preserved);
    check(&copy, 9);
    // STEP enumerates by shell traversal. The appended face follows its
    // sibling and the shared edge is emitted during that face's first use.
    let sorted = |ids: &[brep_core::TopoId]| {
        let mut s = ids.to_vec();
        s.sort();
        s
    };
    assert_eq!(sorted(&copy.1.faces), sorted(&split.1.faces));
    assert_eq!(sorted(&copy.1.edges), sorted(&split.1.edges));
    assert_eq!(copy.1.change_set, split.1.change_set);
    let edge = copy
        .1
        .edges
        .iter()
        .position(|id| *id == split.1.edges[m.edges.len()])
        .unwrap();
    let joined = join_faces_at_edge(&copy, edge).unwrap();
    check(&joined, 8);
    check(
        &import_step_v9(&export_step_v9(&joined).unwrap().0)
            .unwrap()
            .0,
        8,
    );
}

#[test]
fn reorder_unmarked_face_bounds_and_seam_pcurves_without_changing_ownership() {
    let input = FILE
        .replace("(#214,#262,#293)", "(#262,#293,#214)")
        .replace("(#374,#400,#426)", "(#426,#374,#400)")
        .replace("(#470,#477)", "(#477,#470)")
        .replace("#40 = VECTOR('',#41,1.)", "#40 = VECTOR('',#41,0.25)")
        .replace(
            "#39 = CARTESIAN_POINT('',(0.,0.))",
            "#39 = CARTESIAN_POINT('',(-20.,0.))",
        );
    assert_ne!(input, FILE);
    let (m, _, _) = import_step_v9(&input).unwrap();
    check(&m, 8);
}
#[test]
fn independent_pcurves_are_not_discarded_or_repaired_during_bounding() {
    for (from, to) in [
        (
            "#41 = DIRECTION('',(1.,0.))",
            "#41 = DIRECTION('',(-1.,0.))",
        ),
        (
            "#39 = CARTESIAN_POINT('',(0.,0.))",
            "#39 = CARTESIAN_POINT('',(0.,0.01))",
        ),
        ("#276 = CIRCLE('',#277,1.)", "#276 = CIRCLE('',#277,1.3)"),
        ("(#470,#477)", "(#477,#477)"),
        (
            "#473 = CARTESIAN_POINT('',(6.28318530718,-0.))",
            "#473 = CARTESIAN_POINT('',(6.28,-0.))",
        ),
        ("(#214,#262,#293)", "(#262,#293)"),
        (
            "#214 = FACE_BOUND('',#215,.T.)",
            "#214 = FACE_BOUND('',#215,.F.)",
        ),
    ] {
        let text = FILE.replacen(from, to, 1);
        assert_ne!(text, FILE);
        assert!(import_step_v9(&text).is_err(), "accepted {to}");
    }
}
