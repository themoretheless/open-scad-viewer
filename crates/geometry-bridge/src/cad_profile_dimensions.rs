//! Dimensions of a retained profile: its nodes are the starts of its curves.
use super::{Result, Value, field, input, json};
use brep_core::profile_dimensions::{Dimension, Dimensioned};
use nurbs_core::curve::Curve;

fn dimension(spec: &Value) -> Result<Dimension> {
    let kind: String = field(spec, "kind")?;
    let a = field(spec, "a")?;
    Ok(match kind.as_str() {
        "radius" | "diameter" => Dimension::Radius { a },
        "length" => Dimension::Length {
            a,
            b: field(spec, "b")?,
        },
        "horizontal" => Dimension::Horizontal {
            a,
            b: field(spec, "b")?,
        },
        "vertical" => Dimension::Vertical {
            a,
            b: field(spec, "b")?,
        },
        "angle" => Dimension::Angle {
            a,
            b: field(spec, "b")?,
            c: field(spec, "c")?,
        },
        _ => return Err(input("Unknown dimension kind.")),
    })
}

/// Measures the dimensions, after moving the profile to the edited values.
pub fn dimensions(v: &Value) -> Result<Value> {
    let source: Vec<Vec<Curve>> = field(v, "loops")?;
    let specs: Vec<Value> = field(v, "dimensions")?;
    let whole = |i: usize| specs[i]["kind"].as_str() == Some("diameter");
    let wanted = specs.iter().map(dimension).collect::<Result<Vec<_>>>()?;
    let edits: Vec<Value> = match v.get("edits") {
        Some(_) => field(v, "edits")?,
        None => Vec::new(),
    };
    let profile = if edits.is_empty() {
        None
    } else {
        let mut values = Vec::with_capacity(edits.len());
        for edit in &edits {
            let (index, value): (usize, f64) = (field(edit, "index")?, field(edit, "value")?);
            if index >= specs.len() {
                return Err(input("Unknown dimension."));
            }
            values.push((index, if whole(index) { value / 2. } else { value }));
        }
        let moved = Dimensioned::new(&source)?.edit(&wanted, &values)?;
        let tolerance = field::<Option<f64>>(v, "toleranceMm")?.unwrap_or(1e-7);
        Some((
            super::brep_profile::profile(moved.clone(), tolerance)?,
            moved,
        ))
    };
    let loops = profile.as_ref().map_or(&source, |p| &p.1);
    let measured = Dimensioned::new(loops)?;
    let mut measurements = Vec::with_capacity(specs.len());
    for (i, dimension) in wanted.iter().enumerate() {
        let value = measured.value(*dimension)?;
        let Dimension::Radius { a } = *dimension else {
            let one = super::cad_dimensions::dimensions(json!({
                "points": measured.nodes(), "dimensions": [specs[i].clone()]
            }))?;
            measurements.push(one["measurements"][0].clone());
            continue;
        };
        let Some((centre, _, middle)) = measured.arc(a) else {
            return Err(input("The dimension has no arc."));
        };
        let opposite = [2. * centre[0] - middle[0], 2. * centre[1] - middle[1]];
        let (start, value) = if whole(i) {
            (opposite, 2. * value)
        } else {
            (centre, value)
        };
        let label: [f64; 2] = std::array::from_fn(|k| centre[k] + 0.6 * (middle[k] - centre[k]));
        measurements.push(json!({"value": value, "label": label, "lines": [[start, middle]]}));
    }
    let arcs: Vec<usize> = (0..measured.nodes().len())
        .filter(|i| measured.arc(*i).is_some())
        .collect();
    Ok(json!({
        "points": measured.nodes(),
        "arcs": arcs,
        "measurements": measurements,
        "profile": profile.map_or(Value::Null, |p| p.0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_keeps_its_shape_through_a_diameter() {
        let circle = super::super::brep_profile::dispatch(
            json!({"op": "brep_profile_author", "kind": "circle", "radius": 4}),
        );
        let Ok(circle) = circle else {
            panic!("{circle:?}")
        };
        let sketch = |loops: &Value, edits: Value| json!({"loops": loops.clone(), "dimensions": [{"kind": "diameter", "a": 1}], "edits": edits});
        let before = dimensions(&sketch(&circle["loops"], json!([]))).unwrap();
        assert!((before["measurements"][0]["value"].as_f64().unwrap() - 8.).abs() < 1e-12);
        assert!(before["profile"].is_null());
        let edits = json!([{"index": 0, "value": 11}]);
        let after = dimensions(&sketch(&circle["loops"], edits)).unwrap();
        assert!((after["measurements"][0]["value"].as_f64().unwrap() - 11.).abs() < 1e-9);
        let area = after["profile"]["areaMm2"].as_f64().unwrap();
        assert!((area - std::f64::consts::PI * 30.25).abs() < 1e-7);
        let unknown = json!([{"index": 1, "value": 11}]);
        assert!(dimensions(&sketch(&circle["loops"], unknown)).is_err());
    }
}
