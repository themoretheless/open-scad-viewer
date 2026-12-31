//! Append AP242 tolerances or their vector presentation without rebuilding
//! geometry, renumbering the input, or changing the graph of prior annotations.
use super::*;
use crate::step_interchange::{StepProtocol, inspect_step_schema};
use crate::step_pmi::{
    GeometricToleranceKind as Kind, PmiPresentationLayout, PmiResult, StepPmiModel,
    export_step_pmi_presentation,
    import::{Reading, binding::Faces, import_parsed_pmi},
    presentation::drawing_block,
};

mod dimension;
pub use dimension::{StepDimensionInput, StepDimensionKind};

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
    Ok(import_parsed_pmi(entities, &faces, Reading::Lenient))
}

/// A copy with annotations. Its repeated parts stand in `model` once when
/// the source was read as a shared assembly.
pub struct AnnotatedStep {
    pub model: Model,
    pub graph_identity: String,
    pub source: String,
    pub pmi: StepPmiModel,
}

struct Source {
    shared: bool,
    geometry: Model,
    entities: BTreeMap<usize, Entity>,
    map: TopologyMapping,
    pmi: StepPmiModel,
    first: usize,
}

impl Source {
    fn load(text: &str, shared: bool) -> Result<Self> {
        if !inspect_step_schema(text)?.supports(StepProtocol::Ap242) {
            return Err(refuse(
                "Writing geometric tolerances requires an AP242 document",
            ));
        }
        let (geometry, entities, map) = parts(text, shared)?;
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
            shared,
            geometry,
            entities,
            map,
            pmi,
            first,
        })
    }

    fn commit(&self, text: &str, block: &str) -> Result<AnnotatedStep> {
        if text.len().saturating_add(block.len()).saturating_add(1) > MAX_OUTPUT_BYTES {
            return Err(refuse("Annotated STEP document exceeds the byte limit"));
        }
        let at = exchange_structure::data_range(text)?.end;
        let copy = format!("{}\n{block}{}", &text[..at], &text[at..]);
        let (model, entities, map) = parts(&copy, self.shared)?;
        let after = read(&model, &entities, &map)?.map_err(|e| refuse(e.to_string()))?;
        if model != self.geometry
            || !after.tolerances.starts_with(&self.pmi.tolerances)
            || !after.datum_features.starts_with(&self.pmi.datum_features)
            || !after.dimensions.starts_with(&self.pmi.dimensions)
            || !after
                .presentation_polylines
                .starts_with(&self.pmi.presentation_polylines)
        {
            return Err(refuse(
                "STEP annotation would change geometry or prior source bindings",
            ));
        }
        Ok(AnnotatedStep {
            graph_identity: step_v10_graph_identity(&entities)?,
            source: copy,
            model,
            pmi: after,
        })
    }

    /// The exact representations of a shape representation: itself, or those
    /// that a plain relationship ties to it.
    fn exact_representations(&self, rep: usize) -> Result<Vec<usize>> {
        let exact = |id: usize| -> Result<bool> {
            Ok(matches!(
                call(&self.entities, id)?.0,
                "ADVANCED_BREP_SHAPE_REPRESENTATION" | "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
            ))
        };
        if exact(rep)? {
            return Ok(vec![rep]);
        }
        let mut found = vec![];
        for e in self.entities.values() {
            let Value::Call(ty, fields) = &e.value else {
                continue;
            };
            let [_, _, Value::Ref(a), Value::Ref(b)] = fields.as_slice() else {
                continue;
            };
            if ty != "SHAPE_REPRESENTATION_RELATIONSHIP" || (*a != rep && *b != rep) {
                continue;
            }
            let other = if *a == rep { *b } else { *a };
            if exact(other)? {
                found.push(other);
            }
        }
        Ok(found)
    }

    /// Every product shape with the faces it owns.
    fn products(&self) -> Result<Products> {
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
        let mut products = Products::default();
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
            if call(&self.entities, *shape)?.0 != "PRODUCT_DEFINITION_SHAPE" {
                continue;
            }
            for rep in self.exact_representations(*rep)? {
                let scope = reachable(&self.entities, &[rep])?;
                let part = products.parts.len();
                products.parts.push(Part { shape: *shape, rep });
                for (&face, &entity) in targets.iter().filter(|(_, id)| scope.contains(id)) {
                    let target = Target { part, entity };
                    if products.faces.insert(face, target).is_some() {
                        return Err(refuse(
                            "STEP annotation requires one unambiguous product shape",
                        ));
                    }
                }
            }
        }
        if products.parts.is_empty() {
            return Err(refuse(
                "No STEP product shape is linked to a retained representation",
            ));
        }
        Ok(products)
    }
}

type Parts = (Model, BTreeMap<usize, Entity>, TopologyMapping);
/// The bodies of a document, with every repeated part once when `shared`.
fn parts(text: &str, shared: bool) -> Result<Parts> {
    if shared {
        let ((geometry, _), entities, map) = geometry_and_scene(text, false, true)?;
        return Ok((geometry.model, entities, map));
    }
    let (model, _, _, entities, map, _) = read_v10(text, false)?;
    Ok((model, entities, map))
}

