//! Dimensional sizes and locations with their values, limits and fits.
use super::*;
use crate::step_part21::component;

/// Whether an entity component is a distance or an angle between two aspects.
pub(super) fn is_location(ty: &str) -> bool {
    matches!(
        ty,
        "DIMENSIONAL_LOCATION"
            | "DIRECTED_DIMENSIONAL_LOCATION"
            | "ANGULAR_LOCATION"
            | "DIMENSIONAL_LOCATION_WITH_PATH"
            | "DIMENSIONAL_LOCATION_WITH_DATUM_FEATURE"
    )
}

fn is_size(ty: &str) -> bool {
    matches!(
        ty,
        "DIMENSIONAL_SIZE"
            | "ANGULAR_SIZE"
            | "DIMENSIONAL_SIZE_WITH_PATH"
            | "DIMENSIONAL_SIZE_WITH_DATUM_FEATURE"
    )
}

/// Every dimension of the file. One that is not understood is named and left out.
pub(super) fn dimensions(
    entities: &BTreeMap<usize, Entity>,
    model: &mut StepPmiModel,
    faces: &AspectFaces,
    room: &mut usize,
) -> PmiResult<()> {
    let mut values = BTreeMap::<usize, BTreeSet<usize>>::new();
    let mut limits = BTreeMap::<usize, BTreeSet<usize>>::new();
    for &id in entities.keys() {
        let parts = components(entities, id).map_err(parse_error)?;
        if let Some([Value::Ref(dimension), Value::Ref(value)]) =
            component(&parts, "DIMENSIONAL_CHARACTERISTIC_REPRESENTATION")
        {
            values.entry(*dimension).or_default().insert(*value);
        } else if let Some([Value::Ref(limit), Value::Ref(dimension)]) =
            component(&parts, "PLUS_MINUS_TOLERANCE")
        {
            limits.entry(*dimension).or_default().insert(*limit);
        }
    }
    let of = |map: &BTreeMap<usize, BTreeSet<usize>>, id| -> Vec<usize> {
        map.get(id).into_iter().flatten().copied().collect()
    };
    for id in entities.keys() {
        let parts = components(entities, *id).map_err(parse_error)?;
        let read = subject(&parts, *id).and_then(|subject| {
            let Some((name, on)) = subject else {
                return Ok(None);
            };
            let numbers = numbers(entities, *id, &of(&values, id), &of(&limits, id))?;
            let faces = |aspect: &usize| faces.get(aspect).cloned().unwrap_or_default();
            Ok(Some(Dimension {
                entity: *id,
                name,
                angular: numbers.angular,
                nominal: numbers.nominal,
                limits: numbers.limits,
                fit: numbers.fit,
                notes: numbers.notes,
                face_ids: faces(&on[0]),
                to_face_ids: on.get(1).map(faces),
            }))
        });
        if let Some(Some(dimension)) = Reading::Lenient.keep(model, read)? {
            let ends = dimension.to_face_ids.as_ref().map_or(0, Vec::len);
            debit_faces(room, dimension.face_ids.len() + ends)?;
            model.dimensions.push(dimension);
        }
    }
    Ok(())
}

type Subject = (String, Vec<usize>);

/// The name of a dimension and the one or two aspects that it measures.
fn subject(parts: &[(&str, &[Value])], id: usize) -> PmiResult<Option<Subject>> {
    let malformed = || semantic_error(PmiErrorKind::MalformedSemantic, id, "Malformed dimension");
    if !parts.iter().any(|(ty, _)| is_location(ty) || is_size(ty)) {
        return Ok(None);
    }
    // In the long form the ends of a location stand in its relationship component.
    let found = parts.iter().find_map(|(ty, args)| match (*ty, *args) {
        ("DIMENSIONAL_SIZE", [on, name])
        | ("ANGULAR_SIZE" | "DIMENSIONAL_SIZE_WITH_PATH", [on, name, _])
        | ("DIMENSIONAL_SIZE_WITH_DATUM_FEATURE", [_, _, _, _, on, name]) => Some((name, vec![on])),
        (ty, [name, _, from, to, ..]) if is_location(ty) || ty == "SHAPE_ASPECT_RELATIONSHIP" => {
            Some((name, vec![from, to]))
        }
        _ => None,
    });
    let (name, on) = found.ok_or_else(malformed)?;
    let on = on.into_iter().map(|v| one_ref(v, "measured shape_aspect"));
    let on = on.collect::<nurbs_core::Result<_>>();
    let on = on.map_err(|_| malformed())?;
    Ok(Some((text(name, id, "dimension name")?, on)))
}

