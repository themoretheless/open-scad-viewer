#[allow(dead_code)]
#[path = "../../nurbs-core/tests/support/ss_closed_fiber.rs"]
mod fixture;
#[path = "support/closed_solid_policy.rs"]
mod policy;
use brep_core::{closed_solid, mixed_root_model};
use nurbs_core::ss_intersection as ss;

#[test]
fn both_owned_ovals_cut_the_same_solid_face_with_one_shell() {
    let model = brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        &[],
        -1.,
        0.,
    )
    .unwrap();
    let solid = closed_solid::qualify(model, policy::policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let pair = fixture::two_ovals();
    let face = solid
        .model()
        .faces
        .iter()
        .position(|f| &f.surface == pair.first())
        .unwrap();
    let mut discovery = ss::ClosedSSBuildLimits::default();
    discovery.max_repairs = 32;
    let owner = ss::construct_qualified_closed_ss_branches(&pair, discovery).unwrap();
    let result = mixed_root_model::split_closed_branch_arrangement(
        &solid,
        face,
        &owner,
        0,
        Default::default(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(result.branches, [0, 1]);
    assert_eq!(result.parents, [None, None]);
    assert_eq!(result.region_faces[0], face);
    assert_eq!(result.region_faces.len(), 3);
    let topology = result.model.topology();
    assert_eq!(topology.faces[face].holes.len(), 2);
    assert_eq!(topology.faces.len(), solid.model().faces.len() + 2);
    assert_eq!(topology.shells[0].faces.len(), topology.faces.len());
    assert!(topology.boundary_edges().is_empty());
    assert_eq!(
        topology.euler_characteristic(),
        solid.model().euler_characteristic()
    );
}
