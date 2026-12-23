//! Wire encoding for native geometry results.
use super::*;

impl value_codec::Serialize for TorusPatchCurve {
    fn to_value(&self) -> value_codec::Value {
        value_codec::json!({"patch":self.patch,"arcs":self.arcs})
    }
}

impl value_codec::Serialize for PlaneTorusComponent {
    fn to_value(&self) -> value_codec::Value {
        match self {
            Self::Point {
                point,
                plane_uv,
                torus_uv,
                multiplicity,
                max_sample_residual,
            } => {
                value_codec::json!({"kind":"point","point":point,"planeUv":plane_uv,"torusUv":torus_uv,
                    "multiplicity":multiplicity,"contact":"tangent","maxSampleResidual":max_sample_residual})
            }
            Self::Traced {
                pieces,
                closed,
                distance_bound,
                spans,
                complete,
                plane_uv,
                torus_uv,
                lift_deviation,
            } => {
                value_codec::json!({"kind":"traced","closed":closed,"pieces":pieces,"distanceBound":distance_bound,
                    "spans":spans,"complete":complete,"planeUv":plane_uv,"torusUv":torus_uv,
                    "liftDeviation":lift_deviation})
            }
            Self::Circle {
                curve,
                center,
                radius,
                normal,
                full,
                plane_uv,
                torus_uv,
                contact,
                singular_points,
                max_sample_residual,
            } => {
                let multiplicity = contact.multiplicity();
                let contact = if multiplicity == 2 {
                    "tangent"
                } else {
                    "transverse"
                };
                value_codec::json!({"kind":"circle","contact":contact,"multiplicity":multiplicity,"curve":curve,"center":center,"radius":radius,
                "normal":normal,"full":full,"planeUv":plane_uv,"torusUv":torus_uv,
                "singularPoints":singular_points,"maxSampleResidual":max_sample_residual})
            }
        }
    }
}
