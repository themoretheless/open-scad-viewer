//! ISO 10303-47 geometric_tolerance.magnitude is a length measure,
//! including angularity. The item's own named unit controls the conversion.
use super::*;
use crate::step_part21::component;

pub(super) fn millimetres(
    entities: &BTreeMap<usize, Entity>,
    value: &Value,
    owner: usize,
) -> PmiResult<(f64, f64)> {
    let invalid = |msg: &str| semantic_error(PmiErrorKind::MalformedSemantic, owner, msg);
    if matches!(value, Value::Omitted | Value::Derived) {
        return Err(semantic_error(
            PmiErrorKind::UnsupportedEntity,
            owner,
            "An unspecified geometric tolerance has no numeric magnitude",
        ));
    }
    let id = one_ref(value, "geometric tolerance magnitude").map_err(|e| invalid(&e.message))?;
    let parts = components(entities, id).map_err(|e| invalid(&e.message))?;
    let mut measures = parts.iter().filter(|(name, args)| {
        matches!(*name, "LENGTH_MEASURE_WITH_UNIT" | "MEASURE_WITH_UNIT") && !args.is_empty()
    });
    let args = if let Some((_, args)) = measures.next() {
        if measures.next().is_some() || component(&parts, "PLANE_ANGLE_MEASURE_WITH_UNIT").is_some()
        {
            return Err(invalid("Conflicting STEP magnitude measures"));
        }
        *args
    } else if let Some([_, value, unit]) = component(&parts, "MEASURE_REPRESENTATION_ITEM") {
        return convert(entities, value, unit, owner);
    } else {
        return Err(invalid("Expected a STEP length measure with unit"));
    };
    let [m, u] = args else {
        return Err(invalid("Incomplete STEP tolerance measure"));
    };
    convert(entities, m, u, owner)
}

pub(super) fn convert(
    entities: &BTreeMap<usize, Entity>,
    m: &Value,
    u: &Value,
    owner: usize,
) -> PmiResult<(f64, f64)> {
    let invalid = |msg: &str| semantic_error(PmiErrorKind::MalformedSemantic, owner, msg);
    let raw = match m {
        Value::Call(n, values)
            if matches!(
                n.as_str(),
                "LENGTH_MEASURE" | "POSITIVE_LENGTH_MEASURE" | "NON_NEGATIVE_LENGTH_MEASURE"
            ) && values.len() == 1 =>
        {
            &values[0]
        }
        Value::Integer(_) | Value::Number(_) => m,
        _ => {
            return Err(invalid(
                "A geometric tolerance must carry a length, not a ratio or angle",
            ));
        }
    };
    let scalar = number(raw, "tolerance magnitude").map_err(|e| invalid(&e.message))?;
    let id = one_ref(u, "geometric tolerance unit").map_err(|e| invalid(&e.message))?;
    let factor = crate::step_interchange_v3::unit_scale(entities, id, 0, &mut BTreeSet::new())
        .map_err(|e| invalid(&e.message))?;
    let mm = scalar * factor;
    if !mm.is_finite() || factor <= 0. || scalar < 0. || (mm == 0. && scalar != 0.) {
        return Err(invalid(
            "STEP tolerance magnitude is not representable in millimetres",
        ));
    }
    Ok((mm, factor))
}