struct Numbers {
    angular: bool,
    nominal: Option<f64>,
    limits: Option<[f64; 2]>,
    fit: Option<String>,
    notes: Vec<String>,
}

/// The value of a dimension with its limits, as the representation and the tolerance give them.
fn numbers(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    values: &[usize],
    limits: &[usize],
) -> PmiResult<Numbers> {
    let error = |message: &str| semantic_error(PmiErrorKind::MalformedSemantic, id, message);
    let ([values], [] | [_]) = (values, limits) else {
        return Err(error("A dimension without a single value is not read"));
    };
    let parts = components(entities, *values).map_err(parse_error)?;
    let items = component(&parts, "SHAPE_DIMENSION_REPRESENTATION").and_then(|args| args.get(1));
    let items = items.ok_or_else(|| error("The value of a dimension is not a representation"))?;
    let mut measured = Vec::new();
    let mut notes = Vec::new();
    for item in direct_refs(items) {
        let parts = components(entities, item).map_err(parse_error)?;
        if let Some([_, note]) = component(&parts, "DESCRIPTIVE_REPRESENTATION_ITEM") {
            notes.push(text(note, id, "dimension note")?);
        } else if component(&parts, "MEASURE_WITH_UNIT").is_some()
            || component(&parts, "MEASURE_REPRESENTATION_ITEM").is_some_and(|a| a.len() == 3)
        {
            measured.push(measure(entities, item, id)?);
            notes.extend(qualifiers(entities, &parts, id)?);
        }
    }
    notes.sort();
    notes.dedup();
    let named = |wanted: &[&str]| {
        let mut found = (measured.iter()).filter(|m| wanted.contains(&m.name.as_str()));
        found.next().filter(|_| found.next().is_none())
    };
    let ends = match (named(&["lower limit"]), named(&["upper limit"])) {
        (Some(low), Some(high)) => Some([low, high]),
        (None, None) => None,
        _ => return Err(error("A dimension has only one of its two limits")),
    };
    let nominal = named(&["nominal value", "nominal"]).or(match &measured[..] {
        [only] => Some(only),
        _ => None,
    });
    let first = nominal.or(ends.map(|[low, _]| low));
    let angular = first
        .ok_or_else(|| error("The nominal value of a dimension is not clear"))?
        .angular;
    let mixed = "The limits of a dimension have another unit";
    if ends.is_some_and(|ends| ends.iter().any(|m| m.angular != angular)) {
        return Err(error(mixed));
    }
    let mut range = ends.map(|ends| ends.map(|m| m.value));
    let mut fit = None;
    if let [limit] = limits {
        let parts = components(entities, *limit).map_err(parse_error)?;
        if let Some([low, high]) = component(&parts, "TOLERANCE_VALUE") {
            let nominal = nominal.ok_or_else(|| error("A deviation has no nominal value"))?;
            let end = |v: &Value| {
                let item = one_ref(v, "limit").map_err(|e| error(&e.message))?;
                let end = measure(entities, item, id)?;
                if end.angular == angular {
                    Ok(end.value)
                } else {
                    Err(error(mixed))
                }
            };
            let (low, high) = (end(low)?, end(high)?);
            if low == high && low != 0. {
                // A minus sign has been lost, most likely.
                return Err(error("Both deviations of a dimension are the same"));
            }
            range = Some([nominal.value + low, nominal.value + high]);
        } else if let Some([form, zone, grade, _]) = component(&parts, "LIMITS_AND_FITS") {
            let word = |v| text(v, id, "fit");
            fit = Some(fit_text([word(form)?, word(grade)?, word(zone)?]));
        } else {
            return Err(error("The limits of a dimension are not read"));
        }
    }
    if range.is_some_and(|[low, high]| low > high) {
        return Err(error(
            "The lower limit of a dimension is above the upper one",
        ));
    }
    Ok(Numbers {
        angular,
        nominal: nominal.map(|m| m.value),
        limits: range,
        fit,
        notes,
    })
}

/// How a value is meant: "maximum", "average". The number of digits is no such word.
fn qualifiers(
    entities: &BTreeMap<usize, Entity>,
    parts: &[(&str, &[Value])],
    owner: usize,
) -> PmiResult<Vec<String>> {
    let mut words = Vec::new();
    for value in component(parts, "QUALIFIED_REPRESENTATION_ITEM")
        .into_iter()
        .flatten()
    {
        for id in direct_refs(value) {
            let parts = components(entities, id).map_err(parse_error)?;
            if let Some([word]) = component(&parts, "TYPE_QUALIFIER") {
                words.push(text(word, owner, "type qualifier")?);
            }
        }
    }
    Ok(words)
}

