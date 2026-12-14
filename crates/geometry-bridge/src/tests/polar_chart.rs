use super::*;
const SPHERE: &str = include_str!("../../../cad-step/tests/fixtures/sphere-ap203.step");

fn check_sphere(t: &Tessellation, m: &brep_core::Model) -> f64 {
    let mesh = &t.built.mesh;
    let r = &t.built.report;
    assert!(r.closed && r.signed_volume_mm3 > 0.);
    assert_eq!(r.degenerate_triangles, 0);
    assert_eq!(r.orientation_conflicts, 0);
    assert_eq!(r.non_manifold_edges, 0);
    assert!(
        t.topology_face_ids
            .as_ref()
            .unwrap()
            .iter()
            .all(|id| *id == m.1.faces[0].to_string())
    );
    assert_eq!(mesh.indices.len(), 3 * t.face_ids.len());
    // A connected triangular sphere satisfies V-E+F=2, 2E=3F.
    assert_eq!(mesh.indices.len() / 3, 2 * (mesh.positions.len() / 3 - 2));
    for vertex in &m.vertices {
        assert_eq!(
            mesh.positions
                .chunks_exact(3)
                .filter(|p| **p == vertex.point)
                .count(),
            1
        );
    }
    r.signed_volume_mm3
}

#[test]
fn opposite_poles_share_one_vertex_each_and_a_single_meridian_schedule() {
    let m = cad_step::import_step_geometry(SPHERE).unwrap().model;
    assert_eq!(m.vertices.len(), 2);
    let exact = 4. * std::f64::consts::PI * 125. / 3.;
    let mut previous = 0.;
    for segments in [1, 2, 4, 8, 16, 32] {
        let t = nurbs(&m, segments).unwrap();
        let volume = check_sphere(&t, &m);
        assert!(volume >= previous && volume < exact);
        previous = volume;
        assert_eq!(
            volume,
            check_sphere(&nurbs_structural(&m, segments).unwrap(), &m)
        );
    }
    assert!(previous > exact * 0.995);
    let (t, plan) = nurbs_bounded_edges(&m, 8, 0.02, 100000).unwrap();
    assert!(plan.cells > 0);
    check_sphere(&t, &m);
}
