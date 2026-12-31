//! Small cells at an edge or a point that two faces are known to share.
use super::*;
use crate::boolean::trimmed_boolean::contacts::nearest;

/// Whether a narrow strip of a surface follows a known edge from end to end. Both surfaces
/// hold the edge, so between them only the width of the strip counts, not its length.
fn beside(strip: &Patch, other: &Patch, common: &[&Curve], height: f64) -> Result<bool> {
    let [u, v] = strip.sides();
    let wide = u.min(v);
    if common.is_empty()
        || wide > 2e-3 * strip.root.min(other.root)
        || wide * (strip.spread() + other.spread()).min(1.) > height
    {
        return Ok(false);
    }
    let along = [0., 0.25, 0.5, 0.75, 1.].map(|t| if u < v { [0.5, t] } else { [t, 0.5] });
    for curve in common {
        let mut follows = true;
        for at in along {
            follows = follows && nearest(curve, strip.inner(at))?.1 <= 2. * wide;
        }
        if follows {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a small cell lies at an edge or at a point of contact that both faces know
/// already and is too flat to hide a section of its own that rises over `height`.
pub(super) fn known(
    (p, q): (&Patch, &Patch),
    (common, touches): (&[&Curve], &[V3]),
    height: f64,
) -> Result<bool> {
    if beside(p, q, common, height)? || beside(q, p, common, height)? {
        return Ok(true);
    }
    if resting(p, q, touches, height) || resting(q, p, touches, height) {
        return Ok(true);
    }
    let size = p.size().max(q.size());
    if (common.is_empty() && touches.is_empty())
        || size > 2e-3 * p.root.min(q.root)
        || size * (p.spread() + q.spread()).min(1.) > height
    {
        return Ok(false);
    }
    let at = common_middle(&p.hull, &q.hull);
    let reach = 2. * (p.size() + q.size());
    if touches.iter().any(|t| dist(*t, at) <= reach) {
        return Ok(true);
    }
    for curve in common {
        if nearest(curve, at)?.1 <= reach {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a piece stands on one side of a flat one and reaches it at a known point only.
fn resting(p: &Patch, flat: &Patch, touches: &[V3], height: f64) -> bool {
    let Some(n) = flat
        .normal
        .filter(|n| n.spread < 1e-9 && !touches.is_empty())
    else {
        return false;
    };
    let near = 1e-4 * height;
    let up = |q: &V3| dot(n.axis, sub(*q, flat.hull[0]));
    let [low, high] = (p.hull.iter().map(up)).fold([0f64; 2], |[a, b], h| [a.min(h), b.max(h)]);
    (low >= -near || high <= near)
        && (p.hull.iter().filter(|q| up(q).abs() <= near))
            .all(|q| touches.iter().any(|t| dist(*q, *t) <= near))
}
