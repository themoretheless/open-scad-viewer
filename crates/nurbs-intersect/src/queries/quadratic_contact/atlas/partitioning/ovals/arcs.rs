//! A Cholesky frame maps four rational quarter circles to an oval.
//! Keep perfect squares exact. For other radii, use a dyadic enclosure
//! narrower than 2^-112 in normalized UV before the final binary64 storage.
//! Both adjacent panels use identical rounded poles and world curves.
//! The B-rep consumer checks continuous agreement on each incident face.
use super::*;
use traces::{bezier, degree, powers};

fn radius(x: &Q) -> Option<Q> {
    let (lo, hi) = radical::sqrt(x)?;
    lo.is_positive().then(|| (lo + hi) / int(2))
}

pub(in super::super) fn compose(
    h: &[Poly; 3],
    sheets: &[Vec<Piece>],
    cell: usize,
    ranks: &[usize],
    work: &mut Work,
) -> Option<Vec<Curve>> {
    let mut total = 0;
    for sheet in sheets {
        for grid in &sheet[cell].h {
            for (i, row) in grid.0.iter().enumerate() {
                if let Some(j) = row.iter().rposition(|q| !q.is_zero()) {
                    total = total.max(i + j);
                }
            }
        }
    }
    if total > 12 {
        return None;
    }
    work.charge((total + 1) * (total + 2) * (total + 1) * sheets.len())?;
    let [us, vs, ws] = h.each_ref().map(|x| powers(x, total));
    let mut basis = vec![];
    for (i, u) in us.iter().enumerate() {
        for (j, v) in vs.iter().enumerate().take(total + 1 - i) {
            basis.push((i, j, product(&product(u, v), &ws[total - i - j])));
        }
    }
    let f = |g: &Grid| {
        let mut value = vec![Q::zero()];
        for (i, j, k) in &basis {
            if let Some(c) = g.0.get(*i).and_then(|r| r.get(*j))
                && !c.is_zero()
            {
                value = plus(&value, &scale(k, c));
            }
        }
        profiles::trim(value)
    };
    // Equality on the mathematical conic follows from the registered
    // quadratic differences. Share the same representative after rounding.
    let world = sheets
        .iter()
        .map(|s| s[cell].h.each_ref().map(f))
        .collect::<Vec<_>>();
    let n = degree(world.iter().flatten())?;
    ranks
        .iter()
        .map(|r| {
            let k = ranks.iter().position(|v| v == r)?;
            bezier(&world[k], n)
        })
        .collect()
}

pub(super) fn lift(
    c: &Ellipse,
    cell: usize,
    sheets: &[Vec<Piece>],
    clocks: &Clocks,
    ranks: &[usize],
    work: &mut Work,
) -> Option<Vec<RuledRim>> {
    let [_, b, d] = &c.metric;
    let x = radius(&(d / c.measure()))?;
    let y = radius(&d.recip())?;
    let mut u = [x.clone(), -b * &x / d];
    let mut v = [Q::zero(), y];
    let mut ring = vec![];
    for _ in 0..4 {
        // t in [0,1], (1-t²,2t)/(1+t²), then rotate the frame.
        let mut h: [Poly; 3] = std::array::from_fn(|_| vec![Q::one(), Q::zero(), Q::one()]);
        for k in 0..2 {
            h[k] = vec![&c.center[k] + &u[k], &v[k] * int(2), &c.center[k] - &u[k]];
        }
        let pcurves = clocks.lift(&h)?;
        let uv = pcurves[0].clone();
        let images = compose(&h, sheets, cell, ranks, work)?;
        ring.push(RuledRim {
            uv,
            pcurves,
            images,
            ranks: ranks.to_vec(),
            seam: true,
            adjacent_panel: None,
        });
        (u, v) = (v, u.map(|x| -x));
    }
    Some(ring)
}
