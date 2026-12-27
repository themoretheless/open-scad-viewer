//! Five-point Gaussian integration with independent derivative enclosures
//! in each direction. No comparisons of successive estimates certify cells.
use super::{
    I, Result, STAGE, check,
    integrand::{Chart, Strip, Values, evaluate},
    jet::ZERO,
    resource,
};
use crate::numerics::progress::Stage;
use std::{cmp::Ordering, collections::BinaryHeap};

#[derive(Clone, Copy)]
pub(super) struct Rule([(I, I); 5]);
impl Rule {
    pub fn new() -> Result<Self> {
        let p = I::point;
        let sqrt = |x: I| I::new(x.lo.sqrt().next_down(), x.hi.sqrt().next_up());
        let d = sqrt(p(10.).div(p(7.))?)?.mul(p(2.))?;
        let e = sqrt(p(70.))?.mul(p(13.))?;
        let x = sqrt(p(5.).add(d)?)?.div(p(3.))?;
        let y = sqrt(p(5.).sub(d)?)?.div(p(3.))?;
        let a = p(322.).sub(e)?.div(p(900.))?;
        let b = p(322.).add(e)?.div(p(900.))?;
        let c = p(128.).div(p(225.))?;
        Ok(Self([
            (ZERO.sub(x)?, a),
            (ZERO.sub(y)?, b),
            (ZERO, c),
            (y, b),
            (x, a),
        ]))
    }
    fn nodes(&self, range: I) -> Result<[(I, I); 5]> {
        let l = I::point(range.lo);
        let h = I::point(range.hi);
        let mid = l.add(h)?.mul(I::point(0.5))?;
        let r = h.sub(l)?.mul(I::point(0.5))?;
        let mut nodes = self.0;
        for (x, w) in &mut nodes {
            *x = mid.add(x.mul(r)?)?;
            *w = w.mul(r)?;
        }
        Ok(nodes)
    }
    fn integrate(&self, chart: &Chart, strip: &Strip, domain: [I; 2]) -> Result<Values> {
        let [u, v] = domain;
        let right = self.nodes(v)?;
        let mut sum = [ZERO; 11];
        for (s, sw) in self.nodes(u)? {
            for (t, tw) in right {
                let (values, _) = evaluate::<1>(chart, strip, [s, t], None)?;
                let w = sw.mul(tw)?;
                for (a, y) in sum.iter_mut().zip(values) {
                    *a = a.add(y.0[0].mul(w)?)?;
                }
            }
        }
        Ok(sum)
    }
}

struct Cell {
    span: usize,
    domain: [I; 2],
    values: Values,
    priority: f64,
    split: usize,
}
impl PartialEq for Cell {
    fn eq(&self, b: &Self) -> bool {
        self.priority == b.priority
    }
}
impl Eq for Cell {}
impl Ord for Cell {
    fn cmp(&self, b: &Self) -> Ordering {
        self.priority.total_cmp(&b.priority)
    }
}
impl PartialOrd for Cell {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}

fn widths(d: [I; 2]) -> Result<[I; 2]> {
    let width = |x: I| I::point(x.hi).sub(I::point(x.lo));
    Ok([width(d[0])?, width(d[1])?])
}
fn score(values: Values, tol: &Values) -> f64 {
    values
        .iter()
        .zip(tol)
        .map(|(v, t)| (v.hi - v.lo).next_up() / t.lo)
        .fold(0., f64::max)
}
fn add(sum: &mut Values, values: Values) -> Result<()> {
    for (v, x) in sum.iter_mut().zip(values) {
        *v = v.add(x)?;
    }
    Ok(())
}
fn remove(sum: &mut Values, values: Values) -> Result<()> {
    for (v, x) in sum.iter_mut().zip(values) {
        // Undo the exact same interval summand. Remaining outward rounding
        // errors are retained and final bounds are re-summed from leaves.
        *v = I::new((v.lo - x.lo).next_down(), (v.hi - x.hi).next_up())?;
    }
    Ok(())
}

pub(super) struct Job<'a> {
    pub charts: &'a [Chart],
    pub strips: &'a [Strip],
    pub rule: Rule,
    pub tolerances: Values,
    pub limit: usize,
}
pub(super) struct Integral {
    pub values: Values,
    pub cells: usize,
    pub within: bool,
}

