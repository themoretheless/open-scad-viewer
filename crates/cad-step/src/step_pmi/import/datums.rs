use super::*;
fn datum_label(entities: &BTreeMap<usize, Entity>, id: usize) -> PmiResult<String> {
    let parts = components(entities, id)
        .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, id, e.message))?;
    for (ty, args) in parts {
        if ty == "DATUM" {
            if args.len() == 1 {
                return text(&args[0], id, "DATUM identification");
            }
            if args.len() >= 5 {
                return text(&args[4], id, "DATUM identification");
            }
            return Err(semantic_error(
                PmiErrorKind::MalformedSemantic,
                id,
                "DATUM requires identification at argument 5",
            ));
        }
    }
    let (_, args) = call(entities, id)
        .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, id, e.message))?;
    text(args.first().unwrap_or(&Value::Omitted), id, "datum name")
}

fn resolve_datum(
    entities: &BTreeMap<usize, Entity>,
    entity: usize,
    index: &BTreeMap<usize, TopoId>,
    features: &BTreeMap<usize, usize>,
    owner: usize,
) -> PmiResult<DatumTarget> {
    let mut id = entity;
    let mut modifiers = Vec::new();
    // A common datum is an ordered list of DATUM_REFERENCE_ELEMENTs.
    // Its modifiers belong to the member, not to the compartment.
    let entries = components(entities, entity).map_err(parse_error)?;
    if entries.iter().any(|(t, _)| *t == "DATUM_REFERENCE_ELEMENT") {
        let Some(base) = entries.iter().find_map(|(t, args)| match (*t, *args) {
            ("DATUM_REFERENCE_ELEMENT", [_, _, _, _, datum, mods])
            | ("GENERAL_DATUM_REFERENCE", [datum, mods]) => Some((datum, mods)),
            _ => None,
        }) else {
            return Err(semantic_error(
                PmiErrorKind::DanglingDatum,
                entity,
                "Missing common datum element base",
            ));
        };
        id = one_ref(base.0, "datum_reference_element.base").map_err(parse_error)?;
        modifiers = PmiModifier::parse(base.1, entity)?;
    }

    let parts = components(entities, id)
        .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, owner, e.message))?;
    if !parts
        .iter()
        .any(|(ty, _)| matches!(*ty, "DATUM" | "DATUM_FEATURE"))
    {
        return Err(semantic_error(
            PmiErrorKind::DanglingDatum,
            owner,
            format!("datum reference #{id} is not DATUM or DATUM_FEATURE"),
        ));
    }
    let face_id = index.get(&id).copied().ok_or_else(|| {
        semantic_error(
            PmiErrorKind::DanglingFace,
            owner,
            format!("datum #{id} has no unique persistent face binding"),
        )
    })?;
    Ok(DatumTarget {
        entity: id,
        label: datum_label(entities, id)?,
        feature_entity: features.get(&id).copied().unwrap_or(id),
        modifiers,
        face_id,
    })
}

fn datum_precedence(index: usize) -> DatumPrecedence {
    match index {
        0 => DatumPrecedence::Primary,
        1 => DatumPrecedence::Secondary,
        2 => DatumPrecedence::Tertiary,
        n => DatumPrecedence::Subsequent((n - 2) as u32),
    }
}

