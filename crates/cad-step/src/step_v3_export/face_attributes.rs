//! User-defined attributes of a group of faces, after the CAx-IF practice "User Defined Attributes" 1.8:
//! a property with its general property on a shape aspect that names the faces.
use super::*;

/// Named values that belong to several faces of one body, such as the designation of a thread.
#[derive(Clone, Debug, PartialEq)]
pub struct StepFaceAttributes {
    pub faces: Vec<usize>,
    /// What the faces are together.
    pub name: String,
    pub texts: Vec<(String, String)>,
    pub lengths_mm: Vec<(String, f64)>,
}

impl StepFaceAttributes {
    pub(crate) fn validate(&self, faces: usize) -> Result<()> {
        let printable = |text: &String| !text.is_empty() && !text.chars().any(char::is_control);
        let names = self.texts.iter().flat_map(|(a, b)| [a, b]).chain(self.lengths_mm.iter().map(|(a, _)| a));
        let distinct: BTreeSet<_> = self.faces.iter().collect();
        if self.faces.is_empty()
            || distinct.len() != self.faces.len()
            || self.faces.iter().any(|&face| face >= faces)
            || !names.chain([&self.name]).all(printable)
            || self.lengths_mm.iter().any(|(_, mm)| !mm.is_finite())
        {
            return Err(refuse("Face attributes need distinct existing faces and printable values"));
        }
        Ok(())
    }
}

/// The product that owns the faces: its shape property, representation and units.
#[derive(Clone, Copy)]
pub(super) struct Owner {
    pub shape: usize,
    pub representation: usize,
    pub context: usize,
}

/// `number` keeps the identifiers of the aspects apart within one file.
pub(super) fn write(
    w: &mut Writer,
    attributes: &StepFaceAttributes,
    number: usize,
    owner: Owner,
    unit: (StepLengthUnit, usize),
    faces: &[usize],
) {
    let quote = representation::quote;
    let Owner { shape, representation, context } = owner;
    let aspect = w.emit(format!("SHAPE_ASPECT({},'',#{shape},.T.)", quote(&attributes.name)));
    w.emit(format!("ID_ATTRIBUTE('face-attributes-{number}',#{aspect})"));
    let entities: Vec<_> = attributes.faces.iter().map(|&face| faces[face]).collect();
    // One usage per aspect is allowed, and the specific form of it takes a single item only. The set is
    // written without inner brackets, as in the PMI practice and by Open CASCADE.
    w.emit(match entities[..] {
        [face] => format!("GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#{aspect},#{representation},#{face})"),
        _ => format!(
            "ITEM_IDENTIFIED_REPRESENTATION_USAGE('','',#{aspect},#{representation},SET_REPRESENTATION_ITEM({}))",
            refs_text(&entities)
        ),
    });
    let property = |w: &mut Writer, name: &str, item: usize| {
        let name = quote(name);
        let general = w.emit(format!("GENERAL_PROPERTY('',{name},$)"));
        let property = w.emit(format!("PROPERTY_DEFINITION({name},$,#{aspect})"));
        w.emit(format!("GENERAL_PROPERTY_ASSOCIATION('','',#{general},#{property})"));
        let value = w.emit(format!("REPRESENTATION('',(#{item}),#{context})"));
        w.emit(format!("PROPERTY_DEFINITION_REPRESENTATION(#{property},#{value})"));
    };
    for (name, text) in &attributes.texts {
        let item = w.emit(format!("DESCRIPTIVE_REPRESENTATION_ITEM({},{})", quote(name), quote(text)));
        property(w, name, item);
    }
    let (length, unit) = unit;
    for (name, mm) in &attributes.lengths_mm {
        let value = floats(&[mm / length.millimetres()]);
        let item =
            w.emit(format!("MEASURE_REPRESENTATION_ITEM({},LENGTH_MEASURE({value}),#{unit})", quote(name)));
        property(w, name, item);
    }
}
