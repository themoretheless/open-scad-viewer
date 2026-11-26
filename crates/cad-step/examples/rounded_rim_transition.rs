//! Export the native rounded-rim candidate on a selected source edge.
use std::{env, fs};
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert_eq!(args.len(), 3, "source-model.json selected-edge output.step");
    let model = value_codec::from_str(&fs::read_to_string(&args[0]).unwrap()).unwrap();
    let rim = args[1].parse().expect("selected edge index");
    let rebuilt = brep_core::region_replacement::rounded_rim_g2_candidate(&model, rim).unwrap();
    let (step, _, _) = cad_step::export_step_v9(&rebuilt).unwrap();
    fs::write(&args[2], step).unwrap();
}
