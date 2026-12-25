//! Append AP242 tolerances or their vector presentation without rebuilding
//! geometry, renumbering the input, or changing the graph of prior annotations.
use super::*;
use crate::step_interchange::{StepProtocol, inspect_step_schema};
use crate::step_pmi::{
    GeometricToleranceKind as Kind, PmiPresentationLayout, PmiResult, StepPmiModel,
    export_step_pmi_presentation,
    import::{binding::Faces, import_parsed_pmi},
    presentation::drawing_block,
};

#[derive(Debug, Clone)]
pub struct StepDatumInput {
    pub label: String,
    pub face_id: TopoId,
}
#[derive(Debug, Clone)]
pub struct StepToleranceInput {
    pub name: String,
    pub kind: Kind,
    pub magnitude_mm: f64,
    pub face_id: TopoId,
    /// Primary, secondary and tertiary in order, one feature per reference.
    pub datums: Vec<StepDatumInput>,
}

pub(super) fn read(
    model: &Model,
    entities: &BTreeMap<usize, Entity>,
    map: &TopologyMapping,
) -> Result<PmiResult<StepPmiModel>> {
    let mark = |name: &str| {
        name.contains("ANNOTATION")
            || name.contains("TOLERANCE")
            || name.contains("SHAPE_ASPECT")
            || matches!(
                name,
                "DATUM" | "DATUM_FEATURE" | "DRAUGHTING_CALLOUT" | "TESSELLATED_PRESENTATION_ITEM"
            )
    };
    if !entities.values().any(|e| match &e.value {
        Value::Call(name, _) => mark(name),
        Value::List(parts) => parts
            .iter()
            .any(|v| matches!(v,Value::Call(name,_) if mark(name))),
        _ => false,
    }) {
        return Ok(Ok(StepPmiModel::default()));
    }
    let mut faces = Faces::new();
    for &(kind, index, entity) in map {
        if kind == TopoKind::Face {
            let id = model
                .1
                .faces
                .get(index)
                .ok_or_else(|| refuse("STEP identity map has a missing face"))?;
            faces.entry(entity).or_default().insert(*id);
        }
    }
    Ok(import_parsed_pmi(entities, &faces))
}

struct Source {
    geometry: Model,
    entities: BTreeMap<usize, Entity>,
    map: TopologyMapping,
    pmi: StepPmiModel,
    first: usize,
}

impl Source {
    fn load(text: &str) -> Result<Self> {
        if !inspect_step_schema(text)?.supports(StepProtocol::Ap242) {
            return Err(refuse(
                "Writing geometric tolerances requires an AP242 document",
            ));
        }
        let (geometry, _, _, entities, map, _) = read_v10(text, false)?;
        let pmi = read(&geometry, &entities, &map)?.map_err(|e| refuse(e.to_string()))?;
        let first = entities
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .filter(|i| *i < 2_000_000_000)
            .ok_or_else(|| refuse("No supported STEP annotation entity numbers remain"))?;
        Ok(Self {
            geometry,
            entities,
            map,
            pmi,
            first,
        })
    }

    fn commit(&self, text: &str, block: &str) -> Result<StepImportWithPmi> {
        if text.len().saturating_add(block.len()).saturating_add(1) > MAX_OUTPUT_BYTES {
            return Err(refuse("Annotated STEP document exceeds the byte limit"));
        }
        let at = exchange_structure::data_range(text)?.end;
        let result = import_step_v10_with_pmi(&format!("{}\n{block}{}", &text[..at], &text[at..]))?;
        let after = result.pmi.as_ref().map_err(|e| refuse(e.to_string()))?;
        if result.model != self.geometry
            || !after.tolerances.starts_with(&self.pmi.tolerances)
            || !after.datum_features.starts_with(&self.pmi.datum_features)
            || !after
                .presentation_polylines
                .starts_with(&self.pmi.presentation_polylines)
        {
            return Err(refuse(
                "STEP annotation would change geometry or prior source bindings",
            ));
        }
        Ok(result)
    }

