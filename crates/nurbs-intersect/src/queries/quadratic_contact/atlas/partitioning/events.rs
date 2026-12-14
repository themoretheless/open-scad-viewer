//! Exact strip endpoints, rational or quadratic. Other rational roots
//! are reconstructed by continued fractions and checked by substitution.
use super::*;
use profiles::trim;
use radical::Height;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

fn simplest([mut a, mut b]: [Q; 2]) -> Option<Q> {
    let mut chain = vec![];
    for _ in 0..192 {
        let z = a.ceil();
        if z <= b || a == b {
            let mut r = if a == b { a } else { z };
            for c in chain.into_iter().rev() {
                if r.is_zero() {
                    return None;
                }
                r = c + r.recip();
            }
            return Some(r);
        }
        let c = a.floor();
        let pair = [(b - &c).recip(), (a - &c).recip()];
        [a, b] = pair;
        chain.push(c);
    }
    None
}

pub(super) fn roots(p: Poly, range: &[Q; 2], work: &mut Work) -> Option<Vec<Q>> {
    let p = trim(p);
    let [lo, hi] = range;
    if p.len() < 2 {
        return Some(vec![]);
    }
    if p.len() > 26 {
        return None;
    }
    work.charge(p.len())?;
    if p.len() == 2 {
        let x = -&p[0] / &p[1];
        return Some(if lo < &x && &x < hi { vec![x] } else { vec![] });
    }
    let net = equation::bernstein(&polynomial::on_interval(&p, range), p.len() - 1);
    if net.iter().all(|x| !x.is_negative()) || net.iter().all(|x| !x.is_positive()) {
        return Some(vec![]);
    }
    let mut chart = Chart::default();
    chart.add(p.clone());
    let marks = chart
        .isolate(
            range.clone(),
            Options {
                max_boxes: work.limit.saturating_sub(work.used).min(100000),
                ..Default::default()
            },
        )
        .ok()??;
    work.charge(marks.work)?;
    let mut result = vec![];
    for bounds in marks.bounds {
        let r = simplest(bounds)?;
        if !value(&p, &r).is_zero() {
            return None;
        }
        if lo < &r && &r < hi {
            result.push(r);
        }
    }
    Some(result)
}

pub(super) struct Cuts {
    pub range: [Q; 2],
    pub points: BTreeMap<Q, Height>,
    known: BTreeSet<Poly>,
}
impl Cuts {
    pub fn new(range: [Q; 2]) -> Self {
        Self {
            points: range
                .clone()
                .into_iter()
                .map(|x| (x.clone(), Height::fixed(x)))
                .collect(),
            range,
            known: BTreeSet::new(),
        }
    }
    pub fn mark(&mut self, t: &Q) -> Option<()> {
        if self.range[0] < *t && *t < self.range[1] {
            let x = Height::fixed(t.clone());
            if let Some(old) = self.points.insert(t.clone(), x.clone())
                && old != x
            {
                return None;
            }
        }
        (self.points.len() <= 129).then_some(())
    }
    pub fn on_span(&mut self, p: Poly, lo: &Q, hi: &Q, work: &mut Work) -> Option<()> {
        work.charge(1)?;
        let p = trim(p);
        if p.len() <= 1 {
            return Some(());
        }
        if p.len() == 2 {
            let x = -&p[0] / &p[1];
            if lo < &x && &x < hi {
                self.mark(&x)?;
            }
            return Some(());
        }
        let mut local = Self::new([lo.clone(), hi.clone()]);
        local.add(p, work)?;
        for (t, x) in local.points {
            if lo < &t
                && &t < hi
                && let Some(old) = self.points.insert(t, x.clone())
                && old != x
            {
                return None;
            }
        }
        (self.points.len() <= 129).then_some(())
    }
    pub fn add(&mut self, p: Poly, work: &mut Work) -> Option<()> {
        let p = trim(p);
        if p.len() <= 1 {
            return Some(());
        }
        let p = scale(&p, &p.last()?.recip());
        if !self.known.insert(p.clone()) {
            return Some(());
        }
        if p.len() == 3 {
            work.charge(8)?;
            let center = -&p[1] / int(2);
            let d = &center * &center - &p[0];
            if !d.is_negative() {
                for negative in [false, true] {
                    let x = Height::new(center.clone(), d.clone(), negative)?;
                    let [lo, hi] = self.range.clone().map(Height::fixed);
                    if lo.cmp(&x)?.is_lt()
                        && x.cmp(&hi)?.is_lt()
                        && let Some(old) = self.points.insert(x.value(), x.clone())
                        && old != x
                    {
                        return None;
                    }
                }
            }
        } else {
            for q in roots(p, &self.range, work)? {
                let x = Height::fixed(q.clone());
                if let Some(old) = self.points.insert(q, x.clone())
                    && old != x
                {
                    return None;
                }
            }
        }
        (self.points.len() <= 129 && self.known.len() <= 2048).then_some(())
    }
}
