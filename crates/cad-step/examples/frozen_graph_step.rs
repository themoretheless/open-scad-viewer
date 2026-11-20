//! Exercise the existing AP242 writer on a requalified frozen graph body.
use brep_core::exact_graph_strip::transport::FrozenGraphVolume;
use nurbs_core::original_graph_transition::Budget;
use std::{env, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = env::args_os().skip(1).collect::<Vec<_>>();
    let [input, output] = paths.as_slice() else {
        return Err("Provide frozen graph JSON and STEP output paths".into());
    };
    let artifact = value_codec::from_str(&fs::read_to_string(input)?)?;
    let mut budget = Budget::new(10_000_000)?;
    let frozen = FrozenGraphVolume::restore(&artifact, 4 << 20, 10_000, &mut budget)?;
    let candidate = frozen.body().step_candidate(&mut budget)?;
    eprintln!(
        "candidate faces={} edges={} bodies={}",
        candidate.faces.len(),
        candidate.edges.len(),
        candidate.bodies.len(),
    );
    let (text, _, _) = cad_step::export_step_v9(&candidate)?;
    let (reloaded, _, _) = cad_step::import_step_v9(&text)?;
    if (
        candidate.faces.len(),
        candidate.edges.len(),
        candidate.bodies.len(),
    ) != (
        reloaded.faces.len(),
        reloaded.edges.len(),
        reloaded.bodies.len(),
    ) {
        return Err("STEP round trip changed the candidate topology counts".into());
    }
    fs::write(output, text)?;
    Ok(())
}