fn datum_reference(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    precedence: DatumPrecedence,
    index: &BTreeMap<usize, TopoId>,
    features: &BTreeMap<usize, usize>,
) -> PmiResult<DatumReference> {
    let parts = components(entities, id)
        .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, id, e.message))?;
    let mut target_ids = Vec::new();
    let mut modifiers = Vec::new();
    let mut own_precedence = precedence;
    for (ty, args) in parts {
        match ty {
            "GENERAL_DATUM_REFERENCE" if args.len() == 2 => {
                match &args[0] {
                    Value::Ref(t) => target_ids.push(*t),
                    Value::List(items) => {
                        for t in items {
                            target_ids.push(one_ref(t, "common datum target").map_err(parse_error)?)
                        }
                    }
                    _ => {
                        return Err(semantic_error(
                            PmiErrorKind::DanglingDatum,
                            id,
                            "Invalid general datum base",
                        ));
                    }
                }
                modifiers.extend(PmiModifier::parse(&args[1], id)?);
            }
            "DATUM_REFERENCE_COMPARTMENT" | "DATUM_REFERENCE_ELEMENT" => {
                if args.len() >= 5 {
                    match &args[4] {
                        Value::Ref(target) => target_ids.push(*target),
                        Value::List(items) => {
                            for item in items {
                                target_ids.push(one_ref(item, "composite datum target").map_err(
                                    |e| semantic_error(PmiErrorKind::DanglingDatum, id, e.message),
                                )?);
                            }
                        }
                        Value::Omitted | Value::Derived => {}
                        _ => {
                            return Err(semantic_error(
                                PmiErrorKind::MalformedSemantic,
                                id,
                                "invalid datum compartment target",
                            ));
                        }
                    }
                }
                if let Some(value) = args.get(5) {
                    modifiers.extend(PmiModifier::parse(value, id)?);
                }
            }
            "DATUM_REFERENCE" => {
                own_precedence = match args.first() {
                    Some(Value::Integer(rank @ 1..=4294967295)) => {
                        datum_precedence((*rank - 1) as usize)
                    }
                    Some(Value::Enum(value)) if value == "PRIMARY" => DatumPrecedence::Primary,
                    Some(Value::Enum(value)) if value == "SECONDARY" => DatumPrecedence::Secondary,
                    Some(Value::Enum(value)) if value == "TERTIARY" => DatumPrecedence::Tertiary,
                    _ => {
                        return Err(semantic_error(
                            PmiErrorKind::MalformedSemantic,
                            id,
                            "Invalid legacy datum_reference precedence",
                        ));
                    }
                };
                if let Some(value) = args.get(1) {
                    target_ids.push(
                        one_ref(value, "datum reference target").map_err(|e| {
                            semantic_error(PmiErrorKind::DanglingDatum, id, e.message)
                        })?,
                    );
                }
            }
            _ => {}
        }
    }
    // Preserve the authored ordering of common datum members. Entity
    // numbers are local serialization details and may be renumbered.
    let mut distinct = BTreeSet::new();
    if !target_ids.iter().all(|id| distinct.insert(*id)) {
        return Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            id,
            "Duplicate datum reference target",
        ));
    }
    if target_ids.is_empty() {
        return Err(semantic_error(
            PmiErrorKind::DanglingDatum,
            id,
            "datum reference has no target",
        ));
    }
    let datums = target_ids
        .into_iter()
        .map(|target| resolve_datum(entities, target, index, features, id))
        .collect::<PmiResult<Vec<_>>>()?;
    Ok(DatumReference {
        precedence: own_precedence,
        datums,
        modifiers,
    })
}

