//! Infinite analytic carriers use the same plane convention as sections.
//! A supplied cone denotes one nappe and has a half angle in radians.
use bridge_codec::{Result, Value, field, input, json};
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive as Primitive, certify_primitive, recognize_analytic_surface,
};
use nurbs_intersect::Plane;

fn read(v: &Value) -> Result<Primitive> {
    let axis = || -> Result<[f64; 3]> {
        Ok(Plane {
            normal: field(v, "axis")?,
            offset: 0.,
        }
        .normalized()?
        .normal)
    };
    Ok(match v["kind"].as_str() {
        Some("plane") => {
            let p = Plane {
                normal: field(v, "normal")?,
                offset: field(v, "offset")?,
            }
            .normalized()?;
            Primitive::Plane {
                normal: p.normal,
                offset: -p.offset,
            }
        }
        Some("sphere") => Primitive::Sphere {
            center: field(v, "center")?,
            radius: field(v, "radius")?,
        },
        Some("cylinder") => Primitive::Cylinder {
            point: field(v, "origin")?,
            axis: axis()?,
            radius: field(v, "radius")?,
        },
        Some("cone") => Primitive::Cone {
            apex: field(v, "apex")?,
            axis: axis()?,
            half_angle: field(v, "halfAngleRad")?,
        },
        Some("torus") => Primitive::Torus {
            center: field(v, "center")?,
            axis: axis()?,
            major_radius: field(v, "major")?,
            minor_radius: field(v, "minor")?,
        },
        _ => return Err(input("Unknown analytic carrier")),
    })
}

fn encode(p: Primitive) -> Value {
    match p {
        Primitive::Plane { normal, offset } => {
            json!({"kind":"plane","normal":normal,"offset":-offset})
        }
        Primitive::Sphere { center, radius } => {
            json!({"kind":"sphere","center":center,"radius":radius})
        }
        Primitive::Cylinder {
            point,
            axis,
            radius,
        } => json!({"kind":"cylinder","origin":point,"axis":axis,"radius":radius}),
        Primitive::Cone {
            apex,
            axis,
            half_angle,
        } => json!({"kind":"cone","apex":apex,"axis":axis,"halfAngleRad":half_angle}),
        Primitive::Torus {
            center,
            axis,
            major_radius,
            minor_radius,
        } => {
            json!({"kind":"torus","center":center,"axis":axis,"major":major_radius,"minor":minor_radius})
        }
    }
}

pub(super) fn query(v: &Value) -> Result<Value> {
    let surface = field(v, "surface")?;
    let tolerance: f64 = field(v, "toleranceMm")?;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(input("Recognition tolerance must be finite and positive"));
    }
    let (carrier, bound) = if let Some(given) = v.get("carrier") {
        let p = read(given)?;
        (Some(p), certify_primitive(&surface, &p)?)
    } else if let Some(fit) = recognize_analytic_surface(&surface, tolerance)? {
        (Some(fit.primitive), Some(fit.distance_upper))
    } else {
        (None, None)
    };
    Ok(json!({"carrier":carrier.map(encode),
        "distanceUpperMm":bound,"toleranceMm":tolerance,
        "withinTolerance":bound.is_some_and(|b|b<=tolerance),
        "permitsTopologyChange":false}))
}

pub(super) fn reduce(mut v: Value) -> Result<Value> {
    use nurbs_core::{
        editing::rotational_reduction::reduce_revolved_surface, foundation::guards::Budget,
    };
    bridge_codec::require_exact_fields(
        &v,
        &[
            "op",
            "surface",
            "toleranceMm",
            "analyticToleranceMm",
            "maxWork",
        ],
        "Rotational reduction",
    )?;
    let work: usize = field(&v, "maxWork")?;
    if !(1..=1000000).contains(&work) {
        return Err(input("Expected 1..1000000 units of work"));
    }
    let fit = reduce_revolved_surface(
        &bridge_codec::take_field(&mut v, "surface")?,
        field(&v, "toleranceMm")?,
        field(&v, "analyticToleranceMm")?,
        &Budget {
            max_iterations: work,
            ..Default::default()
        },
    )?;
    Ok(
        json!({"surface":fit.surface,"carrier":encode(fit.recognition.primitive),
      "analyticResidualMm":fit.recognition.distance_upper,"deviationUpperMm":fit.deviation_upper_mm,
      "axialDirection":if fit.axial_u{"u"}else{"v"},"removedPoles":fit.removed_poles}),
    )
}
