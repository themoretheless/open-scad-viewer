//! A split is a replacement that conserves the filled UV domain. Compare the
//! directed line chains exactly, even if a rim is subdivided in only one input.
use super::*;
use crate::same_surface_uv_boolean::{exact_rings, face_regions};
use num_rational::BigRational as Q;
type Events = BTreeMap<(bool, Q, Q, Q), i32>;

fn accumulate(events: &mut Events, regions: &[UvRegion], sign: i32, tol: f64) -> Result<()> {
    for region in regions {
        let exact = exact_rings(std::slice::from_ref(region))?;
        // Each summand must be the characteristic function of a simple domain,
        // otherwise negative winding could hide an overlap elsewhere.
        let mut rings = vec![];
        for (ring, points) in exact
            .iter()
            .zip(std::iter::once(&region.outer).chain(&region.holes))
        {
            if points.len() < 3 {
                return Err(refused("A partition loop needs at least three points"));
            }
            let mut curves = vec![];
            for (i, (a, b)) in ring.iter().zip(ring.iter().cycle().skip(1)).enumerate() {
                let k = usize::from(a[0] == b[0]);
                let slope = (&b[1 - k] - &a[1 - k]) / (&b[k] - &a[k]);
                let intercept = &a[1 - k] - &slope * &a[k];
                let key = |p: &[Q; 2]| (k == 1, slope.clone(), intercept.clone(), p[k].clone());
                *events.entry(key(a)).or_default() += sign;
                *events.entry(key(b)).or_default() -= sign;
                curves.push(crate::line(
                    points[i].to_vec(),
                    points[(i + 1) % points.len()].to_vec(),
                ));
            }
            rings.push(curves);
        }
        let proof = crate::profile_certificate::certify(&rings, tol)?;
        if proof
            .nesting_depth
            .iter()
            .enumerate()
            .any(|(i, &depth)| depth != usize::from(i != 0))
        {
            return Err(refused(
                "A partition needs one outer loop with disjoint interior holes",
            ));
        }
    }
    Ok(())
}

/// Replace a retained polygonal UV face with two or more material-left
/// regions, proving both complete coverage and absence of double coverage.
pub fn partition_face(
    source: &Model,
    face: usize,
    regions: &[UvRegion],
    limits: SameSurfaceUvLimits,
) -> Result<Model> {
    validate_staged(source)?;
    let f = source
        .faces
        .get(face)
        .ok_or_else(|| refused("Unknown partition face"))?;
    if !(2..=64).contains(&regions.len()) {
        return Err(refused("Select 2 to 64 partition regions"));
    }
    let original = face_regions(source, f)?;
    // The original directed segments must close exactly. face_regions
    // publishes the starts, so explicitly check the ends before summing.
    for &w in std::iter::once(&f.outer).chain(&f.holes) {
        let coedges = &source.loops[w].coedges;
        for (a, b) in coedges.iter().zip(coedges.iter().cycle().skip(1)) {
            if a.pcurve.control_points[1] != b.pcurve.control_points[0] {
                return Err(refused("Partition requires a closed source UV chain"));
            }
        }
    }
    let n = original
        .iter()
        .chain(regions)
        .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
        .map(Vec::len)
        .sum::<usize>();
    if !limits.tolerance_uv.is_finite()
        || limits.tolerance_uv <= 0.
        || n > limits.max_segments.min(8192)
        || (n as u64).saturating_pow(2) > limits.max_work.min(cad_predicates::MAX_WORK)
    {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Insufficient UV partition allowance",
        ));
    }
    let mut events = Events::new();
    accumulate(&mut events, &original, -1, limits.tolerance_uv)?;
    accumulate(&mut events, regions, 1, limits.tolerance_uv)?;
    // Zero endpoint difference on each supporting line gives zero signed
    // multiplicity on every open interval. Off the boundary the total
    // winding is identical to the original everywhere.
    if events.values().any(|&v| v != 0) {
        return Err(refused(
            "UV partition leaves a gap, overlap or changed boundary",
        ));
    }
    replace_face_with_uv_regions(source, face, regions, limits)
}
