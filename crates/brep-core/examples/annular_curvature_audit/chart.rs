use brep_core::Model;
use brep_core::region_replacement::six_arm_chart::{self, RoofSeamCheck};
type Error = Box<dyn std::error::Error>;

fn report(rows: Vec<RoofSeamCheck>) -> Result<(), Error> {
    for r in &rows {
        println!(
            "edge={} pass={} position={:e} normal={:e} tensor={:e}",
            r.edge,
            r.passed(),
            r.position_mm,
            r.normal,
            r.curvature_per_mm
        );
        if !r.passed() {
            eprintln!("unqualified_edge_id={}", r.edge_id);
        }
    }
    let accepted = rows.iter().filter(|r| r.passed()).count();
    println!("checked={} accepted={accepted}", rows.len());
    if accepted != rows.len() {
        return Err("Incomplete continuous roof seam qualification".into());
    }
    Ok(())
}
pub fn run_from_body(model: &Model) -> Result<(), Error> {
    report(six_arm_chart::inspect_six_arm_seams(model)?)
}
pub fn run(model: &Model, reference: &Model, rotation: [[f64; 4]; 4]) -> Result<(), Error> {
    report(six_arm_chart::inspect_with_reference(
        model, reference, rotation,
    )?)
}
