//! Write the zero set on each knot cell as vertical generators and
//! rational graphs. All factors, including ones cancelled from a graph's
//! denominator, contribute their exceptional fibres to the event set.
use super::*;
use events::{Cuts, roots};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Branch {
    pub num: Poly,
    pub den: Poly,
    pub radical: Option<radical::Radical>,
}

pub(super) fn trim(mut p: Poly) -> Poly {
    while p.len() > 1 && p.last().is_some_and(Zero::is_zero) {
        p.pop();
    }
    p
}
fn zero(p: &Poly) -> bool {
    p.iter().all(Zero::is_zero)
}
fn bounded(p: &[Q]) -> bool {
    p.iter()
        .all(|x| x.numer().bits().max(x.denom().bits()) <= 8192)
}

fn divide(mut rem: Poly, d: &Poly) -> Option<(Poly, Poly)> {
    if zero(d) {
        return None;
    }
    let mut q = vec![Q::zero(); rem.len().saturating_sub(d.len()) + 1];
    while rem.len() >= d.len() && !zero(&rem) {
        let i = rem.len() - d.len();
        q[i] = rem.last()? / d.last()?;
        for (r, x) in rem[i..].iter_mut().zip(d) {
            *r -= x * &q[i];
        }
        if !bounded(&rem) {
            return None;
        }
        rem = trim(rem);
    }
    Some((trim(q), rem))
}

impl Branch {
    pub fn constant(num: Q) -> Self {
        Self {
            num: vec![num],
            den: vec![Q::one()],
            radical: None,
        }
    }
    pub fn height(&self, x: &Q) -> Option<radical::Height> {
        let n = value(&self.num, x);
        if let Some(r) = &self.radical {
            return r.at(x, n);
        }
        let d = value(&self.den, x);
        (!d.is_zero()).then(|| radical::Height::fixed(n / d))
    }
    pub fn eval(&self, x: &Q) -> Option<Q> {
        Some(self.height(x)?.value())
    }
    fn new(a: Poly, b: Poly) -> Option<Self> {
        let (a, b) = (trim(a), trim(b));
        let (mut c, mut d) = (a.clone(), b.clone());
        while !zero(&d) {
            let rem = divide(c, &d)?.1;
            c = d;
            d = rem;
        }
        let (n, r) = divide(a, &c)?;
        let (w, s) = divide(b, &c)?;
        if !zero(&r) || !zero(&s) || zero(&w) {
            return None;
        }
        let f = w.last()?.recip();
        Some(Self {
            num: scale(&n, &f),
            den: scale(&w, &f),
            radical: None,
        })
    }
    pub fn difference(&self, b: &Self) -> Poly {
        trim(radical::equation(
            self,
            b,
            minus(&product(&self.num, &b.den), &product(&b.num, &self.den)),
        ))
    }
}

// If F(x,y)=L(x)P(y), retain all rational roots of P and the vertical
// zero fibres of L. This includes arbitrarily many contacts up to degree 12.
fn separated(rows: &[Poly]) -> Option<Poly> {
    let p = rows.last()?;
    let i = p.iter().position(|v| !v.is_zero())?;
    let mut h = vec![];
    for row in rows {
        let k = row.get(i).map_or_else(Q::zero, |s| s / &p[i]);
        if trim(scale(p, &k)) != *row {
            return None;
        }
        h.push(k);
    }
    Some(h)
}

