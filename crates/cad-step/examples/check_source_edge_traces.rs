//! Validate an edge against every incident source face at the requested tolerance.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut model: brep_core::Model = value_codec::from_str(&std::fs::read_to_string(
        args.next().ok_or("expected model JSON")?,
    )?)?;
    let edge: usize = args.next().ok_or("expected edge index")?.parse()?;
    let tolerance: f64 = args.next().ok_or("expected tolerance in mm")?.parse()?;
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err("expected positive finite tolerance in mm".into());
    }
    if let Some(output) = args.next() {
        model.edges[edge].curve =
            brep_core::rounded_patch_network::shared_source_edge(&model, edge, tolerance, 8192)?;
        model.validate()?;
        let (step, _, _) = cad_step::export_step_v9(&model)?;
        cad_step::import_step_v9(&step)?;
        std::fs::write(output, step)?;
        return Ok(());
    }
    model.validate()?;
    let curve = &model.edges.get(edge).ok_or("edge out of range")?.curve;
    let mut count = 0;
    for (index, face) in model.faces.iter().enumerate() {
        for wire in std::iter::once(&face.outer).chain(&face.holes) {
            for (slot, co) in model.loops[*wire].coedges.iter().enumerate().filter(|(_, c)| c.edge == edge) {
                if co.trim().is_some() {
                    let (status, cells) = brep_core::boundary_agreement::verify_edge_use_at_tolerance(
                        &model, index, *wire, slot, tolerance, 4096,
                    )?;
                    println!("face {index}: {status:?} (authored intervals, {cells} cells)");
                    if status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                        return Err("trimmed source trace unproven".into());
                    }
                    count += 1;
                    continue;
                }
                if let Some(upper) = brep_core::self_intersection::projected_strip::rail_bounds::boundary_upper(
                    curve, &co.pcurve, &face.surface, co.reversed,
                ).filter(|upper| *upper <= tolerance) {
                    println!("face {index}: WithinTolerance (boundary upper {upper:e} mm)");
                    count += 1;
                    continue;
                }
                let report = nurbs_core::curve_surface_agreement::verify(
                    curve,
                    &co.pcurve,
                    &face.surface,
                    co.reversed,
                    tolerance,
                    4096,
                )?;
                println!("face {index}: {:?} ({} cells)", report.status, report.cells);
                if report.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                    return Err("source trace unproven".into());
                }
                count += 1;
            }
        }
    }
    if count == 1 && model.edges[edge].degenerate {
        println!("Verified single incident use of degenerate edge {edge}");
        return Ok(());
    }
    if count != 2 {
        return Err("expected two incident edge uses".into());
    }
    Ok(())
}
