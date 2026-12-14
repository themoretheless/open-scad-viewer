//! Direct edits of analytic carriers. A quadrant is a parameterization
//! boundary, so selecting a support acts on all of its regular patches.
//! Topology IDs, knot vectors and weights survive the edit. A change in
//! sleeve wall thickness also changes the trim on its two end planes.
use super::*;
use crate::analytic_features::recognize_analytic_tube;
use crate::intersections::{
    recognize_cone, recognize_cylinder, recognize_torus, sphere_sphere::recognize_any,
};
use std::f64::consts::PI;

mod axial;
mod ring;

type V = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CarrierChange {
    /// Translate an entire sphere or torus, move a plane by the normal
    /// projection of its displacement, or shift a cone along its axis.
    Translate {
        vector_mm: V,
    },
    /// Positive along the outward unit normal. The end planes are fixed
    /// when the sloping support is offset.
    Offset {
        distance_mm: f64,
    },
    /// Replace a cylindrical/conical side between the same two stations.
    /// A collapsed pole must remain a pole.
    Frustum {
        radii_mm: [f64; 2],
    },
    /// Set the two cylindrical supports of an annular solid.
    Tube {
        outer_mm: f64,
        inner_mm: f64,
    },
    Sphere {
        radius_mm: f64,
    },
    Torus {
        major_mm: f64,
        minor_mm: f64,
    },
    /// Replace a cap by the parallel plane passing through this point.
    Cap {
        point_mm: V,
    },
}

#[derive(Clone, Debug)]
pub struct CarrierEditReport {
    pub model: Model,
    pub face: usize,
    pub carrier: &'static str,
    pub driven_faces: Vec<usize>,
    pub adjacent_faces: Vec<usize>,
    pub old_radii_mm: Vec<f64>,
    pub new_radii_mm: Vec<f64>,
    pub shift_mm: V,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub support_error_mm: f64,
    pub audit: SolidAuditCertificate,
}

fn reject(msg: impl Into<String>) -> Error {
    error("BREP_CARRIER_EDIT_REFUSED", msg)
}
fn check_range(v: f64) -> bool {
    v.is_finite() && v.abs() <= 1e6
}

struct Change {
    kind: &'static str,
    driven: Vec<usize>,
    radii: [Vec<f64>; 2],
    volume: [f64; 2],
    shift: V,
    error: f64,
}

fn map_controls(model: &mut Model, f: impl Fn(V) -> Result<V>) -> Result<()> {
    for v in &mut model.vertices {
        v.point = f(v.point)?;
    }
    let map = |p: &mut Vec<f64>| -> Result<()> {
        let old: V = p
            .as_slice()
            .try_into()
            .map_err(|_| reject("Expected three spatial coordinates"))?;
        p.copy_from_slice(&f(old)?);
        Ok(())
    };
    for edge in &mut model.edges {
        for p in &mut edge.curve.control_points {
            map(p)?
        }
    }
    for face in &mut model.faces {
        for p in face.surface.control_points.iter_mut().flatten() {
            map(p)?
        }
    }
    Ok(())
}

fn sphere(out: &mut Model, center: V, radius: f64, action: CarrierChange) -> Result<Change> {
    let (r, shift) = match action {
        CarrierChange::Sphere { radius_mm } => (radius_mm, [0.; 3]),
        CarrierChange::Offset { distance_mm } => (radius + distance_mm, [0.; 3]),
        CarrierChange::Translate { vector_mm } => (radius, vector_mm),
        _ => return Err(reject("Use a spherical replacement for this support")),
    };
    if !check_range(r) || r <= 8. * out.tolerance_mm {
        return Err(reject("The sphere would collapse"));
    }
    let to = add(center, shift);
    map_controls(out, |p| Ok(add(to, mul(sub(p, center), r / radius))))?;
    let after = recognize_any(out)?
        .ok_or_else(|| reject("Could not recover the edited spherical support"))?;
    let err = after
        .error
        .max(dist(to, after.center))
        .max((after.radius - r).abs());
    Ok(Change {
        kind: "sphere",
        driven: (0..out.faces.len()).collect(),
        radii: [vec![radius], vec![r]],
        volume: [radius, r].map(|x| 4. * PI * x * x * x / 3.),
        shift,
        error: err,
    })
}

