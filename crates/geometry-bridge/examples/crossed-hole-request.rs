use value_codec::json;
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
        json!({"spans":[1usize,1,2,2],
            "axis":curve.free_axis().index(), "domain":curve.coordinate_domain(),
            "start":e.start().point().binary_parameter().unwrap()})
    }).collect::<Vec<_>>();
    let request = json!({"op":"brep_split_crossed_hole","model":stock,"face":face,
        "opposingSurface":contour.edges()[0].curve().source().second(),"charts":charts,
        "seedUv":[0.3,0.5],"volumeAxis":2,"volumeOrigin":-1.,"volumeError":0.02,"toleranceUv":1e-8});
    println!("{}",value_codec::to_string(&request).unwrap());
}
