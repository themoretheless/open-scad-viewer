use super::*;
use brep_core::{
    Model,
    operations::{ProfileMaterial as Material, TransverseProfileSolid},
};
use std::{cell::RefCell, rc::Rc};
use value_codec::Serialize;

struct VerifiedPair {
    sources: [Model; 2],
    solid: Rc<TransverseProfileSolid>,
}
thread_local! {
    static LAST_PAIR: RefCell<Option<VerifiedPair>> = const { RefCell::new(None) };
}

// A chain in one WASM instance can reuse the expensive certified intersection.
// Retained topology is still replayed for each incoming operand.
fn arrangement(sources: &[Model; 2], tolerance: f64) -> Result<Option<Rc<TransverseProfileSolid>>> {
    LAST_PAIR.with(|entry| {
        if let Some(pair) = entry.borrow().as_ref() {
            let bounds = pair.solid.volume_bounds();
            if &pair.sources == sources && (bounds[1] - bounds[0]).next_up() <= tolerance {
                return Ok(Some(Rc::clone(&pair.solid)));
            }
        }
        let Some(body) = brep_core::operations::intersect_capped_transverse_profiles(
            &sources[0],
            &sources[1],
            tolerance,
        )?
        else {
            return Ok(None);
        };
        let solid = Rc::new(body);
        *entry.borrow_mut() = Some(VerifiedPair {
            sources: sources.clone(),
            solid: Rc::clone(&solid),
        });
        Ok(Some(solid))
    })
}

pub(super) fn retained(v: &Value) -> bool {
    matches!(
        v["representation"].as_str(),
        Some("implicitProfileBoundary" | "transverseMaterialBoundary")
    )
}
fn source_pair(v: &Value) -> Result<[Model; 2]> {
    Ok([field(v, "verticalSource")?, field(v, "transverseSource")?])
}
// JSON and binary clients may encode an integral coordinate as an integer.
fn same_topology(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_topology(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && b.iter()
                    .all(|(k, y)| a.get(k).is_some_and(|x| same_topology(x, y)))
        }
        (Value::Number(_), Value::Number(_)) => actual.as_f64() == expected.as_f64(),
        _ => actual == expected,
    }
}
fn selection(v: &Value, sources: &[Model; 2], body: &TransverseProfileSolid) -> Result<Material> {
    if !retained(v) {
        let source: Model =
            value_codec::from_value(v.clone()).map_err(|error| input(error.to_string()))?;
        if source == sources[0] {
            return Ok(Material::VERTICAL);
        }
        if source == sources[1] {
            return Ok(Material::TRANSVERSE);
        }
        return Err(input(
            "Operand is outside the retained transverse profile arrangement",
        ));
    }
    if source_pair(v)? != *sources {
        return Err(input("Retained boundaries have different source operands"));
    }
    let (material, expected) = if v["representation"].as_str() == Some("implicitProfileBoundary") {
        (Material::COMMON, body.topology().to_value())
    } else {
        let bits: u8 = field(v, "material")?;
        let material = Material::from_bits(bits)?;
        (
            material,
            body.select_material(material, f64::MAX)?
                .topology
                .to_value(),
        )
    };
    if !same_topology(&v["topology"], &expected) {
        return Err(input("Retained transverse boundary failed topology replay"));
    }
    Ok(material)
}
pub(super) fn apply(v: &Value, tolerance: f64) -> Result<Value> {
    let operands = [&v["a"], &v["b"]];
    let sources = if let Some(previous) = operands.iter().find(|p| retained(p)) {
        source_pair(previous)?
    } else {
        [field(v, "a")?, field(v, "b")?]
    };
    for swapped in [false, true] {
        let sources = if swapped {
            [sources[1].clone(), sources[0].clone()]
        } else {
            sources.clone()
        };
        let Some(body) = arrangement(&sources, tolerance / 4.)? else {
            continue;
        };
        let left = selection(operands[0], &sources, &body)?;
        let right = selection(operands[1], &sources, &body)?;
        let selected = body.select_material(left.boolean(right, operation_str(v)?)?, tolerance)?;
        return Ok(
            value_codec::json!({"model":{"representation":"transverseMaterialBoundary",
            "material":selected.material.bits(),"verticalSource":sources[0],"transverseSource":sources[1],
            "topology":selected.topology},"volumeBoundsMm3":selected.volume_bounds}),
        );
    }
    Err(input("No qualified transverse profile Boolean boundary"))
}