/// Edit the carrier, check its new complete control net and require the
/// actual oriented solid to match the analytic volume before publishing.
pub fn edit_carrier(
    source: &Model,
    face: usize,
    action: CarrierChange,
    max_cells: usize,
) -> Result<CarrierEditReport> {
    if !(1..=1_000_000).contains(&max_cells)
        || source.bodies.len() != 1
        || source.shells.len() != 1
        || face >= source.faces.len()
    {
        return Err(reject(
            "Select a named face on a single solid with one shell and bounded work",
        ));
    }
    let valid = match action {
        CarrierChange::Translate { vector_mm: v } => {
            v.into_iter().all(check_range) && norm(v) > source.tolerance_mm
        }
        CarrierChange::Cap { point_mm: v } => v.into_iter().all(check_range),
        CarrierChange::Offset { distance_mm: d } => check_range(d) && d.abs() > source.tolerance_mm,
        CarrierChange::Frustum { radii_mm: r } => r.into_iter().all(check_range),
        CarrierChange::Sphere { radius_mm: r } => check_range(r),
        CarrierChange::Tube { outer_mm, inner_mm } => {
            check_range(outer_mm) && check_range(inner_mm)
        }
        CarrierChange::Torus {
            major_mm: a,
            minor_mm: b,
        } => check_range(a) && check_range(b),
    };
    if !valid {
        return Err(reject("Use finite resolvable carrier parameters"));
    }
    source.validate_continuous(max_cells)?;
    if !source.persistent_naming_complete() {
        return Err(reject("The carrier is missing topology identities"));
    }
    let mut model = source.clone();
    let (initial, mut result) = if let Some(profile) = axial::Profile::from_model(source)? {
        (profile.error, profile.apply(&mut model, face, action)?)
    } else if let Some(s) = recognize_any(source)? {
        (s.error, sphere(&mut model, s.center, s.radius, action)?)
    } else if let Some(t) = recognize_torus(source)? {
        (t.error, ring::apply(&mut model, &t, action)?)
    } else {
        return Err(reject(
            "Expected a complete analytic support with matching cap rims",
        ));
    };
    let support_error_mm = initial.max(result.error);
    if !support_error_mm.is_finite() || support_error_mm > source.tolerance_mm {
        return Err(reject("Carrier recovery exceeds the original tolerance"));
    }
    result.driven.sort_unstable();
    let adjacent_faces = (0..model.faces.len())
        .filter(|i| {
            !result.driven.contains(i)
                && (source.faces[*i] != model.faces[*i]
                    || std::iter::once(&source.faces[*i].outer)
                        .chain(&source.faces[*i].holes)
                        .any(|&w| source.loops[w] != model.loops[w]))
        })
        .collect();
    model.refresh_change_set(&[source]);
    model.validate_continuous(max_cells)?;
    let audit = crate::solid_audit::audit_solid(&model)?;
    if !audit.ok || audit.body_count != 1 || audit.shell_count != 1 {
        return Err(reject("The new carrier did not pass the solid audit"));
    }
    let volumes = [volume_of(source)?, volume_of(&model)?];
    for (actual, expected) in volumes.into_iter().zip(result.volume) {
        if !actual.is_finite()
            || !expected.is_finite()
            || expected <= 0.
            || actual <= 0.
            || (actual - expected).abs() > 1e-6 * expected.max(1.)
        {
            return Err(reject(format!(
                "Edited volume {actual} disagrees with the support integral {expected}"
            )));
        }
    }
    Ok(CarrierEditReport {
        model,
        face,
        carrier: result.kind,
        driven_faces: result.driven,
        adjacent_faces,
        old_radii_mm: result.radii[0].clone(),
        new_radii_mm: result.radii[1].clone(),
        shift_mm: result.shift,
        volume_before_mm3: volumes[0],
        volume_after_mm3: volumes[1],
        support_error_mm,
        audit,
    })
}

/// Slide an infinite plane by a displacement, re-trimming its planar
/// neighbours. A tangential component changes no plane coordinate.
pub fn move_support(
    source: &Model,
    face: usize,
    vector_mm: V,
    budget: &Budget,
) -> Result<MoveFaceReport> {
    source.validate_structural()?;
    let plane = face_plane_fit(source, face)?;
    let displacement = dot(vector_mm, plane.normal);
    if !vector_mm.into_iter().all(check_range)
        || !displacement.is_finite()
        || displacement.abs() <= source.tolerance_mm
    {
        return Err(reject(
            "The displacement is invalid or tangent to the selected plane",
        ));
    }
    move_face(source, face, plane.normal, displacement, budget)
}
