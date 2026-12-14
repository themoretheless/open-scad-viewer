//! A small exact one-dimensional sign arrangement for finite analytic
//! sections. Distinct roots are ordered by disjoint rational isolators.
//! Equal roots of different polynomials require a common-root proof.
//! Thus every polynomial sign, at a vertex as well as on an open edge,
//! is known without substituting the rounded section coordinate.
use super::{radical::*, *};
mod refine;
use nurbs_core::ss_intersection::{
    QualifiedSsAlgebraicClock as Root, QualifiedSsAlgebraicRootCensus as Census,
    SsAlgebraicRootCensusLimits as Limits,
};

pub(crate) type Poly = Vec<Q>;
pub(crate) fn scale(a: &[Q], s: &Q) -> Poly {
    a.iter().map(|v| v * s).collect()
}
pub(crate) fn plus(a: &[Q], b: &[Q]) -> Poly {
    let mut out = a.to_vec();
    out.resize(a.len().max(b.len()), Q::zero());
    for (z, x) in out.iter_mut().zip(b) {
        *z += x;
    }
    out
}
pub(crate) fn minus(a: &[Q], b: &[Q]) -> Poly {
    let mut out = a.to_vec();
    out.resize(a.len().max(b.len()), Q::zero());
    for (z, x) in out.iter_mut().zip(b) {
        *z -= x;
    }
    out
}
pub(crate) fn product(a: &[Q], b: &[Q]) -> Poly {
    let mut out = vec![Q::zero(); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    out
}
pub(crate) fn square(p: &[Q]) -> Poly {
    product(p, p)
}
pub(crate) fn value(poly: &[Q], x: &Q) -> Q {
    poly.iter().rev().fold(Q::zero(), |s, c| s * x + c)
}

#[derive(Default)]
pub(crate) struct Chart {
    polys: Vec<Poly>,
}
pub(crate) struct Marks {
    pub coordinates: Vec<Q>,
    /// Closed rational isolators; coordinates are only representatives.
    pub bounds: Vec<[Q; 2]>,
    pub vertices: Vec<Vec<Ordering>>,
    pub spans: Vec<Vec<Ordering>>,
    pub work: usize,
}
struct Event {
    bounds: [Q; 2],
    clock: Root,
    origins: Vec<usize>,
}
impl Chart {
    pub fn add(&mut self, mut p: Poly) -> usize {
        while p.last().is_some_and(Zero::is_zero) {
            p.pop();
        }
        if let Some(i) = self.polys.iter().position(|q| q == &p) {
            return i;
        }
        self.polys.push(p);
        self.polys.len() - 1
    }
    fn signs(&self, x: &Q) -> Vec<Ordering> {
        self.polys.iter().map(|p| refine::at(p, x)).collect()
    }
    pub fn isolate(&self, domain: [Q; 2], options: Options) -> Result<Option<Marks>> {
        match self.arrange(domain, options) {
            Err(e) if e.code == "NURBS_RESOURCE_LIMIT" => Ok(None),
            result => result,
        }
    }
    fn arrange(&self, domain: [Q; 2], options: Options) -> Result<Option<Marks>> {
        let mut events: Vec<Event> = vec![];
        let mut work = 0usize;
        for (id, p) in self.polys.iter().enumerate() {
            if p.len() <= 1 {
                continue;
            }
            if work >= options.max_boxes {
                return Ok(None);
            }
            let limits = Limits {
                max_cells: options.max_boxes - work,
                ..Default::default()
            };
            let census = Census::isolate(p.clone(), domain.clone(), limits)?;
            work += census.cells() + census.roots().len() + 1;
            if work > options.max_boxes {
                return Ok(None);
            }
            for clock in census.roots() {
                let bounds = clock.enclose(options.max_depth * 2, limits.clock)?.bounds;
                let mut common = false;
                for e in &mut events {
                    if bounds[0] > e.bounds[1] || bounds[1] < e.bounds[0] {
                        continue;
                    }
                    if !e.clock.equals_clock(clock, limits.clock)?.0 {
                        return Ok(None);
                    }
                    e.bounds[0] = e.bounds[0].clone().max(bounds[0].clone());
                    e.bounds[1] = e.bounds[1].clone().min(bounds[1].clone());
                    e.origins.push(id);
                    common = true;
                    break;
                }
                if !common {
                    events.push(Event {
                        bounds,
                        clock: clock.clone(),
                        origins: vec![id],
                    });
                }
            }
        }
        events.sort_by(|a, b| a.bounds[0].cmp(&b.bounds[0]));
        let mid = |a: &Q, b: &Q| (a + b) / Q::from_integer(2.into());
        let mut marks = Marks {
            coordinates: vec![],
            bounds: vec![],
            vertices: vec![],
            spans: vec![],
            work,
        };
        for (i, e) in events.iter().enumerate() {
            let x = mid(&e.bounds[0], &e.bounds[1]);
            if e.bounds[0] != e.bounds[1]
                && real(&(&e.bounds[1] - &e.bounds[0]))? > options.parameter_tolerance
            {
                return Ok(None);
            }
            let mut signs = self.signs(&x);
            for &j in &e.origins {
                signs[j] = Equal;
            }
            marks.bounds.push(e.bounds.clone());
            marks.coordinates.push(x);
            marks.vertices.push(signs);
            if i > 0 {
                let left = &events[i - 1].bounds[1];
                if left >= &e.bounds[0] {
                    return Ok(None);
                }
                marks.spans.push(self.signs(&mid(left, &e.bounds[0])));
            }
        }
        Ok(Some(marks))
    }
}

/// Sign of a sum of four signed square roots. Each squaring is preceded
/// by an opposite-sign test. Extra real roots of conjugate factors can
/// subdivide the chart but cannot create a geometric solution.
pub(super) struct Four {
    squares: [usize; 4],
    pairs: [usize; 2],
    base: usize,
    first: usize,
    second: usize,
    last: usize,
}
impl Four {
    pub fn new(chart: &mut Chart, terms: [Poly; 4]) -> Self {
        let [a, b, c, d] = &terms;
        let base = minus(&plus(a, b), &plus(c, d));
        let factor = Q::from_integer(4.into());
        let u = scale(&product(a, b), &factor);
        let v = scale(&product(c, d), &factor);
        let p = square(&base);
        let first = minus(&p, &u);
        let second = minus(&plus(&p, &u), &v);
        let last = minus(&square(&second), &scale(&product(&p, &u), &factor));
        Self {
            squares: terms.clone().map(|p| chart.add(p)),
            pairs: [chart.add(minus(a, b)), chart.add(minus(c, d))],
            base: chart.add(base),
            first: chart.add(first),
            second: chart.add(second),
            last: chart.add(last),
        }
    }
    pub fn sign(&self, signs: &[Ordering], mut dirs: [Ordering; 4]) -> Ordering {
        let times = |a: Ordering, b: Ordering| match a {
            Less => b.reverse(),
            Equal => Equal,
            Greater => b,
        };
        for (s, i) in dirs.iter_mut().zip(self.squares) {
            if signs[i] == Equal {
                *s = Equal;
            }
        }
        let [a, b, c, d] = dirs;
        let x = combine(a, b, || signs[self.pairs[0]]);
        let y = combine(c, d, || signs[self.pairs[1]]);
        combine(x, y, || {
            let k = signs[self.base];
            let l = times(a, b);
            let m = times(c, d).reverse();
            let first = combine(k, l, || signs[self.first]);
            combine(first, m, || {
                combine(signs[self.second], times(k, l), || signs[self.last])
            })
        })
    }
}
