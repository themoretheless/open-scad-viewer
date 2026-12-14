//! Separation of solid ring tori, including linked, tilted rings whose
//! convex hulls necessarily overlap. The fitted frame only proposes an
//! enclosing tube. Test the actual homogeneous patch coefficients.
//!
//! For an invertible affine frame M the exterior of an ordinary solid
//! ring torus is connected and unbounded. If the whole boundary of A is
//! strictly in the tube, this exterior cannot contain material of A.
//! Prove that the boundary of B is outside a slightly larger tube, then
//! repeat with A and B exchanged to exclude either nesting direction.
//! For bounded regular solids an interior overlap would put a boundary
//! point of at least one solid inside the other.

use super::{Bern2, CanonicalTorus, Model, Options, Result, recognize_torus, torus_on_patch};

struct Work {
    exhausted: bool,
    cells: usize,
    depth: usize,
    limit: usize,
}
impl Work {
    fn signed(&mut self, patch: &Bern2, inside: bool, depth: usize) -> Result<bool> {
        if self.cells >= self.limit {
            self.exhausted = true;
            return Ok(false);
        }
        self.cells += 1;
        let (lo, hi) = patch.hull();
        if !lo.is_finite() || !hi.is_finite() {
            return Ok(false);
        }
        if if inside { hi < 0. } else { lo > 0. } {
            return Ok(true);
        }
        let (n, m) = patch.degree();
        // A tensor corner is itself a point on the patch. If its sign is
        // wrong or undecidable subdivision cannot repair its enclosure.
        if depth >= self.depth
            || [0, n].into_iter().any(|i| {
                [0, m].into_iter().any(|j| {
                    let c = patch.0[i][j];
                    if inside { c.hi >= 0. } else { c.lo <= 0. }
                })
            })
        {
            return Ok(false);
        }
        let (a, b) = patch.halves(depth % 2, 0.5)?;
        Ok(self.signed(&a, inside, depth + 1)? && self.signed(&b, inside, depth + 1)?)
    }
}

// The frame need not be exactly orthonormal. An interval determinant
// excludes singular maps. The largest absolute row sum of the Gram
// matrix encloses the square of its Euclidean operator norm.
fn frame_norm(t: &CanonicalTorus) -> Result<Option<f64>> {
    use nurbs_core::interval_eval::Interval;
    let rows = [t.frame[0], t.frame[1], t.axis];
    if rows
        .iter()
        .flatten()
        .any(|x| !x.is_finite() || x.abs() > 1.25)
    {
        return Ok(None);
    }
    let [a, b, c] = rows.map(|r| r.map(Interval::point));
    let mut det = Interval::point(0.);
    for i in 0..3 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        det = det.add(a[i].mul(b[j].mul(c[k])?.sub(b[k].mul(c[j])?)?)?)?;
    }
    if det.lo <= 0. && det.hi >= 0. {
        return Ok(None);
    }
    let mut upper = 0f64;
    for u in rows {
        let mut row = 0f64;
        for v in rows {
            let d = super::projection(&u, [0.; 3], v)?;
            row = (row + d.lo.abs().max(d.hi.abs())).next_up();
        }
        upper = upper.max(row);
    }
    Ok(Some(upper.sqrt().next_up()))
}

