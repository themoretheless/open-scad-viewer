//! One exact arrangement for sheet and profile operations. Keep original
//! corners and shared cut vertices. Narrow coordinates only after the two
//! one-sided winding numbers selected each directed edge.
use super::*;
type Published = Vec<Vec<Vec<[f64; 2]>>>;

fn budget_error() -> Error {
    Error::new(
        "BREP_RESOURCE_LIMIT",
        "Exact UV arrangement exceeded the segment or work budget",
    )
}

fn publish(x: &Q, tolerance: &Q) -> Result<(f64, Q)> {
    let f = x
        .to_f64()
        .filter(|t| t.is_finite())
        .ok_or_else(|| refused("UV result exceeds binary64 range"))?;
    let q = Q::from_float(f).ok_or_else(|| refused("Invalid rounded UV vertex"))?;
    if (&q - x).abs() > *tolerance {
        return Err(refused(
            "UV rounding exceeds the supplied parameter tolerance",
        ));
    }
    Ok((f, q))
}

/// Check that rounding preserves edge contacts, contour orientation, and the
/// owning outer loop of every hole. Failed checks never publish a partial set.
pub(crate) fn select_uv_rings(
    sets: [Vec<Vec<[Q; 2]>>; 2],
    material: &dyn Fn(bool, bool) -> bool,
    max_segments: usize,
    max_work: u64,
    tolerance: f64,
) -> Result<(Published, u64)> {
    let eps = Q::from_float(tolerance)
        .filter(|e| e.is_positive())
        .ok_or_else(|| refused("Expected a positive finite UV tolerance"))?;
    let n: usize = sets.iter().flatten().map(Vec::len).sum();
    if n > max_segments.min(MAX_ATOMIC_EDGES) {
        return Err(budget_error());
    }
    let (exact, work) = arrange_with_limits(
        &sets,
        &|w| material(w[0] > 0, w[1] > 0),
        max_segments,
        Some(usize::try_from(max_work).unwrap_or(usize::MAX)),
    )?;
    let count: usize = exact.iter().map(Vec::len).sum();
    let total = (work as u64).saturating_add((count as u64).saturating_mul(count as u64));
    if count > max_segments || total > max_work {
        return Err(budget_error());
    }
    let mut rounded = Rings::new();
    let mut values = Vec::with_capacity(exact.len());
    for ring in &exact {
        let mut restored = Vec::with_capacity(ring.len());
        let mut points = Vec::with_capacity(ring.len());
        for [u, v] in ring {
            let (x, p) = publish(u, &eps)?;
            let (y, q) = publish(v, &eps)?;
            restored.push([p, q]);
            points.push([x, y]);
        }
        if area(ring).signum() != area(&restored).signum() {
            return Err(refused("UV rounding changes boundary winding"));
        }
        rounded.push(restored);
        values.push(points);
    }
    let owners = groups(&exact)?;
    if exact != rounded {
        check_rounding(&exact, &rounded)?;
        if groups(&rounded)? != owners {
            return Err(refused("UV rounding changes hole ownership"));
        }
    }
    let result = owners
        .into_iter()
        .map(|g| {
            g.into_iter()
                .map(|i| std::mem::take(&mut values[i]))
                .collect()
        })
        .collect();
    Ok((result, total))
}