#[derive(Clone, Copy)]
struct Part {
    shape: usize,
    rep: usize,
}
#[derive(Clone, Copy)]
struct Target {
    part: usize,
    entity: usize,
}
#[derive(Default)]
struct Products {
    parts: Vec<Part>,
    faces: BTreeMap<TopoId, Target>,
}
impl Products {
    fn of(&self, face: TopoId) -> Result<Target> {
        (self.faces.get(&face).copied())
            .ok_or_else(|| refuse("Unknown or stale STEP face identity"))
    }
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
    fn bind(&mut self, part: Part, aspect: usize, target: Target) {
        self.emit(format!(
            "GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#{aspect},#{},#{})",
            part.rep, target.entity
        ));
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
    products: Products,
    unit: usize,
    /// Datum letters are independent in every part.
    labels: BTreeMap<(usize, String), (Vec<TopoId>, usize)>,
    source: &'a StepPmiModel,
    entities: &'a BTreeMap<usize, Entity>,
    degree: Option<usize>,
}
impl Author<'_> {
    /// The units and the space of a representation of the file.
    fn context(&self, rep: usize) -> Result<usize> {
        match call(self.entities, rep)?.1 {
            [_, _, Value::Ref(context), ..] => Ok(*context),
            _ => Err(refuse("A STEP representation has no context")),
        }
    }
    fn datum(&mut self, d: &StepDatumInput, owner: usize) -> Result<usize> {
        let target = self.products.of(d.face_id)?;
        if target.part != owner {
            return Err(refuse(
                "A STEP datum must lie on the same part as the toleranced face",
            ));
        }
        let key = (owner, d.label.clone());
        if let Some((faces, id)) = self.labels.get(&key) {
            if !faces.contains(&d.face_id) {
                return Err(refuse("STEP datum label already identifies another face"));
            }
            return Ok(*id);
        }
        if self
            .source
            .datum_features
            .iter()
            .filter(|f| f.label == d.label)
            .any(|f| {
                self.products
                    .of(f.face_id)
                    .map_or(true, |t| t.part == owner)
            })
        {
            return Err(refuse(
                "Existing datum identification is ambiguous or lacks a DATUM",
            ));
        }
        let part = self.products.parts[owner];
        let shape = part.shape;
        let feature = self.out.emit(format!("DATUM_FEATURE('','',#{shape},.T.)"));
        self.out.bind(part, feature, target);
        let id = self
            .out
            .emit(format!("DATUM('','',#{shape},.F.,'{}')", d.label));
        self.out
            .emit(format!("SHAPE_ASPECT_RELATIONSHIP('','',#{feature},#{id})"));
        self.labels.insert(key, (vec![d.face_id], id));
        Ok(id)
    }
    fn write(&mut self, t: &StepToleranceInput) -> Result<()> {
        validate(t)?;
        let target = self.products.of(t.face_id)?;
        let part = self.products.parts[target.part];
        let shape = part.shape;
        let name = quote(&t.name)?;
        let aspect = self
            .out
            .emit(format!("SHAPE_ASPECT({name},'',#{shape},.T.)"));
        self.out.bind(part, aspect, target);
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
                let datum = self.datum(d, target.part)?;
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
/// With `shared` repeated parts are read once, so an assembly may exceed the
/// limits of one model; a tolerance then belongs to every copy of its part.
pub fn append_step_tolerances(
    text: &str,
    changes: &[StepToleranceInput],
    shared: bool,
) -> Result<AnnotatedStep> {
    append_step_requirements(text, changes, &[], shared)
}

/// The same with sizes and distances.
pub fn append_step_requirements(
    text: &str,
    changes: &[StepToleranceInput],
    sizes: &[StepDimensionInput],
    shared: bool,
) -> Result<AnnotatedStep> {
    if !(1..=128).contains(&(changes.len() + sizes.len())) {
        return Err(refuse("Expected 1 to 128 STEP tolerances"));
    }
    let source = Source::load(text, shared)?;
    let products = source.products()?;
    let mut out = Rows {
        next: source.first,
        block: String::new(),
    };
    let unit = out.emit("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
    let mut labels = BTreeMap::new();
    for d in &source.pmi.datum_features {
        // A datum of a face that no product owns stays as it is.
        if let (Some(id), Ok(target)) = (d.datum_entity, products.of(d.face_id))
            && labels
                .insert((target.part, d.label.clone()), (d.face_ids.clone(), id))
                .is_some()
        {
            return Err(refuse("Duplicate existing STEP datum identification"));
        }
    }
    let mut writer = Author {
        out,
        products,
        unit,
        labels,
        source: &source.pmi,
        entities: &source.entities,
        degree: None,
    };
    for change in changes {
        writer.write(change)?;
    }
    for size in sizes {
        writer.dimension(&source.geometry, size)?;
    }
    let result = source.commit(text, &writer.out.block)?;
    let after = &result.pmi.tolerances[source.pmi.tolerances.len()..];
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
                            || !r.datums[0].face_ids.contains(&d.face_id)
                    })
        })
    {
        return Err(refuse(
            "STEP writer did not retain the requested tolerances and bindings",
        ));
    }
    let after = &result.pmi.dimensions[source.pmi.dimensions.len()..];
    if after.len() != sizes.len()
        || (after.iter().zip(sizes))
            .any(|(row, size)| !dimension::kept(row, size, &source.geometry))
    {
        return Err(refuse(
            "STEP writer did not retain the requested dimensions",
        ));
    }
    Ok(result)
}

/// A layout must be provided explicitly for each tolerance and datum feature.
pub fn append_step_presentation(
    text: &str,
    layouts: &BTreeMap<usize, PmiPresentationLayout>,
    height_mm: f64,
    shared: bool,
) -> Result<AnnotatedStep> {
    let source = Source::load(text, shared)?;
    let picture = export_step_pmi_presentation(&source.pmi, layouts, height_mm)
        .map_err(|e| refuse(e.to_string()))?;
    let rows =
        drawing_block(&picture.polylines, source.first, true).map_err(|e| refuse(e.to_string()))?;
    let result = source.commit(text, &rows)?;
    let after = &result.pmi.presentation_polylines[source.pmi.presentation_polylines.len()..];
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
