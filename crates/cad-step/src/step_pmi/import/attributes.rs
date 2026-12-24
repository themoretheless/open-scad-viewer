//! User-defined attributes of faces, after the CAx-IF practice "User Defined Attributes" 1.8: a property
//! with an associated general property whose definition is a shape aspect. Properties without a general
//! one, such as validation properties, are not attributes.
use super::*;
use crate::step_part21::component;

type Entities = BTreeMap<usize, Entity>;

fn parts(entities: &Entities, id: usize) -> PmiResult<Vec<(&str, &[Value])>> {
    components(entities, id).map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))
}

/// The value of one representation item, or nothing for a kind that has no reading here.
fn value(entities: &Entities, id: usize) -> Option<PmiAttributeValue> {
    let parts = components(entities, id).ok()?;
    if let Some([_, content]) = component(&parts, "DESCRIPTIVE_REPRESENTATION_ITEM") {
        return text(content, id, "attribute value").ok().map(PmiAttributeValue::Text);
    }
    for kind in ["INTEGER_REPRESENTATION_ITEM", "REAL_REPRESENTATION_ITEM"] {
        if let Some([_, content]) = component(&parts, kind) {
            return number(content, kind).ok().filter(|x| x.is_finite()).map(PmiAttributeValue::Number);
        }
    }
    let measure = match component(&parts, "MEASURE_REPRESENTATION_ITEM") {
        Some([_, measure, unit]) => Some((measure, unit)),
        _ => match component(&parts, "MEASURE_WITH_UNIT") {
            Some([measure, unit]) => Some((measure, unit)),
            _ => None,
        },
    };
    let (measure, unit) = measure?;
    magnitude::convert(entities, measure, unit, id).ok().map(|(mm, _)| PmiAttributeValue::LengthMm(mm))
}

#[derive(Default)]
pub(super) struct Collected {
    /// Attributes of each aspect in the order of the file.
    pub attributes: BTreeMap<usize, Vec<PmiAttribute>>,
    /// Properties with a value that was not read, and their names.
    pub unread: Vec<(usize, String)>,
}

pub(super) fn collect(
    entities: &Entities,
    aspects: &BTreeSet<usize>,
) -> PmiResult<Collected> {
    let mut names = BTreeMap::new();
    let mut values = BTreeMap::<usize, Vec<usize>>::new();
    for &id in entities.keys() {
        let parts = parts(entities, id)?;
        if let Some([_, _, Value::Ref(general), Value::Ref(property)]) =
            component(&parts, "GENERAL_PROPERTY_ASSOCIATION")
        {
            let general = self::parts(entities, *general)?;
            if let Some([_, name, ..]) = component(&general, "GENERAL_PROPERTY") {
                names.insert(*property, text(name, id, "general property name")?);
            }
        }
        if let Some([Value::Ref(property), Value::Ref(representation)]) =
            component(&parts, "PROPERTY_DEFINITION_REPRESENTATION")
        {
            values.entry(*property).or_default().push(*representation);
        }
    }
    let mut found = Collected::default();
    for (property, name) in names {
        let definition = parts(entities, property)?;
        let Some([_, _, Value::Ref(aspect)]) = component(&definition, "PROPERTY_DEFINITION") else { continue };
        if !aspects.contains(aspect) {
            continue;
        }
        for &representation in values.get(&property).into_iter().flatten() {
            let representation = parts(entities, representation)?;
            let items = representation.iter().find_map(|(_, args)| match args {
                [_, Value::List(items), _] => Some(items),
                _ => None,
            });
            for item in items.into_iter().flatten() {
                match item {
                    Value::Ref(id) if let Some(value) = value(entities, *id) => {
                        let row = PmiAttribute { name: name.clone(), value };
                        found.attributes.entry(*aspect).or_default().push(row);
                    }
                    _ => found.unread.push((property, name.clone())),
                }
            }
        }
    }
    Ok(found)
}