/// `H`, `7` and `hole`: some files write the grade into the form.
fn fit_text([form, grade, zone]: [String; 3]) -> String {
    let graded = form.bytes().any(|b| b.is_ascii_digit());
    let class = if graded {
        form
    } else {
        format!("{form}{grade}")
    };
    if zone.is_empty() {
        class
    } else {
        format!("{class} {zone}")
    }
}

struct Measure {
    name: String,
    /// Millimetres, or degrees of an angle.
    value: f64,
    angular: bool,
}

fn measure(entities: &BTreeMap<usize, Entity>, item: usize, owner: usize) -> PmiResult<Measure> {
    let error = |message: &str| semantic_error(PmiErrorKind::MalformedSemantic, owner, message);
    let parts = components(entities, item).map_err(parse_error)?;
    let (name, value, unit) =
        if let Some([name, value, unit]) = component(&parts, "MEASURE_REPRESENTATION_ITEM") {
            (text(name, item, "value name")?, value, unit)
        } else {
            let with_unit = parts
                .iter()
                .find(|(ty, args)| ty.ends_with("MEASURE_WITH_UNIT") && args.len() == 2);
            let Some((_, [value, unit])) = with_unit else {
                return Err(error("A value of a dimension has no unit"));
            };
            let name = component(&parts, "REPRESENTATION_ITEM").and_then(|args| args.first());
            (
                name.map_or(Ok(String::new()), |v| text(v, item, "value name"))?,
                value,
                unit,
            )
        };
    let Value::Call(ty, args) = value else {
        return Err(error("A value of a dimension has no type"));
    };
    let [raw] = &args[..] else {
        return Err(error("Malformed value of a dimension"));
    };
    let raw = number(raw, "dimension").map_err(|e| error(&e.message))?;
    let unit = one_ref(unit, "dimension unit").map_err(|e| error(&e.message))?;
    let (factor, angular) = match ty.as_str() {
        "LENGTH_MEASURE" | "POSITIVE_LENGTH_MEASURE" | "NON_NEGATIVE_LENGTH_MEASURE" => {
            let mm =
                crate::step_interchange_v3::unit_scale(entities, unit, 0, &mut BTreeSet::new());
            (mm.map_err(|e| error(&e.message))?, false)
        }
        "PLANE_ANGLE_MEASURE" | "POSITIVE_PLANE_ANGLE_MEASURE" => {
            (radians(entities, unit, owner, 0)?.to_degrees(), true)
        }
        _ => return Err(error("A dimension is neither a length nor an angle")),
    };
    let value = raw * factor;
    if !value.is_finite() || factor <= 0. {
        return Err(error("A value of a dimension is not a finite number"));
    }
    Ok(Measure {
        name: name.trim().to_ascii_lowercase(),
        value,
        angular,
    })
}

/// One unit of a plane angle in radians.
fn radians(
    entities: &BTreeMap<usize, Entity>,
    unit: usize,
    owner: usize,
    depth: usize,
) -> PmiResult<f64> {
    let error = || {
        semantic_error(
            PmiErrorKind::MalformedSemantic,
            owner,
            "Unsupported unit of an angle",
        )
    };
    let parts = components(entities, unit).map_err(parse_error)?;
    if depth > 4 || component(&parts, "PLANE_ANGLE_UNIT").is_none() {
        return Err(error());
    }
    if let Some([Value::Omitted, Value::Enum(name)]) = component(&parts, "SI_UNIT")
        && name == "RADIAN"
    {
        return Ok(1.);
    }
    let Some([_, Value::Ref(measure)]) = component(&parts, "CONVERSION_BASED_UNIT") else {
        return Err(error());
    };
    let parts = components(entities, *measure).map_err(parse_error)?;
    let with_unit = parts
        .iter()
        .find(|(ty, args)| ty.ends_with("MEASURE_WITH_UNIT") && args.len() == 2);
    let Some((_, [Value::Call(_, value), Value::Ref(base)])) = with_unit else {
        return Err(error());
    };
    let [value] = &value[..] else {
        return Err(error());
    };
    let value = number(value, "angle unit").map_err(|_| error())?;
    Ok(value * radians(entities, *base, owner, depth + 1)?)
}
