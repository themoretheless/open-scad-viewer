//! Export selected planar stops from a reloaded model with the Rust STEP writer.
use std::{collections::BTreeMap, env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [input, angles, output]: [String; 3] =
        env::args()
            .skip(1)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "Expected model, stop-angle JSON and output STEP")?;
    let model: brep_core::Model = value_codec::from_str(&fs::read_to_string(input)?)?;
    let angles: BTreeMap<String, f64> = value_codec::from_str(&fs::read_to_string(angles)?)?;
    let stops = angles
        .into_iter()
        .map(|(key, a)| {
            model
                .1
                .faces
                .iter()
                .find(|id| id.to_string() == key)
                .copied()
                .map(|id| (id, a))
                .ok_or("Unknown face")
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let text = cad_step::export_planar_stop_step(&model, &stops)?;
    use std::io::Write;
    fs::File::create_new(output)?.write_all(text.as_bytes())?;
    Ok(())
}