fn outside(a: &Model, b: &Model, t: &CanonicalTorus, gap: f64, work: &mut Work) -> Result<bool> {
    let Some(norm) = frame_norm(t)? else {
        return Ok(false);
    };
    let mut tube = t.clone();
    // In frame coordinates the distance to the major circle is 1-Lipschitz.
    // Keep both test radii below R so the other quartic factor is positive.
    let inner = (t.minor + a.tolerance_mm.max(t.error) * 2.).next_up();
    let outer = (inner + (norm * gap).next_up()).next_up();
    if !(outer < t.major && inner > 0. && outer > inner) {
        return Ok(false);
    }
    for (model, radius, inside) in [(b, outer, false), (a, inner, true)] {
        tube.minor = radius;
        for face in &model.faces {
            if work.cells >= work.limit {
                work.exhausted = true;
                return Ok(false);
            }
            // The caller admits only single-span positive Bezier maps.
            // Testing the whole rectangle also covers any clipped part.
            let poly = torus_on_patch(&tube, &face.surface)?;
            if !work.signed(&poly, inside, 0)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

// Multiplication of the degree 4 implicit with a bicubic patch
// gives bidegree at most 12; all products of binomials used by Bern2
// are exact integer binary64 numbers in this range.
pub(super) fn bezier_supports(model: &Model) -> bool {
    model.faces.iter().all(|f| {
        let s = &f.surface;
        let clamped = |k: &[f64], d: usize, n: usize| {
            n == d + 1
                && d <= 3
                && k.len() == 2 * n
                && k[..n].iter().all(|&x| x == k[0])
                && k[n..].iter().all(|&x| x == k[n])
        };
        !s.periodic_u
            && !s.periodic_v
            && clamped(&s.knots_u, s.degree_u, s.control_points.len())
            && clamped(&s.knots_v, s.degree_v, s.control_points[0].len())
            && s.weights.iter().flatten().all(|&w| w > 0.)
    })
}

// The expanded tube is connected. Once B's entire boundary is excluded,
// one point in the tube outside B proves the whole tube is outside B.
// Any corner of A is in the tube by the preceding whole-support proof.
fn exterior_corner(a: &Model, b: &Model) -> bool {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in b
        .faces
        .iter()
        .flat_map(|f| f.surface.control_points.iter().flatten())
    {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    a.faces.iter().any(|f| {
        let p = &f.surface.control_points[0][0];
        (0..3).any(|k| p[k] < lo[k] || p[k] > hi[k])
    })
}

/// A positive decision needs strict separation of the actual surfaces and
/// independent exclusion of nesting. Exhaustion is never a negative claim.
pub(crate) fn ring_clearance(
    a: &Model,
    b: &Model,
    gap: f64,
    limit: usize,
) -> Result<(bool, usize, bool)> {
    let mut work = Work {
        cells: 0,
        limit,
        depth: 32,
        exhausted: false,
    };
    if [a, b]
        .iter()
        .any(|m| m.bodies.is_empty() || m.shells.iter().any(|s| !s.closed))
        || !bezier_supports(a)
        || !bezier_supports(b)
    {
        return Ok((false, 0, false));
    }
    let mut first_direction = false;
    for (x, y) in [(a, b), (b, a)] {
        if x.faces.len() != 16 {
            continue;
        }
        if let Some(t) = recognize_torus(x)? {
            if outside(x, y, &t, gap, &mut work)? {
                if first_direction || exterior_corner(x, y) {
                    return Ok((true, work.cells, false));
                }
                first_direction = true;
            }
            if work.exhausted {
                break;
            }
        }
    }
    Ok((false, work.cells, work.exhausted))
}

pub(crate) fn separated_known(
    [a, b]: [&Model; 2],
    [ta, tb]: [&CanonicalTorus; 2],
    options: Options,
) -> Result<Option<usize>> {
    let mut work = Work {
        exhausted: false,
        cells: 0,
        limit: options.max_boxes.min(8192),
        depth: options.max_depth.min(32),
    };
    let gap = a
        .tolerance_mm
        .max(b.tolerance_mm)
        .max(options.distance_tolerance);
    if !gap.is_finite() || gap <= 0. || work.limit < 64 {
        return Ok(None);
    }
    Ok(
        (outside(a, b, ta, gap, &mut work)? && outside(b, a, tb, gap, &mut work)?)
            .then_some(work.cells),
    )
}

pub(crate) fn separate_ring_pair(a: &Model, b: &Model) -> Result<bool> {
    if a.faces.len() != 16 && b.faces.len() != 16 {
        return Ok(false);
    }
    let gap = a.tolerance_mm.max(b.tolerance_mm);
    Ok(ring_clearance(a, b, gap, 8192)?.0)
}