    fn part(&self) -> Result<Part> {
        let mut targets = BTreeMap::new();
        let mut unique = BTreeSet::new();
        for &(kind, index, id) in &self.map {
            if kind == TopoKind::Face && call(&self.entities, id)?.0 == "ADVANCED_FACE" {
                if !unique.insert(id) || targets.insert(self.geometry.1.faces[index], id).is_some()
                {
                    return Err(refuse(
                        "STEP tolerance target is shared by multiple occurrences",
                    ));
                }
            }
        }
        if targets.is_empty() {
            return Err(refuse("STEP annotation needs a retained ADVANCED_FACE"));
        }
        let mut binding = None;
        for e in self.entities.values() {
            let Value::Call(ty, fields) = &e.value else {
                continue;
            };
            if ty != "SHAPE_DEFINITION_REPRESENTATION" {
                continue;
            }
            let [Value::Ref(shape), Value::Ref(rep)] = fields.as_slice() else {
                continue;
            };
            if call(&self.entities, *shape)?.0 != "PRODUCT_DEFINITION_SHAPE"
                || !matches!(
                    call(&self.entities, *rep)?.0,
                    "ADVANCED_BREP_SHAPE_REPRESENTATION" | "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
                )
            {
                continue;
            }
            if binding.replace((*shape, *rep)).is_some() {
                return Err(refuse(
                    "STEP annotation requires one unambiguous product shape",
                ));
            }
        }
        let (shape, rep) = binding.ok_or_else(|| {
            refuse("No STEP product shape is linked to a retained representation")
        })?;
        let scope = reachable(&self.entities, &[rep])?;
        targets.retain(|_, id| scope.contains(id));
        Ok(Part {
            shape,
            rep,
            targets,
        })
    }
}

struct Part {
    shape: usize,
    rep: usize,
    targets: BTreeMap<TopoId, usize>,
}
struct Rows {
    next: usize,
    block: String,
}
impl Rows {
    fn emit(&mut self, value: String) -> usize {
        let id = self.next;
        self.next += 1;
        self.block.push_str(&format!("#{id}={value};\n"));
        id
    }
    fn bind(&mut self, part: &Part, aspect: usize, face: TopoId) -> Result<()> {
        let id = part
            .targets
            .get(&face)
            .ok_or_else(|| refuse("Unknown or stale STEP face identity"))?;
        self.emit(format!(
            "GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#{aspect},#{},#{id})",
            part.rep
        ));
        Ok(())
    }
}

fn quote(name: &str) -> Result<String> {
    if name.chars().any(char::is_control) || name.len() > 256 {
        return Err(refuse(
            "STEP tolerance name must contain at most 256 printable UTF-8 bytes",
        ));
    }
    let encoded = step_xde::encode_step_string(&name.replace('\\', "\\\\"));
    Ok(format!("'{}'", encoded.replace('\'', "''")))
}

fn validate(t: &StepToleranceInput) -> Result<()> {
    if !(t.magnitude_mm.is_finite() && t.magnitude_mm >= 0. && t.magnitude_mm <= 1e9) {
        return Err(refuse(
            "STEP geometric tolerance must be a nonnegative finite length",
        ));
    }
    if t.datums.len() > 3 {
        return Err(refuse("A STEP datum system has at most three compartments"));
    }
    if t.kind.excludes_datums() && !t.datums.is_empty() {
        return Err(refuse("STEP form tolerance must not reference a datum"));
    }
    if t.kind.requires_datums() && t.datums.is_empty() {
        return Err(refuse(
            "This geometric tolerance requires a datum reference",
        ));
    }
    let mut used = BTreeSet::new();
    for datum in &t.datums {
        if !(1..=16).contains(&datum.label.len())
            || !datum
                .label
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            || datum.face_id == t.face_id
            || !used.insert(datum.face_id)
        {
            return Err(refuse(
                "A STEP datum needs an identification and a distinct reference face",
            ));
        }
    }
    Ok(())
}

