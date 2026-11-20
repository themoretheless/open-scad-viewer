//! Check the two contact rails of the cubic bracket transition on its imported supports.
#[path = "curved_bracket_transition/sewing.rs"]
mod sewing;
fn main() {
    let (model, edge_id) = match (std::env::args_os().nth(3), std::env::args().nth(4)) {
        (Some(file), Some(index)) => {
            let data = std::fs::read_to_string(file).unwrap();
            let model: brep_core::Model = value_codec::from_str(&data).unwrap();
            (model, index.parse::<usize>().expect("selected edge index"))
        }
        (None, None) => {
            let source = include_str!("../tests/fixtures/curved-bracket-ap242.step");
            let model = cad_step::import_step_v10(source).unwrap().0;
            let index = model
                .edges
                .iter()
                .position(|e| {
                    e.curve.degree == 3 && e.curve.control_points.iter().all(|p| p[2] == 26.)
                })
                .expect("fixture rim");
            (model, index)
        }
        _ => panic!("Pass both the model JSON and selected edge index"),
    };
    let (frame, strip) =
        brep_core::region_replacement::open_rim_g2_strip(&model, edge_id, 1.).unwrap();
    if let Some(path) = std::env::args_os().nth(1) {
        std::fs::write(path, value_codec::to_string(&strip).unwrap()).unwrap();
    }
    let body = sewing::sew(&model, edge_id, &strip, &frame);
    if let Some(path) = std::env::args_os().nth(2) {
        let (step, _, _) = cad_step::export_step_v9(&body).unwrap();
        std::fs::write(path, step).unwrap();
    }
}
