//! Wire encoding for native geometry results.
use super::*;

impl value_codec::Serialize for SphereConeComponent {
    fn to_value(&self) -> value_codec::Value {
        match self {
            Self::Point(hit) => hit.encode("coneUv"),
            Self::Circle {
                curve,
                center,
                radius,
                normal,
                sphere_uv,
                cone_uv,
                max_sample_residual,
            } => value_codec::json!({"kind":"circle","curve":curve,"center":center,"radius":radius,
                "normal":normal,"sphereUv":sphere_uv,"coneUv":cone_uv,
                "maxSampleResidual":max_sample_residual}),
            Self::Traced {
                pieces,
                distance_bound,
                spans,
                complete,
                sphere_uv,
                cone_uv,
                lift_deviation,
            } => value_codec::json!({"kind":"traced","pieces":pieces,
                "distanceBound":distance_bound,"spans":spans,"complete":complete,
                "sphereUv":sphere_uv,"coneUv":cone_uv,"liftDeviation":lift_deviation}),
        }
    }
}
