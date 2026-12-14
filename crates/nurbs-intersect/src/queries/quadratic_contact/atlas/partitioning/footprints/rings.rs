//! Simple polygons with pairwise disjoint, strictly interior holes. Inputs
//! may use either winding. A single repeated closing point is optional.
use super::*;
pub(super) type Point = [Q; 2];
pub(super) type Ring = Vec<Point>;

pub(super) fn edges(r: &Ring) -> impl Iterator<Item = (&Point, &Point)> {
    r.iter().zip(r.iter().cycle().skip(1))
}

fn orient(a: &Point, b: &Point, c: &Point) -> Q {
    (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0])
}
fn within(a: &Point, b: &Point, c: &Point) -> bool {
    (0..2).all(|i| c[i] >= *(&a[i]).min(&b[i]) && c[i] <= *(&a[i]).max(&b[i]))
}
fn intersect(a: &Point, b: &Point, c: &Point, d: &Point) -> bool {
    if (0..2)
        .any(|i| (&a[i]).max(&b[i]) < (&c[i]).min(&d[i]) || (&c[i]).max(&d[i]) < (&a[i]).min(&b[i]))
    {
        return false;
    }
    let across = |a, b, c, d| !(orient(a, b, c) * orient(a, b, d)).is_positive();
    across(a, b, c, d) && across(c, d, a, b)
}

pub(super) fn inside(r: &Ring, p: &Point) -> Option<bool> {
    let mut in_ring = false;
    for (a, b) in edges(r) {
        let side = orient(a, b, p);
        if side.is_zero() && within(a, b, p) {
            return None;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && side.is_positive() == (b[1] > a[1]) {
            in_ring = !in_ring;
        }
    }
    Some(in_ring)
}

fn simple(r: &Ring) -> bool {
    let n = r.len();
    if n < 3 {
        return false;
    }
    for (i, (a, b)) in edges(r).enumerate() {
        let c = &r[(i + 2) % n];
        if a == b || orient(a, b, c).is_zero() && (within(a, b, c) || within(b, c, a)) {
            return false;
        }
        for (j, (c, d)) in edges(r).enumerate().skip(i + 2) {
            if !(i == 0 && j == n - 1) && intersect(a, b, c, d) {
                return false;
            }
        }
    }
    true
}
pub(super) fn validate(rings: &[Ring]) -> Option<()> {
    for (i, r) in rings.iter().enumerate() {
        if !simple(r) {
            return None;
        }
        for (j, prior) in rings[..i].iter().enumerate() {
            if edges(r).any(|(a, b)| edges(prior).any(|(c, d)| intersect(a, b, c, d)))
                || inside(prior, &r[0])? != (j == 0)
                || inside(r, &prior[0])?
            {
                return None;
            }
        }
    }
    Some(())
}
