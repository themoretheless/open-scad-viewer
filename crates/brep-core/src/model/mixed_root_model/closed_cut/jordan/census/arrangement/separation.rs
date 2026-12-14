//! Proofs that two closed contours of one carrier face cannot meet.
//!
//! A point sample decides nesting only for contours proved apart, so every pair riding
//! distinct original surface pairs needs one of the two routes here before a parent forest
//! is built. Disjoint certified carrier-UV enclosures settle a pair cheaply and need nothing
//! beyond the enclosure each root edge already carries; the shared-vertex census is the
//! general route and also names the crossings the joint arrangement needs. A pair that
//! neither route separates stays a refusal, so an undetected crossing can never collapse a
//! face subdivision into a nesting chain.
use super::*;

/// Certified contact census of contours riding distinct original surface pairs.
/// Two components of one surface pair's intersection cannot meet, so only distinct pairs
/// are censused; disjoint carrier enclosures settle a pair without any census, and an
/// empty census proves those contours stay apart. Either proof is what lets a point sample
/// decide nesting, so a pair whose separation neither route can supply stays a refusal
/// instead of being silently folded into a parent forest.
pub(super) fn contour_contacts(
    cuts: &[(&ClosedCutCandidate, usize)],
    limits: CensusArrangementLimits,
) -> Result<Option<ss::WireCrossingReport>> {
    for i in 0..cuts.len() {
        for &other in &cuts[i + 1..] {
            if let Some(report) = pair_separation(cuts[i], other, limits)? {
                return Ok(Some(report));
            }
        }
    }
    Ok(None)
}

/// Settle a single contour pair without assuming the kernel can census it. Same-surface-pair
/// and disjoint carrier enclosures prove the pair apart on their own; only a pair neither
/// route settles needs the shared-vertex census, and a census that cannot certify the pair
/// stays a named refusal rather than an assumed separation. `Ok(None)` means the pair cannot
/// meet, `Ok(Some(report))` names where it does.
pub(super) fn pair_separation(
    first: (&ClosedCutCandidate, usize),
    second: (&ClosedCutCandidate, usize),
    limits: CensusArrangementLimits,
) -> Result<Option<ss::WireCrossingReport>> {
    if rides_one_pair(&first.0.wire, &second.0.wire) {
        return Ok(None);
    }
    if first.1 == second.1 && enclosures_apart(first, second, limits)? {
        return Ok(None);
    }
    let report = ss::certify_wire_crossings(&first.0.wire, &second.0.wire, limits.crossings)
        .map_err(|error| {
            unproved(&format!(
                "Face contour separation is unproved: {}",
                error.message
            ))
        })?;
    Ok((!report.crossings().is_empty()).then_some(report))
}

/// True when both contours are components of the same original surface pair.
pub(super) fn rides_one_pair(
    first: &ss::OriginalSsRootWire,
    second: &ss::OriginalSsRootWire,
) -> bool {
    let pair = |wire: &ss::OriginalSsRootWire| {
        let source = wire.edges()[0].curve().source();
        (source.first().clone(), source.second().clone())
    };
    let (a, b) = pair(first);
    let (c, d) = pair(second);
    (a == c && b == d) || (a == d && b == c)
}

/// Carrier-UV enclosure of one whole contour, widened one unit in the last place per axis so
/// the gap test below survives any rounding inside the certified enclosure itself.
fn carrier_enclosure(
    cut: &ClosedCutCandidate,
    support: usize,
    limits: CensusArrangementLimits,
) -> Result<[[f64; 2]; 2]> {
    let mut held: Option<[[f64; 2]; 2]> = None;
    for edge in cut.wire.edges() {
        let bound = edge.enclose(limits.geometry)?;
        let piece = std::array::from_fn(|axis| {
            [
                bound.uv[2 * support + axis][0].next_down(),
                bound.uv[2 * support + axis][1].next_up(),
            ]
        });
        held = Some(match held {
            None => piece,
            Some(mut old) => {
                for axis in 0..2 {
                    old[axis][0] = old[axis][0].min(piece[axis][0]);
                    old[axis][1] = old[axis][1].max(piece[axis][1]);
                }
                old
            }
        });
    }
    held.ok_or_else(|| unproved("Closed contour has no carrier enclosure"))
}

/// True when a strict gap separates the two contours along some carrier axis, which proves
/// they cannot meet without any shared-vertex census.
fn enclosures_apart(
    first: (&ClosedCutCandidate, usize),
    second: (&ClosedCutCandidate, usize),
    limits: CensusArrangementLimits,
) -> Result<bool> {
    let a = carrier_enclosure(first.0, first.1, limits)?;
    let b = carrier_enclosure(second.0, second.1, limits)?;
    Ok((0..2).any(|axis| a[axis][1] < b[axis][0] || b[axis][1] < a[axis][0]))
}
