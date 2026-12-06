use value_codec::json;
#[allow(dead_code)]
#[path = "../../nurbs-core/tests/support/ss_root_circle.rs"]
mod fixture;

fn main() {
    let stock = brep_core::extrude_polygon_with_holes(
        &[[0.,0.],[1.,0.],[1.,1.],[0.,1.]],
        &[vec![[0.4,0.1],[0.4,0.9],[0.6,0.9],[0.6,0.1]]], -1., 0.,
    ).unwrap();
    let face = stock.faces.iter().position(|f|
        f.surface.control_points.iter().flatten().all(|p| p[2] == 0.)
    ).unwrap();
    let contour = fixture::wire_on(stock.faces[face].surface.clone());
    let charts = contour.edges().iter().map(|e| {
        let curve = e.curve();
        use nurbs_core::ss_intersection::FiberAxis::*;
        let axis = match curve.free_axis() { FirstU => 0, FirstV => 1, SecondU => 2, SecondV => 3 };
        json!({"spans":[1usize,1,2,2],
            "axis":axis, "domain":curve.coordinate_domain(),
            "start":e.start().point().binary_parameter().unwrap()})
    }).collect::<Vec<_>>();
    let mut request = json!({"op":"brep_split_crossed_hole","model":stock,"face":face,
        "opposingSurface":contour.edges()[0].curve().source().second(),"charts":charts,
        "seedUv":[0.3,0.5],"volumeAxis":2,"volumeOrigin":-1.,"volumeError":0.02,"toleranceUv":1e-8});
    if std::env::args().any(|arg| arg == "--chain") {
        let other = brep_core::extrude_polygon_with_holes(
            &[[0.0625,0.25],[0.1875,0.25],[0.1875,0.375],[0.0625,0.375]], &[], -0.625, -0.5,
        ).unwrap();
        request["nextBoolean"] = json!({"operation":"difference", "model":other});
        request["measureShell"] = json!(0usize);
    }
    if std::env::args().any(|arg| arg == "--discover") {
        let mut automatic = request;
        automatic.as_object_mut().unwrap().remove("charts");
        automatic.as_object_mut().unwrap().remove("seedUv");
        let reply = geometry_bridge::dispatch(automatic).unwrap();
        println!("{}", value_codec::to_string(&reply).unwrap());
    } else {
        println!("{}", value_codec::to_string(&request).unwrap());
    }
}