impl Job<'_> {
    fn bound(&self, span: usize, domain: [I; 2]) -> Result<Cell> {
        let strip = &self.strips[span];
        let chart = &self.charts[strip.chart];
        let sizes = widths(domain)?;
        let area = sizes[0].mul(sizes[1])?;
        let mut error = [[0.; 11]; 2];
        let mut regular = true;
        let mut values = [ZERO; 11];
        if strip.clipped {
            let (ranges, _) = evaluate::<1>(chart, strip, domain, None)?;
            for (out, value) in values.iter_mut().zip(ranges) {
                *out = value.0[0].mul(area)?;
            }
            return Ok(Cell {
                span,
                domain,
                values,
                priority: 0.,
                split: 0,
            });
        }
        for axis in 0..2 {
            let (bounds, ok) = evaluate::<11>(chart, strip, domain, Some(axis))?;
            regular &= ok;
            // On [0,1] the squared monic Legendre norm is
            // 1 / (11 * binom(10,5)^2). The jet already divides by 10!.
            // Positive weights of the other rule sum to its interval size.
            let h = sizes[axis];
            let h2 = h.mul(h)?;
            let h4 = h2.mul(h2)?;
            let factor = area.mul(h4.mul(h4)?.mul(h2)?)?.div(I::point(698544.))?;
            for (i, x) in bounds.iter().enumerate() {
                let r = x.0[10];
                error[axis][i] = I::point(r.lo.abs().max(r.hi.abs())).mul(factor)?.hi;
                values[i] = x.0[0].mul(area)?;
            }
        }
        let nodes = self.rule.integrate(chart, strip, domain)?;
        let mut cost = [0.0f64; 2];
        for i in 0..11 {
            if i == 0 && !regular {
                for a in 0..2 {
                    cost[a] = cost[a]
                        .max(sizes[a].hi * (values[i].hi - values[i].lo) / self.tolerances[i].lo);
                }
                continue;
            }
            let radius = (error[0][i] + error[1][i]).next_up();
            let enclosure = nodes[i].add(I::new(-radius, radius)?)?;
            values[i] = I::new(
                values[i].lo.max(enclosure.lo),
                values[i].hi.min(enclosure.hi),
            )?;
            for a in 0..2 {
                cost[a] = cost[a].max(error[a][i] / self.tolerances[i].lo);
            }
        }
        let split = usize::from(cost[1] > cost[0]);
        let priority = if cost[split] == 0. {
            0.
        } else {
            score(values, &self.tolerances)
        };
        Ok(Cell {
            span,
            domain,
            values,
            priority,
            split,
        })
    }
    pub fn run(&self) -> Result<Integral> {
        if self.strips.len() > self.limit {
            return Err(resource("Insufficient cells to cover the boundary strips"));
        }
        let mut heap = BinaryHeap::new();
        let mut sum = [ZERO; 11];
        let mut cells = 0;
        let mut parts = Stage::new(STAGE, 2);
        parts.step()?;
        let mut stage = Stage::new(STAGE, self.strips.len());
        for i in 0..self.strips.len() {
            stage.step()?;
            let cell = self.bound(i, [I { lo: 0., hi: 1. }; 2])?;
            add(&mut sum, cell.values)?;
            heap.push(cell);
            cells += 1;
        }
        drop(stage);
        parts.step()?;
        // The enclosures narrow down to the tolerances, or the cells run out.
        let first = score(sum, &self.tolerances);
        let mut stage = Stage::new(STAGE, 100);
        while cells + 2 <= self.limit {
            let left = score(sum, &self.tolerances);
            if left <= 1. {
                break;
            }
            let part = (1. - left.ln() / first.ln()).max(cells as f64 / self.limit as f64);
            stage.after((part * 100.) as usize, 1)?;
            let Some(cell) = heap.pop() else { break };
            let axis = cell.split;
            let interval = cell.domain[axis];
            let mid = interval.lo.midpoint(interval.hi);
            if cell.priority == 0. || !(interval.lo < mid && mid < interval.hi) {
                heap.push(cell);
                break;
            }
            remove(&mut sum, cell.values)?;
            for range in [I::new(interval.lo, mid)?, I::new(mid, interval.hi)?] {
                let mut domain = cell.domain;
                domain[axis] = range;
                let child = self.bound(cell.span, domain)?;
                cells += 1;
                add(&mut sum, child.values)?;
                heap.push(child);
            }
        }
        let mut values = [ZERO; 11];
        for cell in heap {
            add(&mut values, cell.values)?;
        }
        check(
            values.iter().all(|x| x.hi >= x.lo),
            "Inconsistent boundary moment bounds",
        )?;
        let within = values
            .iter()
            .zip(self.tolerances)
            .all(|(v, t)| (v.hi - v.lo).next_up() <= t.lo);
        Ok(Integral {
            values,
            cells,
            within,
        })
    }
}
