//! Let s0 and s1 be the endpoint square roots and b the middle
//! Bernstein coefficient of S. In barycentric coordinates l,r along x,
//! z² = s0² l² + 2 b l r + s1² r². The two endpoint tangents meet at
//! (l,r,z) proportional to (s1,s0,s0 s1 + b). Scaling by sqrt(2(s0 s1+b))
//! gives the rational quadratic middle control in homogeneous coordinates.
use super::*;
use traces::Lift;

fn power(a: &Q, b: Q, c: &Q) -> Poly {
    trim(vec![a.clone(), int(2) * (&b - a), a + c - int(2) * b])
}
fn root(x: &Q) -> Option<Q> {
    let (lo, hi) = sqrt(x)?;
    if !x.is_zero() && lo.is_zero() {
        return None;
    }
    Some((lo + hi) / int(2))
}
fn rational(b: &Branch, col: &columns::Column, axis: usize) -> Option<[Poly; 3]> {
    let r = b.radical.as_ref()?;
    let x = &col.range;
    let s = equation::bernstein(&polynomial::on_interval(&r.square, x), 2);
    let (u, v) = (col.ends[0].offset(r)?, col.ends[1].offset(r)?);
    let h = &u * &v + &s[1];
    if !h.is_positive() {
        return None;
    }
    let f = root(&(int(2) * &h))?;
    let w = (&u + &v) / &f;
    if w.is_zero() {
        return None;
    }
    let [a, c] = x;
    let mid = (a * &v + c * &u) / &f;
    let m = (value(&b.num, a) * &v + value(&b.num, c) * &u) / &f;
    let y = if r.negative { m - &h / &f } else { m + &h / &f };
    let mut arc = [
        power(a, mid, c),
        power(
            &col.ends[0].ordinate(b)?.value(),
            y,
            &col.ends[1].ordinate(b)?.value(),
        ),
        power(&Q::one(), w, &Q::one()),
    ];
    if axis == 0 {
        arc.swap(0, 1);
    }
    Some(arc)
}
pub(in super::super) fn lift(
    f: &Lift<'_>,
    cell: usize,
    col: &columns::Column,
    law: &Branch,
    work: &mut Work,
) -> Option<RuledRim> {
    let h = rational(law, col, f.axis)?;
    let range = &col.range;
    let pcurves = f.clocks.lift(&h)?;
    let uv = pcurves[0].clone();
    let k = 1 - f.axis;
    if uv.control_points[0][k] >= uv.control_points[2][k]
        || !uv.control_points.windows(2).all(|w| w[0][k] <= w[1][k])
    {
        return None;
    }
    // All intersections, singular fibres and boundary contacts have
    // already been isolated. Compare at a rational point of this open
    // strip, evaluating each homogeneous height exactly in Q(sqrt(S)).
    let x = (&range[0] + &range[1]) / int(2);
    let ranks = law.height(&x)?.ranks(f.sheets, cell, f.coord, &x, f.axis);
    let images = ovals::compose(&h, f.sheets, cell, &ranks, work)?;
    Some(RuledRim {
        uv,
        pcurves,
        images,
        ranks,
        seam: false,
        adjacent_panel: None,
    })
}
