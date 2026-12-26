//! Placements of one body as a shared answer: the first placement in full, and
//! for the others only the numbers that change from one placement to another.
use super::{Result, Value, encode, input};
use polygon_core::Mesh;
use value_codec::Map;

/// Bodies held at once while they are compared with the first one.
const HELD: usize = 32;

/// Append the numbers of `value`, or report that it has another shape or other
/// words than `like`.
fn numbers(value: &Value, like: &Value, out: &mut Vec<f64>) -> bool {
    match (value, like) {
        (Value::Number(a), Value::Number(_)) => a.as_f64().is_some_and(|a| {
            out.push(a);
            true
        }),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| numbers(a, b, out))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((k, a), (l, b))| k == l && numbers(a, b, out))
        }
        _ => value == like,
    }
}

/// Where the changing numbers are: the slot of a number, or the changing
/// children of a container as key, place, key, place. None where nothing does.
fn places(value: &Value, slots: &mut impl Iterator<Item = Option<usize>>) -> Option<Value> {
    let list = |items: Vec<Value>| (!items.is_empty()).then_some(Value::Array(items));
    match value {
        Value::Number(_) => slots.next().flatten().map(Value::from),
        Value::Array(items) => {
            let mut out = Vec::new();
            for (index, item) in items.iter().enumerate() {
                if let Some(place) = places(item, slots) {
                    out.extend([Value::from(index), place]);
                }
            }
            list(out)
        }
        Value::Object(items) => {
            let mut out = Vec::new();
            for (key, item) in items.iter() {
                if let Some(place) = places(item, slots) {
                    out.extend([Value::String(key.clone()), place]);
                }
            }
            list(out)
        }
        _ => None,
    }
}

/// The answer to `cad_instances` with `shared`: `first`, `places` in it, and one
/// row per placement, either its numbers or, when it differs in more than
/// numbers, the whole body.
pub(super) fn shared(
    mesh: &Mesh,
    brep: Option<&brep_core::Model>,
    matrices: &[[[f64; 4]; 4]],
) -> Result<Value> {
    if matrices.is_empty() {
        return Err(input("An instance batch needs a placement."));
    }
    let mut first: Option<Value> = None;
    let mut rows: Vec<std::result::Result<Vec<f64>, Value>> = Vec::with_capacity(matrices.len());
    for part in matrices.chunks(HELD) {
        let models = brep
            .map(|model| brep_core::transform::affine_batch(model, part))
            .transpose()?;
        for (index, matrix) in part.iter().enumerate() {
            let mut body = Map::new();
            body.insert("mesh".into(), encode(mesh.transform(*matrix)?)?);
            if let Some(models) = &models {
                body.insert("brep".into(), encode(&models[index])?);
            }
            let body = Value::Object(body);
            let like = first.get_or_insert_with(|| body.clone());
            let mut row = Vec::new();
            rows.push(if numbers(&body, like, &mut row) {
                Ok(row)
            } else {
                Err(body)
            });
        }
    }
    let (Some(first), Some(Ok(base))) = (first, rows.first()) else {
        return Err(input("An instance batch needs a placement."));
    };
    let mut changes = vec![false; base.len()];
    for row in rows.iter().flatten() {
        for ((change, a), b) in changes.iter_mut().zip(row).zip(base) {
            *change |= a.to_bits() != b.to_bits();
        }
    }
    let mut used = 0;
    let mut slots = changes.iter().map(|&change| {
        change.then(|| {
            used += 1;
            used - 1
        })
    });
    let places = places(&first, &mut slots).unwrap_or(Value::Null);
    let rows = rows
        .into_iter()
        .map(|row| match row {
            Err(body) => Ok(body),
            Ok(row) => encode(
                row.into_iter()
                    .zip(&changes)
                    .filter_map(|(value, &change)| change.then_some(value))
                    .collect::<Vec<_>>(),
            ),
        })
        .collect::<Result<Vec<_>>>()?;
    let mut answer = Map::new();
    answer.insert("first".into(), first);
    answer.insert("places".into(), places);
    answer.insert("rows".into(), Value::Array(rows));
    Ok(Value::Object(answer))
}
