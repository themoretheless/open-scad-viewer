use super::Writer;

/// Linear unit of a new STEP representation. Internal B-rep coordinates
/// and tolerances always remain millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepLengthUnit {
    #[default]
    Millimetre,
    Centimetre,
    Metre,
    Inch,
}
impl StepLengthUnit {
    pub(super) fn millimetres(self) -> f64 {
        match self {
            Self::Millimetre => 1.,
            Self::Centimetre => 10.,
            Self::Metre => 1000.,
            Self::Inch => 25.4,
        }
    }
    pub(super) fn emit(self, w: &mut Writer) -> usize {
        let prefix = match self {
            Self::Millimetre => ".MILLI.",
            Self::Centimetre => ".CENTI.",
            Self::Metre => "$",
            Self::Inch => {
                let mm = Self::Millimetre.emit(w);
                let measure = w.emit(format!(
                    "LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#{mm})"
                ));
                let dimension = w.emit("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)".into());
                return w.emit(format!("(CONVERSION_BASED_UNIT('INCH',#{measure})LENGTH_UNIT()NAMED_UNIT(#{dimension}))"));
            }
        };
        w.emit(format!(
            "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT({prefix},.METRE.))"
        ))
    }
}

#[derive(Default)]
pub(super) struct Encoding<'a> {
    pub unit: StepLengthUnit,
    pub share_points: bool,
    pub attributes: &'a [super::StepFaceAttributes],
    /// What the file says about the volume, area and centroid of its bodies.
    pub stated: Option<crate::step_interchange_v3::step_xde::StepValidationProperties>,
}
