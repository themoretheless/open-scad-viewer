//! A canonical ring torus uses a tensor product of two rational quarter
//! circles. On a tangent-intersection pole the radial basis has components
//! (+/-1,+/-1), so normalizing that direction would distort the carrier.
use super::*;
use crate::intersections::CanonicalTorus;

pub(super) fn apply(out: &mut Model, t: &CanonicalTorus, action: CarrierChange) -> Result<Change> {
    let (major, minor, shift) = match action {
        CarrierChange::Torus { major_mm, minor_mm } => (major_mm, minor_mm, [0.; 3]),
        CarrierChange::Offset { distance_mm } => (t.major, t.minor + distance_mm, [0.; 3]),
        CarrierChange::Translate { vector_mm } => (t.major, t.minor, vector_mm),
        _ => return Err(reject("Use a toroidal replacement for a ring torus")),
    };
    let tol = out.tolerance_mm;
    if minor <= 8. * tol || minor + 8. * tol >= major || !check_range(major + minor) {
        return Err(reject(
            "The toroidal offset would collapse or self-intersect",
        ));
    }
    let center = add(t.center, shift);
    let scale = minor / t.minor;
    let delta = major - scale * t.major;
    map_controls(out, |p| {
        let d = sub(p, t.center);
        if delta == 0. {
            return Ok(add(center, mul(d, scale)));
        }
        let mut basis = [0.; 3];
        let mut r = 0.;
        for dir in t.frame {
            let a = dot(d, dir);
            if a.abs() <= tol {
                continue;
            }
            if r != 0. && (r - a.abs()).abs() > tol {
                return Err(reject("Ambiguous azimuth for a torus pole"));
            }
            basis = add(basis, mul(dir, a.signum()));
            r = a.abs();
        }
        if ![t.major - t.minor, t.major, t.major + t.minor]
            .iter()
            .any(|x| (r - x).abs() <= tol)
        {
            return Err(reject("Unrecognized toroidal edge control"));
        }
        Ok(add(center, add(mul(d, scale), mul(basis, delta))))
    })?;
    let fit =
        recognize_torus(out)?.ok_or_else(|| reject("Could not recover the edited ring torus"))?;
    let error = fit
        .error
        .max(dist(center, fit.center))
        .max((major - fit.major).abs())
        .max((minor - fit.minor).abs())
        .max(norm(cross(t.axis, fit.axis)) * major);
    Ok(Change {
        kind: "torus",
        driven: (0..out.faces.len()).collect(),
        radii: [vec![t.major, t.minor], vec![major, minor]],
        volume: [[t.major, t.minor], [major, minor]].map(|[a, b]| 2. * PI * PI * a * b * b),
        shift,
        error,
    })
}
