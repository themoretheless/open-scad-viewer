use super::presentation::canonical_real;
use super::*;
// Minimal canonical JSON tree. BTreeMap fixes key order; arrays retain the
// importer's STEP-id order. No serde or codec feature is required.
#[derive(Clone, Debug)]
pub(super) enum Json {
    Null,
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }
    fn usize(value: usize) -> Self {
        Self::Number(value.to_string())
    }
    fn real(value: f64) -> Self {
        Self::Number(canonical_real(value))
    }
    fn array<T>(values: impl IntoIterator<Item = T>, convert: impl FnMut(T) -> Json) -> Self {
        Self::Array(values.into_iter().map(convert).collect())
    }
    fn object(fields: impl IntoIterator<Item = (&'static str, Json)>) -> Self {
        Self::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    pub(super) fn stringify(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Number(value) => value.clone(),
            Self::String(value) => {
                let mut out = String::from("\"");
                for c in value.chars() {
                    match c {
                        '\"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if c <= '\u{1f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('\"');
                out
            }
            Self::Array(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(Self::stringify)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Self::Object(values) => format!(
                "{{{}}}",
                values
                    .iter()
                    .map(|(key, value)| format!(
                        "{}:{}",
                        Self::string(key).stringify(),
                        value.stringify()
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}

fn modifiers_json(modifiers: &[PmiModifier]) -> Json {
    Json::array(modifiers, |m| Json::string(m.symbol()))
}

fn precedence_json(precedence: DatumPrecedence) -> Json {
    Json::string(match precedence {
        DatumPrecedence::Primary => "primary".into(),
        DatumPrecedence::Secondary => "secondary".into(),
        DatumPrecedence::Tertiary => "tertiary".into(),
        DatumPrecedence::Subsequent(n) => format!("subsequent:{n}"),
        DatumPrecedence::Unspecified => "unspecified".into(),
    })
}

fn faces_json(faces: &[TopoId]) -> Json {
    Json::array(faces, |id| Json::string(id.to_string()))
}

impl From<&StepPmiModel> for Json {
    fn from(model: &StepPmiModel) -> Self {
        Self::object([
            ("capability", Self::string(STEP_PMI_CAPABILITY)),
            (
                "datumFeatures",
                Self::array(&model.datum_features, |datum| {
                    Self::object([
                        (
                            "datumEntity",
                            datum.datum_entity.map_or(Self::Null, Self::usize),
                        ),
                        ("entity", Self::usize(datum.entity)),
                        ("faceId", Self::string(datum.face_id.to_string())),
                        ("faceIds", faces_json(&datum.face_ids)),
                        ("label", Self::string(&datum.label)),
                        ("shapeAspect", Self::usize(datum.shape_aspect)),
                    ])
                }),
            ),
            (
                "dimensions",
                Self::array(&model.dimensions, |dimension| {
                    let real = |v: Option<f64>| v.map_or(Self::Null, Self::real);
                    Self::object([
                        ("entity", Self::usize(dimension.entity)),
                        ("faceIds", faces_json(&dimension.face_ids)),
                        (
                            "fit",
                            dimension.fit.as_ref().map_or(Self::Null, Self::string),
                        ),
                        ("lower", real(dimension.limits.map(|l| l[0]))),
                        ("name", Self::string(&dimension.name)),
                        ("nominal", real(dimension.nominal)),
                        ("notes", Self::array(&dimension.notes, Self::string)),
                        (
                            "toFaceIds",
                            dimension
                                .to_face_ids
                                .as_ref()
                                .map_or(Self::Null, |ids| faces_json(ids)),
                        ),
                        (
                            "unit",
                            Self::string(if dimension.angular { "deg" } else { "mm" }),
                        ),
                        ("upper", real(dimension.limits.map(|l| l[1]))),
                    ])
                }),
            ),
            (
                "diagnostics",
                Self::array(&model.diagnostics, |diagnostic| {
                    Self::object([
                        ("entity", diagnostic.entity.map_or(Self::Null, Self::usize)),
                        ("kind", Self::string(format!("{:?}", diagnostic.kind))),
                        ("message", Self::string(&diagnostic.message)),
                    ])
                }),
            ),
            (
                "presentationPolylines",
                Self::array(&model.presentation_polylines, |line| {
                    Self::object([
                        (
                            "points",
                            Self::array(&line.points, |point| {
                                Self::array(point, |x| Self::real(*x))
                            }),
                        ),
                        ("role", Self::string(format!("{:?}", line.role))),
                        (
                            "semanticEntity",
                            line.semantic_entity.map_or(Self::Null, Self::usize),
                        ),
                        ("sourceEntity", Self::usize(line.source_entity)),
                    ])
                }),
            ),
            ("schema", Self::string(STEP_PMI_JSON_SCHEMA)),
            (
                "shapeAspectRelationships",
                Self::array(&model.shape_aspect_relationships, |r| {
                    Self::object([
                        ("description", Self::string(&r.description)),
                        ("entity", Self::usize(r.entity)),
                        ("name", Self::string(&r.name)),
                        ("related", Self::usize(r.related)),
                        ("relating", Self::usize(r.relating)),
                    ])
                }),
            ),
            (
                "shapeAspectToFace",
                Self::Object(
                    model
                        .shape_aspect_to_face
                        .iter()
                        .map(|(aspect, face)| (aspect.to_string(), Self::string(face.to_string())))
                        .collect(),
                ),
            ),
            (
                "shapeAspects",
                Self::array(&model.shape_aspects, |aspect| {
                    Self::object([
                        (
                            "candidateFaceIds",
                            Self::array(&aspect.candidate_face_ids, |id| {
                                Self::string(id.to_string())
                            }),
                        ),
                        (
                            "attributes",
                            Self::array(&aspect.attributes, |attribute| {
                                let (kind, value) = match &attribute.value {
                                    PmiAttributeValue::Text(text) => ("text", Self::string(text)),
                                    PmiAttributeValue::Number(x) => ("number", Self::real(*x)),
                                    PmiAttributeValue::LengthMm(mm) => {
                                        ("lengthMm", Self::real(*mm))
                                    }
                                };
                                Self::object([
                                    ("kind", Self::string(kind)),
                                    ("name", Self::string(&attribute.name)),
                                    ("value", value),
                                ])
                            }),
                        ),
                        ("description", Self::string(&aspect.description)),
                        ("entity", Self::usize(aspect.entity)),
                        (
                            "faceId",
                            aspect
                                .face_id
                                .map_or(Self::Null, |id| Self::string(id.to_string())),
                        ),
                        ("name", Self::string(&aspect.name)),
                        (
                            "relatedAspects",
                            Self::array(&aspect.related_aspects, |id| Self::usize(*id)),
                        ),
                    ])
                }),
            ),
            (
                "tolerances",
                Self::array(&model.tolerances, |tolerance| {
                    Self::object([
                        (
                            "datumReferences",
                            Self::array(&tolerance.datum_references, |reference| {
                                Self::object([
                                    (
                                        "datums",
                                        Self::array(&reference.datums, |datum| {
                                            Self::object([
                                                ("entity", Self::usize(datum.entity)),
                                                (
                                                    "faceId",
                                                    datum.face_id.map_or(Self::Null, |id| {
                                                        Self::string(id.to_string())
                                                    }),
                                                ),
                                                ("faceIds", faces_json(&datum.face_ids)),
                                                (
                                                    "featureEntity",
                                                    Self::usize(datum.feature_entity),
                                                ),
                                                ("modifiers", modifiers_json(&datum.modifiers)),
                                                ("label", Self::string(&datum.label)),
                                            ])
                                        }),
                                    ),
                                    ("modifiers", modifiers_json(&reference.modifiers)),
                                    ("precedence", precedence_json(reference.precedence)),
                                ])
                            }),
                        ),
                        ("description", Self::string(&tolerance.description)),
                        ("entity", Self::usize(tolerance.entity)),
                        ("faceId", Self::string(tolerance.face_id.to_string())),
                        ("faceIds", faces_json(&tolerance.face_ids)),
                        ("kind", Self::string(tolerance.kind.as_step_entity())),
                        ("magnitude", Self::real(tolerance.magnitude)),
                        ("modifiers", modifiers_json(&tolerance.modifiers)),
                        ("name", Self::string(&tolerance.name)),
                        ("shapeAspect", Self::usize(tolerance.shape_aspect)),
                    ])
                }),
            ),
        ])
    }
}
