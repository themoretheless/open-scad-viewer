//! Conservative routing for face pairs, with recognition cached per operand.
use super::*;
use crate::boolean_robustness::{CarrierBand, preclassify_with_band};
use std::cell::OnceCell;

type RecognitionCache = OnceCell<Option<Recognition>>;

fn cached(slot: &RecognitionCache, s: &Surface, tol: f64) -> Result<Option<Recognition>> {
    if let Some(r) = slot.get() {
        return Ok(*r);
    }
    let r = recognize(s, tol)?;
    Ok(*slot.get_or_init(|| r))
}

/// Classify whether two faces share a carrier, before any marching.
pub fn classify_carrier_coincidence(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
) -> Result<CarrierCoincidence> {
    classify(a, face_a, b, face_b, &OnceCell::new(), &OnceCell::new())
}
fn classify(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
    ca: &RecognitionCache,
    cb: &RecognitionCache,
) -> Result<CarrierCoincidence> {
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    let (class, band) = preclassify_with_band(a, face_a, b, face_b)?;
    let different_senses = face_use_reversed(a, face_a) != face_use_reversed(b, face_b);
    match class {
        CoincidentFaceClass::IdenticalCarrier => {
            return Ok(CarrierCoincidence::Coincident {
                kind: CarrierKind::SameNurbs,
                opposite_normals: different_senses,
                deviation_mm: 0.,
            });
        }
        CoincidentFaceClass::EquivalentNurbs(map) => {
            return Ok(CarrierCoincidence::Coincident {
                kind: CarrierKind::SameNurbs,
                opposite_normals: map.opposite_normals ^ different_senses,
                deviation_mm: 0.,
            });
        }
        CoincidentFaceClass::CoincidentPlane { opposite_normals } => {
            return Ok(CarrierCoincidence::Coincident {
                kind: CarrierKind::Plane,
                opposite_normals: opposite_normals ^ different_senses,
                deviation_mm: match band {
                    CarrierBand::Plane(d) => d,
                    _ => return Err(unsupported("Missing planar bound")),
                },
            });
        }
        CoincidentFaceClass::CoincidentCylinder {
            opposite_normals,
            max_deviation_mm,
        } => {
            return Ok(CarrierCoincidence::Coincident {
                kind: CarrierKind::Cylinder,
                opposite_normals: opposite_normals ^ different_senses,
                deviation_mm: max_deviation_mm,
            });
        }
        CoincidentFaceClass::NearCoincident => {
            let (kind, deviation_mm) = match band {
                CarrierBand::Plane(d) => (CarrierKind::Plane, d),
                CarrierBand::Cylinder(d) => (CarrierKind::Cylinder, d),
                CarrierBand::Unmeasured => return Err(unsupported("Missing coincidence band")),
            };
            return Ok(CarrierCoincidence::NearCoincident { kind, deviation_mm });
        }
        CoincidentFaceClass::NonCoincident => {}
    }
    let (sa, sb) = (&a.faces[face_a].surface, &b.faces[face_b].surface);
    let (Some(ra), Some(rb)) = (cached(ca, sa, tolerance)?, cached(cb, sb, tolerance)?) else {
        return Ok(CarrierCoincidence::Distinct);
    };
    let (la, ha) = surface_box(sa);
    let (lb, hb) = surface_box(sb);
    let size = norm(sub(ha, la)).max(norm(sub(hb, lb))).max(1.);
    let Some(mismatch) = primitive_mismatch(&ra.primitive, &rb.primitive, size) else {
        return Ok(CarrierCoincidence::Distinct);
    };
    // Parameter proximity only proposes an analytic carrier. Recheck both
    // original surfaces against the OTHER primitive, so a small axis tilt
    // over a long patch cannot masquerade as a zero separation.
    if !mismatch.is_finite() || mismatch > tolerance * 4. {
        return Ok(CarrierCoincidence::Distinct);
    }
    let (Some(da), Some(db)) = (
        certify_primitive(sa, &rb.primitive)?,
        certify_primitive(sb, &ra.primitive)?,
    ) else {
        return Ok(CarrierCoincidence::Distinct);
    };
    let deviation = (da + rb.distance_upper)
        .max(db + ra.distance_upper)
        .max(mismatch);
    let kind = kind_of(&ra.primitive);
    if !deviation.is_finite() || deviation > tolerance * 4. {
        return Ok(CarrierCoincidence::Distinct);
    }
    if deviation > tolerance {
        return Ok(CarrierCoincidence::NearCoincident {
            kind,
            deviation_mm: deviation,
        });
    }
    let (Some((pa, na)), Some((pb, nb))) = (sample_point_normal(sa), sample_point_normal(sb))
    else {
        return Ok(CarrierCoincidence::Distinct);
    };
    let h = (size * 1e-6).max(1e-9);
    // Material side: surface normal combined with the shell face sense.
    let side =
        |p, n, reversed: bool| (dot(implicit_gradient(&ra.primitive, p, h), n) >= 0.) != reversed;
    Ok(CarrierCoincidence::Coincident {
        kind,
        opposite_normals: side(pa, na, face_use_reversed(a, face_a))
            != side(pb, nb, face_use_reversed(b, face_b)),
        deviation_mm: deviation,
    })
}

/// Face pairs of two operands partitioned before SSI marching.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FacePairRouting {
    /// Same-carrier pairs, resolved by 2D CSG on the shared carrier.
    pub coincident: Vec<(usize, usize, CarrierCoincidence)>,
    /// Pairs inside the arbitration band. They are never marched.
    pub near_coincident: Vec<(usize, usize, CarrierCoincidence)>,
    /// Remaining box-overlapping pairs that need surface/surface marching.
    pub marching: Vec<(usize, usize)>,
}

pub(crate) fn hulls_overlap(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3]), margin: f64) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] + margin && b.0[k] <= a.1[k] + margin)
}

/// Route every box-overlapping face pair of `a` and `b`.
pub fn route_face_pairs(a: &Model, b: &Model) -> Result<FacePairRouting> {
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    // A broad-phase rejection is valid only for positive rational weights.
    for face in a.faces.iter().chain(&b.faces) {
        face.surface.validate()?;
    }
    let ac = vec![RecognitionCache::new(); a.faces.len()];
    let bc = vec![RecognitionCache::new(); b.faces.len()];
    let boxes = |m: &Model| -> Vec<_> { m.faces.iter().map(|f| surface_box(&f.surface)).collect() };
    let (ba, bb) = (boxes(a), boxes(b));
    let mut routing = FacePairRouting::default();
    for (i, (la, ha)) in ba.iter().enumerate() {
        for (j, (lb, hb)) in bb.iter().enumerate() {
            if !hulls_overlap((*la, *ha), (*lb, *hb), 4. * tolerance) {
                continue;
            }
            match classify(a, i, b, j, &ac[i], &bc[j])? {
                c @ CarrierCoincidence::Coincident { .. } => routing.coincident.push((i, j, c)),
                c @ CarrierCoincidence::NearCoincident { .. } => {
                    routing.near_coincident.push((i, j, c))
                }
                CarrierCoincidence::Distinct => routing.marching.push((i, j)),
            }
        }
    }
    Ok(routing)
}
