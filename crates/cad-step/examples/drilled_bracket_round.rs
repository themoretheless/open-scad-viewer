//! Run the longitudinal fillet on the independently measurable drilled bracket STEP.
fn main() {
    let mut paths = std::env::args().skip(1);
    let input = std::fs::read_to_string(paths.next().expect("input STEP")).unwrap();
    let model = cad_step::import_step_v10(&input).unwrap().0;
    let edge = model.edges.iter().position(|e| {
        e.vertices.iter().all(|&v| {
            let [x,y,_] = model.vertices[v].point;
            (x-6.).abs()<1e-8 && y.abs()<1e-8
        })
    }).expect("longitudinal outer corner");
    let result = brep_core::exact_simple_prism_fillet(&model, &[edge], 1.).unwrap();
    let text = cad_step::export_step_v9(&result.model).unwrap().0;
    std::fs::write(paths.next().expect("output STEP"), text).unwrap();
}
