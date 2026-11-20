//! Export a saved native B-rep for inspection in an independent STEP reader.
use std::{env, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [input, output]: [PathBuf; 2] = env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Expected an input model JSON and a new output STEP path")?;
    let model: brep_core::Model = value_codec::from_str(&fs::read_to_string(input)?)?;
    model.validate()?;
    let step = if model.edges.iter().any(|edge| edge.degenerate) {
        cad_step::export_step_v9(&model)?.0
    } else {
        cad_step::export_step_v5(&model)?.0
    };
    fs::File::create_new(output)?.write_all(step.as_bytes())?;
    Ok(())
}