fn factor(f: &Grid, r: &Rect, y: usize, cuts: &mut Cuts, work: &mut Work) -> Option<Vec<Branch>> {
    let degrees = f.size().map(|n| n - 1);
    let h = f.controls(r, degrees);
    // A nonzero Bernstein net of one weak sign has no interior zeros.
    // Complete zero boundary lines and vertices are handled on the rim.
    if h.iter().flatten().all(|v| !v.is_negative()) || h.iter().flatten().all(|v| !v.is_positive())
    {
        return Some(vec![]);
    }
    let rows = if y == 0 {
        f.0.iter().cloned().map(trim).collect::<Vec<_>>()
    } else {
        (0..=degrees[1])
            .map(|j| trim(f.0.iter().map(|r| r[j].clone()).collect()))
            .collect()
    };
    let m = rows.len() - 1;
    let lead = rows.last()?;
    cuts.add(lead.clone(), work)?;
    if m == 0 {
        return Some(vec![]);
    }
    if let Some(h) = separated(&rows)
        && !(m == 2 && lead.len() == 1 && (rows[0].len() <= 3 && rows[1].len() <= 2))
    {
        return Some(
            roots(h, &r[y], work)?
                .into_iter()
                .map(Branch::constant)
                .collect(),
        );
    }
    let law = |n: Poly, d: Poly| Branch::new(n, d);
    if m == 1 {
        return Some(vec![law(scale(&rows[0], &-Q::one()), lead.clone())?]);
    }
    if m == 2 {
        let center = scale(&rows[1], &-Q::new(1.into(), 2.into()));
        let discriminant = trim(minus(&product(&center, &center), &product(&rows[0], lead)));
        if zero(&discriminant) {
            return Some(vec![law(center, lead.clone())?]);
        }
        let Some(root) = equation::polynomial_sqrt(&discriminant) else {
            return radical::branches(&rows, cuts, work);
        };
        return Some(vec![
            law(plus(&center, &root), lead.clone())?,
            law(minus(&center, &root), lead.clone())?,
        ]);
    }
    // A pure repeated factor satisfies (D y - N) F_y = m D F.
    let d = scale(lead, &int(m));
    let n = scale(&rows[m - 1], &-Q::one());
    for k in 0..m {
        let a = scale(&product(&d, &rows[k]), &int(m - k));
        let b = scale(&product(&n, &rows[k + 1]), &int(k + 1));
        if !zero(&plus(&a, &b)) {
            return None;
        }
    }
    Some(vec![law(n, d)?])
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sections(
    pieces: &[Vec<Piece>],
    cell: usize,
    y: usize,
    k: usize,
    cuts: &mut Cuts,
    ovals: &mut Vec<ovals::Oval>,
    holes: bool,
    windows: &footprints::Windows,
    work: &mut Work,
) -> Option<Vec<Branch>> {
    let r = &pieces[0][cell].rect;
    let mut profiles = BTreeSet::new();
    for (i, a) in pieces.iter().enumerate() {
        for (j, b) in pieces[..i].iter().enumerate() {
            let f = a[cell].h[k].clone().minus(&b[cell].h[k]);
            let [p, q] = f.size();
            work.charge(p * q)?;
            if holes && ovals::register(ovals, &f, r, ovals::Source::Pair(i, j)) {
                continue;
            }
            for law in factor(&f, r, y, cuts, work)? {
                profiles.insert(law);
            }
            if profiles.len() > 64 {
                return None;
            }
        }
    }
    for (id, g) in &windows.conics {
        work.charge(9)?;
        if holes && ovals::register(ovals, g, r, ovals::Source::Mask(*id)) {
            continue;
        }
        profiles.extend(factor(g, r, y, cuts, work)?);
        if profiles.len() > 64 {
            return None;
        }
    }
    let mut laws = vec![];
    for law in profiles {
        cuts.add(law.den.clone(), work)?;
        for end in &r[y] {
            cuts.add(law.difference(&Branch::constant(end.clone())), work)?;
        }
        for other in &laws {
            cuts.add(law.difference(other), work)?;
        }
        laws.push(law);
    }
    Some(laws)
}

pub(super) fn strips(cells: &[Piece], axis: usize) -> Vec<Vec<usize>> {
    let mut sorted = (0..cells.len()).collect::<Vec<_>>();
    let x = 1 - axis;
    sorted.sort_by_key(|&k| (&cells[k].rect[x][0], &cells[k].rect[axis][0]));
    sorted
        .chunk_by(|&i, &j| cells[i].rect[x] == cells[j].rect[x])
        .map(|v| v.to_vec())
        .collect()
}
