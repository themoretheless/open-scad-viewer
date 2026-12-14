//! Analytic parameter queries are independent of canonical B-rep recognition.
//! Sampling is an output operation. The proof never consumes point samples.
use bridge_codec::{Result, Value, field, input, json};
use nurbs_intersect::{Options, Plane, Report, analytic_ss::*};

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Plane(Plane),
    Cylinder(FiniteCylinder),
    Cone(FiniteCone),
    Sphere { center: [f64; 3], radius: f64 },
    Torus(RingTorus),
}
impl Shape {
    pub(super) fn read(s: &Value) -> Result<Self> {
        Ok(match s["kind"].as_str() {
            Some("plane") => Self::Plane(Plane {
                normal: field(s, "normal")?,
                offset: field(s, "offset")?,
            }),
            Some("sphere") => Self::Sphere {
                center: field(s, "center")?,
                radius: field(s, "radius")?,
            },
            Some("cylinder") => Self::Cylinder(FiniteCylinder {
                origin: field(s, "origin")?,
                direction: field(s, "axis")?,
                radius: field(s, "radius")?,
                height: field(s, "heights")?,
            }),
            Some("cone") => Self::Cone(FiniteCone {
                apex: field(s, "apex")?,
                axis: field(s, "axis")?,
                radius: field(s, "radius")?,
                height: field(s, "height")?,
            }),
            Some("torus") => Self::Torus(RingTorus {
                center: field(s, "center")?,
                axis: field(s, "axis")?,
                major: field(s, "major")?,
                minor: field(s, "minor")?,
            }),
            _ => return Err(input("Unknown analytic surface")),
        })
    }
}
fn intersect(a: Shape, b: Shape, o: Options) -> Result<Report<AnalyticSsComponent>> {
    use Shape::*;
    match (a, b) {
        (Plane(p), Cylinder(c)) | (Cylinder(c), Plane(p)) => {
            plane_cylinder(p, c.origin, c.direction, c.radius, c.height, o)
        }
        (Plane(p), Cone(c)) | (Cone(c), Plane(p)) => {
            plane_cone(p, c.apex, c.axis, c.radius, c.height, o)
        }
        (Plane(p), Sphere { center, radius }) | (Sphere { center, radius }, Plane(p)) => {
            plane_sphere(p, center, radius, o)
        }
        (Plane(p), Torus(r)) | (Torus(r), Plane(p)) => {
            plane_torus(p, r.center, r.axis, r.major, r.minor, o)
        }
        (Torus(a), Torus(b)) => oriented_tori(a, b, o),
        (Cylinder(c), Torus(t)) | (Torus(t), Cylinder(c)) => cylinder_torus(c, t, o),
        (Cone(c), Torus(t)) | (Torus(t), Cone(c)) => cone_torus(c, t, o),
        (Cone(c), Cylinder(y)) | (Cylinder(y), Cone(c)) => cone_cylinder(c, y, o),
        (Sphere { center, radius }, Torus(t)) | (Torus(t), Sphere { center, radius }) => {
            sphere_torus(center, radius, t, o)
        }
        (Sphere { center, radius }, Cone(c)) | (Cone(c), Sphere { center, radius }) => {
            cone_sphere(c, center, radius, o)
        }
        (Cylinder(a), Cylinder(b)) => cylinder_cylinder(a, b, o),
        (Cone(a), Cone(b)) => cone_cone(a, b, o),
        (Cylinder(c), Sphere { center, radius }) | (Sphere { center, radius }, Cylinder(c)) => {
            cylinder_sphere(c.origin, c.direction, c.radius, c.height, center, radius, o)
        }
        (
            Sphere {
                center: a,
                radius: ra,
            },
            Sphere {
                center: b,
                radius: rb,
            },
        ) => sphere_sphere(a, ra, b, rb, o),
        (Plane(a), Plane(b)) => plane_plane(a, b, o),
    }
}

pub(super) fn section(v: &Value) -> Result<Value> {
    let o: Options = if v.get("options").is_some() {
        field(v, "options")?
    } else {
        Options::default()
    };
    let samples: Vec<[f64; 2]> = if v.get("samples").is_some() {
        field(v, "samples")?
    } else {
        vec![]
    };
    let first = Shape::read(&v["first"])?;
    let second = Shape::read(&v["second"])?;
    let unbounded = matches!((first, second), (Shape::Plane(_), Shape::Plane(_)));
    if samples.len() > 1024
        || samples
            .iter()
            .flatten()
            .any(|u| !u.is_finite() || (!unbounded && !(0. ..=1.).contains(u)))
    {
        return Err(input(
            "Expected at most 1024 finite coordinate pairs, normalized except for two planes",
        ));
    }
    let r = intersect(first, second, o)?;
    if samples.len().saturating_mul(r.components.len()) > 32768 {
        return Err(input(
            "Analytic evaluation exceeds the section sample budget",
        ));
    }
    let mut points = Vec::with_capacity(r.components.len());
    for c in &r.components {
        let mut row = vec![];
        if !matches!(c, AnalyticSsComponent::Empty) {
            for &[u, w] in &samples {
                row.push(c.evaluate_at(u, w)?);
            }
        }
        points.push(row);
    }
    Ok(json!({"report":r,"points":points}))
}
