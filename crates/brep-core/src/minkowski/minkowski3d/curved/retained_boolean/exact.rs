use super::*;
pub(super) fn q(x: f64) -> Q {
    Q::from_float(x).unwrap()
}
pub(super) fn float(x: &Q) -> Result<f64> {
    let f = x
        .to_f64()
        .ok_or_else(|| fail("exact parameter is not representable"))?;
    if Q::from_float(f).as_ref() != Some(x) {
        return Err(fail("exact parameter needs rounding"));
    }
    Ok(f)
}
pub(super) fn clamped(c: &Curve) -> bool {
    !c.periodic
        && c.knots[..=c.degree].iter().all(|&x| x == c.domain()[0])
        && c.knots[c.control_points.len()..]
            .iter()
            .all(|&x| x == c.domain()[1])
}
pub(super) fn line(a: Vec<f64>, b: Vec<f64>) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a, b],
        weights: vec![1.; 2],
        periodic: false,
    }
}
/// Turn a curve into a constant-V tensor strip. The existing exact composition
/// predicate checks ORIGINAL source coefficients at an affine subinterval;
/// rounded knot insertion is never mistaken for a restriction identity.
pub(super) fn restriction(original: &Curve, saved: &Curve, range: [f64; 2]) -> Result<()> {
    let pad = |p: &Vec<f64>| {
        let mut p = p.clone();
        p.resize(3, 0.);
        p
    };
    let surface = crate::Surface {
        degree_u: original.degree,
        degree_v: 1,
        knots_u: original.knots.clone(),
        knots_v: vec![0., 0., 1., 1.],
        control_points: original
            .control_points
            .iter()
            .map(|p| vec![pad(p); 2])
            .collect(),
        weights: original.weights.iter().map(|&w| vec![w; 2]).collect(),
        periodic_u: original.periodic,
        periodic_v: false,
    };
    let mut candidate = saved.clone();
    candidate.control_points = candidate.control_points.iter().map(pad).collect();
    lift(
        &candidate,
        &line(vec![range[0], 0.], vec![range[1], 0.]),
        &surface,
        false,
    )
}
pub(super) fn lift(curve: &Curve, pc: &Curve, s: &crate::Surface, reversed: bool) -> Result<()> {
    use cad_predicates::{BezierIdentity, MAX_WORK};
    let direct = agreement::verify_exact(curve, pc, s, reversed, MAX_WORK)?;
    match direct.as_ref().map(|proof| proof.outcome) {
        Some(BezierIdentity::Equal) => return Ok(()),
        Some(BezierIdentity::Different) => {
            return Err(fail("saved curve is not EXACTLY on the original carrier"));
        }
        _ => {}
    }
    let available = MAX_WORK - direct.map_or(0, |proof| proof.work_used);
    if available > 0 {
        let (reduced, removed, used) =
            nurbs_core::editing::exact_surface_knot_removal::simplify_clamped_axes(s, available)?;
        if removed > 0 && used < available
            && agreement::verify_exact(curve, pc, &reduced, reversed, available - used)?
                .is_some_and(|proof| proof.outcome == BezierIdentity::Equal)
        {
            return Ok(());
        }
    }
    Err(fail("exact saved curve/carrier identity unavailable"))
}
pub(super) fn same(a: &Curve, b: &Curve, reversed: bool) -> Result<()> {
    let d = a.domain();
    restriction(a, b, if reversed { [d[1], d[0]] } else { d })
}
pub(super) fn monotone(c: &Curve, axis: usize, increasing: bool) -> Result<()> {
    if !clamped(c)
        || c.control_points.len() != c.degree + 1
        || !(1..=8).contains(&c.degree)
        || c.weights.iter().any(|&w| w <= 0.)
    {
        return Err(fail(
            "monotone clock needs one positive rational Bernstein span",
        ));
    }
    let w = c.weights.iter().map(|&w| q(w)).collect::<Vec<_>>();
    let n = c
        .control_points
        .iter()
        .zip(&w)
        .map(|(p, w)| q(p[axis]) * w)
        .collect::<Vec<_>>();
    let derivative = |p: &[Q]| {
        p.windows(2)
            .map(|p| integer(c.degree as i64) * (&p[1] - &p[0]))
            .collect::<Vec<_>>()
    };
    let a = sb::multiply(&derivative(&n), &w);
    let b = sb::multiply(&n, &derivative(&w));
    let j = a
        .into_iter()
        .zip(b)
        .map(|(a, b)| if increasing { a - b } else { b - a })
        .collect::<Vec<_>>();
    if j.iter().any(|q| q.is_negative()) || j.iter().all(Zero::is_zero) {
        return Err(fail("rational free-clock derivative sign is unproved"));
    }
    Ok(())
}
pub(super) fn profile(m: &Model, f: usize) -> Result<()> {
    let f = &m.faces[f];
    let loops = std::iter::once(f.outer)
        .chain(f.holes.iter().copied())
        .map(|w| {
            m.loops[w]
                .coedges
                .iter()
                .map(|c| c.pcurve.clone())
                .collect()
        })
        .collect::<Vec<_>>();
    let p = crate::profile_certificate::certify(&loops, 1e-10)?;
    if p.orientation[0] != 1
        || p.nesting_depth[0] != 0
        || p.orientation.iter().skip(1).any(|&x| x != -1)
        || p.nesting_depth.iter().skip(1).any(|&x| x != 1)
    {
        return Err(fail(
            "region is not one positive connected UV domain with holes",
        ));
    }
    Ok(())
}
pub(super) fn owner(m: &Model, f: usize) -> Result<bool> {
    let uses = m
        .shells
        .iter()
        .flat_map(|s| s.faces.iter())
        .filter(|u| u.face == f)
        .collect::<Vec<_>>();
    if uses.len() != 1 {
        return Err(fail("region face has no unique oriented shell use"));
    }
    Ok(uses[0].reversed)
}
pub(super) fn uses(m: &Model, f: usize) -> impl Iterator<Item = &Coedge> {
    std::iter::once(m.faces[f].outer)
        .chain(m.faces[f].holes.iter().copied())
        .flat_map(|w| m.loops[w].coedges.iter())
}
