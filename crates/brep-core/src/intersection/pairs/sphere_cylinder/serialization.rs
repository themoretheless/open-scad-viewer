//! Wire encoding for native geometry results.
use super::*;

impl value_codec::Serialize for CylinderPatchCurve {
    fn to_value(&self) -> value_codec::Value {
        value_codec::json!({"patch":self.patch,"arcs":self.arcs})
    }
}

impl value_codec::Serialize for SphereCylinderComponent {
    fn to_value(&self) -> value_codec::Value {
        match self {
            Self::Point(hit) => hit.encode("cylinderUv"),
            Self::Circle {
                curve,
                center,
                radius,
                normal,
                sphere_uv,
                cylinder_uv,
                max_sample_residual,
            } => value_codec::json!({"kind":"circle","curve":curve,"center":center,"radius":radius,
                "normal":normal,"sphereUv":sphere_uv,"cylinderUv":cylinder_uv,
                "maxSampleResidual":max_sample_residual}),
            Self::Traced {
                pieces,
                distance_bound,
                spans,
                complete,
                sphere_uv,
                cylinder_uv,
                lift_deviation,
            } => value_codec::json!({"kind":"traced","pieces":pieces,
                "distanceBound":distance_bound,"spans":spans,"complete":complete,
                "sphereUv":sphere_uv,"cylinderUv":cylinder_uv,"liftDeviation":lift_deviation}),
        }
    }
}
