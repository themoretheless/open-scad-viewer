//! Geometric validation properties: the volume, area and centroid that the author of a file
//! states for its solids. They follow the recommended practice of CAx-IF, whose files name
//! the property either in the name or in the description and measure in any derived unit.
use super::super::units;
use super::StepXdeMetadata;
use crate::step_interchange_v3::refuse;
use crate::step_part21::{Entity, Value, call, components, list, number, one_ref};
use brep_core::Model;
use brep_core::analysis::mass_properties;
use nurbs_core::Result;
use std::collections::{BTreeMap, BTreeSet};

type Entities = BTreeMap<usize, Entity>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepValidationProperties {
    pub volume_mm3: Option<f64>,
    pub surface_area_mm2: Option<f64>,
    pub centroid_mm: Option<[f64; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepValidationKind {
    Volume,
    SurfaceArea,
    /// Both values are distances: none is declared, the computed one is the way between the
    /// declared and the own centroid.
    Centroid,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepValidationDiagnostic {
    pub code: &'static str,
    pub product: usize,
    pub property: StepValidationKind,
    pub declared: f64,
    pub computed: f64,
    pub absolute_error: f64,
    pub relative_error: f64,
    pub tolerance: f64,
}

impl StepValidationProperties {
    pub fn is_empty(&self) -> bool {
        self.volume_mm3.is_none() && self.surface_area_mm2.is_none() && self.centroid_mm.is_none()
    }

    pub(super) fn is_sane(&self) -> bool {
        let sizes = [self.volume_mm3, self.surface_area_mm2];
        let centroid = self.centroid_mm.iter().flatten();
        sizes.iter().flatten().all(|x| x.is_finite() && *x >= 0.)
            && centroid.into_iter().all(|x| x.is_finite())
    }
}

/// Millimetres to `power` in one `unit`, none for a unit of another kind.
pub(super) fn factor(entities: &Entities, unit: usize, power: i32, depth: usize) -> Option<f64> {
    if depth > 8 {
        return None;
    }
    let length = |id| units::unit_scale(entities, id, 0, &mut BTreeSet::new()).ok();
    for (kind, args) in components(entities, unit).ok()? {
        match (kind, args) {
            ("SI_UNIT", [prefix, Value::Enum(name)]) => {
                let own = match name.as_str() {
                    "METRE" => 1,
                    "SQUARE_METRE" => 2,
                    "CUBIC_METRE" => 3,
                    _ => return None,
                };
                let prefix = match prefix {
                    Value::Enum(prefix) => super::prefix_scale(prefix)?,
                    _ => 1.,
                };
                return (own == 1 || own == power).then(|| (prefix * 1000.).powi(power));
            }
            // A file may write the unit of an area as a plain list of its elements.
            ("DERIVED_UNIT" | "AREA_UNIT" | "VOLUME_UNIT", [Value::List(elements)]) => {
                let (mut scale, mut total) = (1., 0.);
                for element in elements {
                    let (_, args) = call(entities, one_ref(element, "unit element").ok()?).ok()?;
                    let [base, exponent] = args else { return None };
                    let exponent = number(exponent, "unit exponent").ok()?;
                    scale *= length(one_ref(base, "unit base").ok()?)?.powf(exponent);
                    total += exponent;
                }
                return (total == f64::from(power)).then_some(scale);
            }
            ("CONVERSION_BASED_UNIT", [_, by]) => {
                if let Some(scale) = length(unit) {
                    return Some(scale.powi(power));
                }
                let (_, args) = call(entities, one_ref(by, "conversion").ok()?).ok()?;
                let [value, base] = args else { return None };
                let value = match value {
                    Value::Call(_, args) => number(args.first()?, "conversion").ok()?,
                    plain => number(plain, "conversion").ok()?,
                };
                let base = one_ref(base, "conversion base").ok()?;
                return factor(entities, base, power, depth + 1).map(|f| f * value);
            }
            _ => {}
        }
    }
    None
}

/// Adds what one item of a representation says about solids. The message tells what stays unread.
fn note(
    entities: &Entities,
    item: usize,
    context: usize,
    into: &mut StepValidationProperties,
) -> Result<Option<String>> {
    let (kind, args) = call(entities, item)?;
    let Some(Value::String(name)) = args.first() else {
        return Ok(None);
    };
    let name = super::decode_step_string(name)?.to_ascii_lowercase();
    match (kind, args) {
        ("CARTESIAN_POINT", [_, at]) if name == "centre point" => {
            let at = list(at, "centroid")?;
            let Ok(scale) = units::length_scale(entities, &BTreeSet::from([context]), false) else {
                return Ok(Some("The centroid has no unit of length".into()));
            };
            if at.len() != 3 {
                return Err(refuse("A centroid needs three coordinates"));
            }
            let mut centroid = [0.; 3];
            for (to, from) in centroid.iter_mut().zip(at) {
                *to = scale * number(from, "centroid")?;
            }
            into.centroid_mm = Some(centroid);
        }
        // Lone sheets and wires have measures of their own.
        ("MEASURE_REPRESENTATION_ITEM", [_, Value::Call(measure, value), unit])
            if !name.contains("independent") && !name.contains("curve") && value.len() == 1 =>
        {
            let (to, power) = match measure.as_str() {
                "VOLUME_MEASURE" => (&mut into.volume_mm3, 3),
                "AREA_MEASURE" => (&mut into.surface_area_mm2, 2),
                _ => return Ok(None),
            };
            let unit = one_ref(unit, "measure unit")?;
            let Some(scale) = factor(entities, unit, power, 0) else {
                return Ok(Some(format!(
                    "No typed conversion for {measure} unit #{unit}"
                )));
            };
            *to = Some(scale * number(&value[0], "measure value")?);
        }
        _ => {}
    }
    Ok(None)
}

/// The stated properties of each product, and the entities whose unit was not understood.
type Found = (
    BTreeMap<usize, StepValidationProperties>,
    Vec<(usize, String)>,
);

/// The declared properties of every product, and the items that could not be read.
pub(super) fn read(
    entities: &Entities,
    product_of: impl Fn(usize) -> Option<usize>,
) -> Result<Found> {
    let mut stated = BTreeMap::<usize, StepValidationProperties>::new();
    let mut unread = Vec::new();
    for entity in entities.values() {
        let Value::Call(kind, args) = &entity.value else {
            continue;
        };
        let ("PROPERTY_DEFINITION_REPRESENTATION", [property, representation]) =
            (kind.as_str(), args.as_slice())
        else {
            continue;
        };
        let (kind, property) = call(entities, one_ref(property, "represented property")?)?;
        let ("PROPERTY_DEFINITION", [name, about, target]) = (kind, property) else {
            continue;
        };
        let says = |text: &Value| -> bool {
            matches!(text, Value::String(s) if {
                let s = s.to_ascii_lowercase();
                s.contains("geometric validation property") || s == "validation property"
            })
        };
        if !says(name) && !says(about) {
            continue;
        }
        let Value::Ref(target) = target else { continue };
        let representation = one_ref(representation, "property representation")?;
        let (_, args) = call(entities, representation)?;
        let [_, items, context] = args else {
            return Err(refuse("Malformed property representation"));
        };
        let context = one_ref(context, "property context")?;
        for item in list(items, "property representation items")? {
            let item = one_ref(item, "property representation item")?;
            let into = stated.entry(*target).or_default();
            if let Some(message) = note(entities, item, context, into)? {
                unread.push((item, message));
            }
        }
    }
    // What is said about the solids of a product, whose own area may count lone sheets too.
    let mut solids = BTreeMap::<usize, Vec<&StepValidationProperties>>::new();
    let mut products = BTreeMap::<usize, StepValidationProperties>::new();
    for (&target, properties) in &stated {
        if let Some(product) = product_of(target) {
            products.insert(product, properties.clone());
        } else if properties.volume_mm3.is_some_and(|v| v > 0.)
            && let Ok(("SHAPE_ASPECT", [_, _, shape, _])) = call(entities, target)
            && let Some(product) = one_ref(shape, "aspect shape").ok().and_then(&product_of)
        {
            solids.entry(product).or_default().push(properties);
        }
    }
    for (product, solids) in solids {
        let own = products.entry(product).or_default();
        let volume = solids.iter().filter_map(|s| s.volume_mm3).sum::<f64>();
        let whole = *own.volume_mm3.get_or_insert(volume);
        if (whole - volume).abs() > 1e-9 * whole {
            continue;
        }
        let areas: Option<Vec<f64>> = solids.iter().map(|s| s.surface_area_mm2).collect();
        if let Some(areas) = areas {
            own.surface_area_mm2 = Some(areas.iter().sum());
        }
        if own.centroid_mm.is_none()
            && let [one] = solids[..]
        {
            own.centroid_mm = one.centroid_mm;
        }
    }
    products.retain(|_, properties| !properties.is_empty());
    Ok((products, unread))
}

impl StepXdeMetadata {
    /// The product whose stated properties cover the whole model: the only one that is no
    /// component of another. The total of an assembly says nothing about its components.
    pub fn validated_product(&self) -> Option<usize> {
        let root = |mut product: usize| {
            for _ in 0..self.products.len() {
                let Some(&parent) = self.product_parents.get(&product) else {
                    break;
                };
                product = parent;
            }
            product
        };
        // Standards and drawings are products too, but have neither a body nor a property.
        let stated = self
            .products
            .iter()
            .filter(|(_, p)| !p.validation.is_empty());
        let mut roots = stated
            .map(|(id, _)| root(*id))
            .chain(self.body_products.iter().flatten().map(|id| root(*id)));
        let first = roots.next()?;
        let alone = roots.all(|other| other == first);
        (alone && !self.products[&first].validation.is_empty()).then_some(first)
    }

    /// Compares the stated properties with the integrals over the read model. The centroid may
    /// lie off by the relative tolerance of the size of the body.
    pub fn validation_diagnostics(
        &self,
        model: &Model,
        absolute_tolerance: f64,
        relative_tolerance: f64,
    ) -> Result<Vec<StepValidationDiagnostic>> {
        if [absolute_tolerance, relative_tolerance]
            .iter()
            .any(|t| !t.is_finite() || *t < 0.)
        {
            return Err(refuse(
                "Validation tolerances must be finite and nonnegative",
            ));
        }
        let Some(product) = self.validated_product() else {
            return Ok(Vec::new());
        };
        if model.bodies.is_empty() {
            return Err(refuse("Validation diagnostics require a non-empty model"));
        }
        let stated = &self.products[&product].validation;
        let own = mass_properties(model, 1e-5, 20_000_000)?;
        let apart = stated.centroid_mm.map(|c| {
            let squares = c.iter().zip(own.centroid).map(|(a, b)| (a - b).powi(2));
            squares.sum::<f64>().sqrt()
        });
        let size = own.surface_area_mm2.sqrt();
        let rows = [
            (
                StepValidationKind::Volume,
                stated.volume_mm3,
                own.signed_volume_mm3.abs(),
                None,
            ),
            (
                StepValidationKind::SurfaceArea,
                stated.surface_area_mm2,
                own.surface_area_mm2,
                None,
            ),
            (
                StepValidationKind::Centroid,
                apart.map(|_| 0.),
                apart.unwrap_or(0.),
                Some(size),
            ),
        ];
        let mut diagnostics = Vec::new();
        for (property, declared, computed, scale) in rows {
            let Some(declared) = declared else { continue };
            let scale = scale.unwrap_or(computed.abs());
            let absolute_error = (declared - computed).abs();
            let tolerance = absolute_tolerance.max(relative_tolerance * scale);
            if absolute_error > tolerance {
                diagnostics.push(StepValidationDiagnostic {
                    code: "STEP_XDE_VALIDATION_MISMATCH",
                    product,
                    property,
                    declared,
                    computed,
                    absolute_error,
                    relative_error: absolute_error / scale.max(f64::MIN_POSITIVE),
                    tolerance,
                });
            }
        }
        Ok(diagnostics)
    }
}

/// Writes the properties of the solid of a product, each in its own representation. All
/// lengths of the file are `unit_mm` long, `unit` is its entity.
pub(crate) fn emit(
    writer: &mut crate::step_v3_export::Writer,
    stated: &StepValidationProperties,
    (definition, context): (usize, usize),
    (unit, unit_mm): (usize, f64),
) {
    let mut rows = Vec::new();
    for (value, power, about, item, measure) in [
        (
            stated.volume_mm3,
            3,
            "volume",
            "volume measure",
            "VOLUME_MEASURE",
        ),
        (
            stated.surface_area_mm2,
            2,
            "surface area",
            "surface area measure",
            "AREA_MEASURE",
        ),
    ] {
        let Some(value) = value else { continue };
        let element = writer.emit(format!("DERIVED_UNIT_ELEMENT(#{unit},{power}.)"));
        let derived = writer.emit(format!("DERIVED_UNIT((#{element}))"));
        let value = super::real(value / unit_mm.powi(power));
        rows.push((
            about,
            writer.emit(format!(
                "MEASURE_REPRESENTATION_ITEM('{item}',{measure}({value}),#{derived})"
            )),
        ));
    }
    if let Some(at) = stated.centroid_mm {
        let [x, y, z] = at.map(|c| super::real(c / unit_mm));
        rows.push((
            "centroid",
            writer.emit(format!("CARTESIAN_POINT('centre point',({x},{y},{z}))")),
        ));
    }
    for (about, item) in rows {
        let representation = writer.emit(format!("REPRESENTATION('{about}',(#{item}),#{context})"));
        let property = writer.emit(format!(
            "PROPERTY_DEFINITION('geometric validation property','{about}',#{definition})"
        ));
        writer.emit(format!(
            "PROPERTY_DEFINITION_REPRESENTATION(#{property},#{representation})"
        ));
    }
}
