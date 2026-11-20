//! Run the open-slab proof on the literal saved body and challenge its monotonicity.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::env::args().nth(1).ok_or("Expected saved body JSON")?;
    let model: brep_core::Model = value_codec::from_str(&std::fs::read_to_string(file)?)?;
    for side in [0, 1] {
        let check = brep_core::self_intersection::projected_strip::open_slab;
        let edge = check(&model, side, 7).ok_or("Incomplete strip proof")?;
        let (vertex, gap) =
            brep_core::self_intersection::projected_strip::right_endpoint_gap(&model, side, 7)
                .ok_or("Incomplete endpoint check")?;
        println!("support={side} right_vertex={vertex} signed_height_gap_mm={gap}");
        let mut folded = model.clone();
        let row = &mut folded.faces[7].surface.control_points[1];
        row[2][1] = row[0][1] - 1.;
        assert!(check(&folded, side, 7).is_none());
        println!(
            "support={side} strip=7 rail={edge} open_interiors_disjoint=true fold_refused=true"
        );
    }
    Ok(())
}
