//! Wire encoding for native geometry results.
use super::*;

impl value_codec::Serialize for SpherePatchCircle {
    fn to_value(&self) -> value_codec::Value {
        let mut value = value_codec::json!({"patch":self.patch,"arcs":self.arcs});
        if let Some(section) = &self.implicit {
            value["implicitContour"] = section.to_value();
        }
        value
    }
}

impl value_codec::Serialize for SphereSphereComponent {
    fn to_value(&self) -> value_codec::Value {
        match self {
            Self::Point {
                point,
                relation,
                multiplicity,
                first_uv,
                second_uv,
                max_sample_residual,
            } => {
                let relation = match relation {
                    SupportRelation::External => "external",
                    SupportRelation::FirstInsideSecond => "first_inside_second",
                    SupportRelation::SecondInsideFirst => "second_inside_first",
                };
                value_codec::json!({"kind":"point","point":point,"contact":"tangent","multiplicity":multiplicity,
                    "relation":relation,"firstUv":first_uv,"secondUv":second_uv,"maxSampleResidual":max_sample_residual})
            }
            Self::Circle {
                curve,
                center,
                radius,
                normal,
                first_uv,
                second_uv,
                max_sample_residual,
            } => value_codec::json!({"kind":"circle","curve":curve,"center":center,"radius":radius,
                "normal":normal,"firstUv":first_uv,"secondUv":second_uv,
                "maxSampleResidual":max_sample_residual}),
        }
    }
}
