//! Exercise the native offset rail on the selected model edges.
use brep_core::{Model, region_replacement::cubic_offset_rail};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(std::env::args().nth(1).ok_or("expected fillet request")?)?;
    let request: value_codec::Value = value_codec::from_str(&text)?;
    let model: Model = value_codec::from_value(request["model"].clone())?;
    model.validate()?;
    let radius: f64 = value_codec::from_value(request["radius"].clone())?;
    let edges: Vec<usize> = value_codec::from_value(request["edges"].clone())?;
    if let Some(path) = std::env::args().nth(5) {
        let result = brep_core::region_replacement::sew_planar_rim_candidate(
            &model, &edges, radius, 0.001, 8192,
        )?;
        let boundary = brep_core::region_replacement::audit_planar_rim_boundary(&result)?;
        println!(
            "verified_trim_faces={} verified_edge_uses={} trace_cells={}",
            boundary.faces, boundary.edge_uses, boundary.trace_cells
        );
        std::fs::write(path, value_codec::to_string(&result)?)?;
    }
    let trim = brep_core::region_replacement::prepare_planar_rim_trim(
        &model, &edges, radius, 0.001, 8192,
    )?;
    if let Some(output) = std::env::args().nth(4) {
        let walls=trim.walls.iter().map(|w|value_codec::json!({"edge":w.source_edge,"face":w.source_face,"wall":w.retained_wall,"capPcurves":w.cap_pcurves})).collect::<Vec<_>>();
        std::fs::write(
            output,
            value_codec::to_string(&value_codec::json!({"capFace":trim.cap_face,"walls":walls}))?,
        )?;
    }
    let mut ends = Vec::new();
    let mut sections = Vec::new();
    let mut strips = Vec::new();
    for edge in edges {
        let mut curve = model.edges.get(edge).ok_or("invalid edge")?.curve.clone();
        let z = curve.control_points[0][2];
        for p in &mut curve.control_points {
            if p.len() != 3 || p[2] != z {
                return Err("expected a horizontal source edge".into());
            }
            p.truncate(2);
        }
        let surfaces =
            brep_core::region_replacement::planar_rim_sections(&curve, z, radius, 0.001, 8192)?;
        let joined = brep_core::region_replacement::join_planar_rim_sections(&surfaces)?;
        strips.push(value_codec::json!({"edge":edge,"surfaces":joined}));
        sections.push(value_codec::json!({"edge":edge,"surfaces":surfaces}));
        let spans = cubic_offset_rail(&curve, radius, 0.001, 8192)?;
        for pair in spans.windows(2) {
            assert_eq!(
                pair[0].curve.control_points[3],
                pair[1].curve.control_points[0]
            );
        }
        ends.push((
            spans[0].curve.control_points[0].clone(),
            spans.last().unwrap().curve.control_points[3].clone(),
        ));
        println!(
            "edge={edge} spans={} position_upper_mm={}",
            spans.len(),
            spans
                .iter()
                .map(|s| s.position_error_upper_mm)
                .fold(0., f64::max)
        );
    }
    for i in 0..ends.len() {
        assert_eq!(ends[i].1, ends[(i + 1) % ends.len()].0);
    }
    if let Some(output) = std::env::args().nth(2) {
        std::fs::write(output, value_codec::to_string(&sections)?)?;
    }
    if let Some(output) = std::env::args().nth(3) {
        std::fs::write(output, value_codec::to_string(&strips)?)?;
    }
    Ok(())
}