pub(super) fn tolerance_datums(
    entities: &BTreeMap<usize, Entity>,
    value: &Value,
    index: &BTreeMap<usize, TopoId>,
    features: &BTreeMap<usize, usize>,
    owner: usize,
) -> PmiResult<Vec<DatumReference>> {
    let values: Vec<&Value> = match value {
        Value::Omitted | Value::Derived => return Ok(vec![]),
        Value::List(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut out = Vec::new();
    let count = values.len();
    for value in values {
        let id = one_ref(value, "tolerance datum system")
            .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, owner, e.message))?;
        let parts = components(entities, id)
            .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, owner, e.message))?;
        if let Some((_, args)) = parts.iter().find(|(ty, _)| *ty == "DATUM_SYSTEM") {
            if count != 1 {
                return Err(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    owner,
                    "A DATUM_SYSTEM cannot be combined with other references",
                ));
            }
            let members = args.get(4).ok_or_else(|| {
                semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "DATUM_SYSTEM is missing members",
                )
            })?;
            let members = list(members, "DATUM_SYSTEM members").map_err(parse_error)?;
            if !(1..=3).contains(&members.len()) {
                return Err(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "DATUM_SYSTEM must contain one to three compartments",
                ));
            }
            let mut seen = BTreeSet::new();
            for (position, member) in members.iter().enumerate() {
                let member = one_ref(member, "DATUM_SYSTEM member")
                    .map_err(|e| semantic_error(PmiErrorKind::DanglingDatum, id, e.message))?;
                if !seen.insert(member) {
                    return Err(semantic_error(
                        PmiErrorKind::MalformedSemantic,
                        id,
                        "Repeated DATUM_SYSTEM compartment",
                    ));
                }
                out.push(datum_reference(
                    entities,
                    member,
                    datum_precedence(position),
                    index,
                    features,
                )?);
            }
        } else {
            out.push(datum_reference(
                entities,
                id,
                datum_precedence(out.len()),
                index,
                features,
            )?);
        }
    }
    // Legacy references are an unordered SET. Honor the explicit rank
    // instead of the parser order or the entity number.
    out.sort_by_key(|r| r.precedence);
    if out
        .windows(2)
        .any(|pair| pair[0].precedence == pair[1].precedence)
    {
        return Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            owner,
            "Repeated datum precedence",
        ));
    }
    Ok(out)
}

/// Pair a datum's identification with its supporting feature. A common
/// datum is handled through its elements and has no implicit face union.
pub(super) fn features(
    entities: &BTreeMap<usize, Entity>,
    aspects: &BTreeSet<usize>,
    model: &mut StepPmiModel,
) -> PmiResult<BTreeMap<usize, usize>> {
    let mut features = BTreeSet::new();
    let mut datums = BTreeSet::new();
    for &id in aspects {
        let parts = components(entities, id).map_err(parse_error)?;
        if parts.iter().any(|(t, _)| *t == "DATUM_FEATURE") {
            features.insert(id);
        }
        if parts.iter().any(|(t, _)| *t == "DATUM") {
            datums.insert(id);
        }
    }
    let mut pairs = BTreeMap::new();
    let mut feature_datum = BTreeMap::new();
    for rel in &model.shape_aspect_relationships {
        for (d, f) in [(rel.related, rel.relating), (rel.relating, rel.related)] {
            if datums.contains(&d) && features.contains(&f) {
                if pairs.insert(d, f).is_some_and(|prev| prev != f) {
                    return Err(semantic_error(
                        PmiErrorKind::DanglingDatum,
                        d,
                        "Datum does not identify one feature",
                    ));
                }
                if feature_datum.insert(f, d).is_some_and(|prev| prev != d) {
                    return Err(semantic_error(
                        PmiErrorKind::DanglingDatum,
                        d,
                        "One datum feature has multiple datum identifications",
                    ));
                }
            }
        }
    }
    features.retain(|id| !feature_datum.contains_key(id));
    for &target in datums.union(&features) {
        let id = pairs.get(&target).copied().unwrap_or(target);
        let face_id = model
            .shape_aspect_to_face
            .get(&id)
            .copied()
            .ok_or_else(|| {
                semantic_error(
                    PmiErrorKind::DanglingFace,
                    id,
                    "Datum feature has no unique face binding",
                )
            })?;
        if model.shape_aspect_to_face.get(&target) != Some(&face_id) {
            return Err(semantic_error(
                PmiErrorKind::DanglingFace,
                target,
                "Datum and feature do not bind to the same unique face",
            ));
        }
        model.datum_features.push(DatumFeature {
            entity: id,
            datum_entity: datums.contains(&target).then_some(target),
            label: datum_label(entities, target)?,
            shape_aspect: id,
            face_id,
        });
    }
    model.datum_features.sort_by_key(|d| d.entity);
    Ok(pairs)
}
