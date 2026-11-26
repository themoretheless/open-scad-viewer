use geometry_bridge::dispatch;
use value_codec::{Deserialize, json};
#[path = "../../brep-core/tests/support/mixed_boolean.rs"]
mod fixture;

#[test]
fn joint_face_network_keeps_boolean_material_and_boundary_flux() {
    let source = fixture::bent_degree_one_box();
    let target = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    for (operation, expected, bodies) in [
        ("intersection", "11/32", 1),
        ("difference", "21/32", 1),
        ("reverseDifference", "13/32", 1),
        ("union", "45/32", 1),
        ("xor", "17/16", 2),
    ] {
        let mut request = json!({"op":"brep_sew_section_boolean","source":source,"target":target,
            "operation":operation,"toleranceUv":1e-8});
        if operation == "intersection" {
            request["volumeToleranceMm3"] = json!(1e-10);
        }
        let result = dispatch(request).unwrap_or_else(|e| panic!("{operation}: {e}"));
        assert_eq!(result["signedBoundaryVolumeMm3"], expected);
        if operation == "intersection" {
            assert_eq!(result["boundaryVolume"], json!({"exactSignedMm3":expected,"toleranceMet":true}));
        } else {
            assert!(result.get("boundaryVolume").is_none());
        }
        let model = brep_core::Model::from_value(result["model"].clone()).unwrap();
        model.validate().unwrap();
        assert_eq!(model.bodies.len(), bodies);
        assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
    }
}