struct Author<'a> {
    out: Rows,
    part: Part,
    unit: usize,
    labels: BTreeMap<String, (TopoId, usize)>,
    source: &'a StepPmiModel,
}
impl Author<'_> {
    fn datum(&mut self, d: &StepDatumInput) -> Result<usize> {
        if let Some(&(face, id)) = self.labels.get(&d.label) {
            if face != d.face_id {
                return Err(refuse("STEP datum label already identifies another face"));
            }
            return Ok(id);
        }
        if self
            .source
            .datum_features
            .iter()
            .any(|f| f.label == d.label)
        {
            return Err(refuse(
                "Existing datum identification is ambiguous or lacks a DATUM",
            ));
        }
        let shape = self.part.shape;
        let feature = self.out.emit(format!("DATUM_FEATURE('','',#{shape},.T.)"));
        self.out.bind(&self.part, feature, d.face_id)?;
        let id = self
            .out
            .emit(format!("DATUM('','',#{shape},.F.,'{}')", d.label));
        self.out
            .emit(format!("SHAPE_ASPECT_RELATIONSHIP('','',#{feature},#{id})"));
        self.labels.insert(d.label.clone(), (d.face_id, id));
        Ok(id)
    }
    fn write(&mut self, t: &StepToleranceInput) -> Result<()> {
        validate(t)?;
        let shape = self.part.shape;
        let name = quote(&t.name)?;
        let aspect = self
            .out
            .emit(format!("SHAPE_ASPECT({name},'',#{shape},.T.)"));
        self.out.bind(&self.part, aspect, t.face_id)?;
        let length = self.out.emit(format!(
            "LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE({:.17E}),#{})",
            t.magnitude_mm, self.unit
        ));
        let args = format!("{name},'',#{length},#{aspect}");
        let kind = t.kind.as_step_entity();
        if t.datums.is_empty() {
            self.out.emit(format!("{kind}({args})"));
        } else {
            let mut compartments = Vec::new();
            for d in &t.datums {
                let datum = self.datum(d)?;
                compartments.push(self.out.emit(format!(
                    "DATUM_REFERENCE_COMPARTMENT('',$,#{shape},.F.,#{datum},$)"
                )));
            }
            let system = self.out.emit(format!(
                "DATUM_SYSTEM('',$,#{shape},.F.,({}))",
                refs_text(&compartments)
            ));
            if t.kind.requires_datums() {
                self.out.emit(format!("{kind}({args},(#{system}))"));
                return Ok(());
            }
            let mut parts = [
                format!("GEOMETRIC_TOLERANCE({args})"),
                format!("GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE((#{system}))"),
                format!("{kind}()"),
            ];
            parts.sort();
            self.out.emit(format!("({})", parts.join(" ")));
        }
        Ok(())
    }
}

/// Preserve every original entity. The reimported source is the return value.
pub fn append_step_tolerances(
    text: &str,
    changes: &[StepToleranceInput],
) -> Result<StepImportWithPmi> {
    if !(1..=128).contains(&changes.len()) {
        return Err(refuse("Expected 1 to 128 STEP tolerances"));
    }
    let source = Source::load(text)?;
    let part = source.part()?;
    let mut out = Rows {
        next: source.first,
        block: String::new(),
    };
    let unit = out.emit("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
    let mut labels = BTreeMap::new();
    for d in &source.pmi.datum_features {
        if let Some(id) = d.datum_entity
            && labels.insert(d.label.clone(), (d.face_id, id)).is_some()
        {
            return Err(refuse("Duplicate existing STEP datum identification"));
        }
    }
    let mut writer = Author {
        out,
        part,
        unit,
        labels,
        source: &source.pmi,
    };
    for change in changes {
        writer.write(change)?;
    }
    let result = source.commit(text, &writer.out.block)?;
    let after = &result
        .pmi
        .as_ref()
        .map_err(|e| refuse(e.to_string()))?
        .tolerances[source.pmi.tolerances.len()..];
    if after.len() != changes.len()
        || after.iter().zip(changes).any(|(row, input)| {
            row.name != input.name
                || row.kind != input.kind
                || row.magnitude != input.magnitude_mm
                || row.face_id != input.face_id
                || row.datum_references.len() != input.datums.len()
                || row
                    .datum_references
                    .iter()
                    .zip(&input.datums)
                    .any(|(r, d)| {
                        r.datums.len() != 1
                            || r.datums[0].label != d.label
                            || r.datums[0].face_id != d.face_id
                    })
        })
    {
        return Err(refuse(
            "STEP writer did not retain the requested tolerances and bindings",
        ));
    }
    Ok(result)
}

/// A layout must be provided explicitly for each tolerance and datum feature.
pub fn append_step_presentation(
    text: &str,
    layouts: &BTreeMap<usize, PmiPresentationLayout>,
    height_mm: f64,
) -> Result<StepImportWithPmi> {
    let source = Source::load(text)?;
    let picture = export_step_pmi_presentation(&source.pmi, layouts, height_mm)
        .map_err(|e| refuse(e.to_string()))?;
    let rows =
        drawing_block(&picture.polylines, source.first, true).map_err(|e| refuse(e.to_string()))?;
    let result = source.commit(text, &rows)?;
    let after = &result
        .pmi
        .as_ref()
        .map_err(|e| refuse(e.to_string()))?
        .presentation_polylines[source.pmi.presentation_polylines.len()..];
    if after.len() != picture.polylines.len()
        || after
            .iter()
            .zip(&picture.polylines)
            .any(|(a, b)| a.semantic_entity != b.semantic_entity || a.points != b.points)
    {
        return Err(refuse(
            "STEP writer lost vector coordinates or semantic associations",
        ));
    }
    Ok(result)
}
