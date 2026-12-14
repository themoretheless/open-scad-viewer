//! Complete distinct real roots on one closed exact interval.
use super::*;
use std::collections::VecDeque;
#[derive(Clone, Copy, Debug)]
pub struct SsAlgebraicRootCensusLimits {
    pub max_cells: usize,
    pub max_roots: usize,
    pub clock: SsAlgebraicClockLimits,
}
impl Default for SsAlgebraicRootCensusLimits {
    fn default() -> Self {
        Self {
            max_cells: 16384,
            max_roots: 64,
            clock: SsAlgebraicClockLimits {
                max_operations: 1000000,
                ..Default::default()
            },
        }
    }
}
#[derive(Clone, Debug)]
pub struct QualifiedSsAlgebraicRootCensus {
    polynomial: Vec<Q>,
    domain: [Q; 2],
    limits: SsAlgebraicRootCensusLimits,
    roots: Vec<QualifiedSsAlgebraicClock>,
    work: usize,
    cells: usize,
}
impl QualifiedSsAlgebraicRootCensus {
    pub fn polynomial(&self) -> &[Q] {
        &self.polynomial
    }
    pub fn domain(&self) -> &[Q; 2] {
        &self.domain
    }
    pub fn roots(&self) -> &[QualifiedSsAlgebraicClock] {
        &self.roots
    }
    pub fn work(&self) -> usize {
        self.work
    }
    pub fn cells(&self) -> usize {
        self.cells
    }
    pub fn isolate(
        mut polynomial: Vec<Q>,
        domain: [Q; 2],
        limits: SsAlgebraicRootCensusLimits,
    ) -> Result<Self> {
        let mut w = Work::new(limits.clock)?;
        check(
            (1..=1000000).contains(&limits.max_cells) && (1..=64).contains(&limits.max_roots),
            "Invalid complete clock census policy",
        )?;
        check(
            !polynomial.is_empty() && polynomial.len() <= limits.clock.max_degree + 1,
            "Clock census degree allowance exceeded",
        )?;
        for c in polynomial.iter().chain(domain.iter()) {
            w.input(c.clone())?;
        }
        trim(&mut polynomial);
        check(
            !polynomial.is_empty() && domain[0] <= domain[1],
            "Zero polynomial or reversed clock census domain",
        )?;
        let mut roots = Vec::new();
        let mut cells = 0;
        if polynomial.len() > 1 {
            let chain = Arc::new(sturm(&polynomial, &mut w)?);
            let clock = |d: [Q; 2], used: usize| QualifiedSsAlgebraicClock {
                polynomial: polynomial.clone(),
                interval: d,
                chain: chain.clone(),
                operations: used,
                limits: limits.clock,
            };
            let first = Cut::at(&chain, &domain[0], &mut w)?;
            let single = domain[0] == domain[1];
            let last = if single {
                first
            } else {
                Cut::at(&chain, &domain[1], &mut w)?
            };
            if first.root {
                roots.push(clock([domain[0].clone(), domain[0].clone()], w.used));
            }
            if last.root && !single {
                roots.push(clock([domain[1].clone(), domain[1].clone()], w.used));
            }
            let interior = if single { 0 } else { first.until(last)? };
            let total = interior
                .checked_add(roots.len())
                .ok_or_else(|| crate::resource("Clock census root overflow"))?;
            check(
                total <= limits.max_roots,
                "Clock census root allowance exhausted",
            )?;
            let mut pending = VecDeque::new();
            if interior > 0 {
                pending.push_back((domain.clone(), interior, first, last));
            }
            while let Some((d, n, start, end)) = pending.pop_front() {
                if cells == limits.max_cells {
                    return Err(crate::resource(
                        "Complete clock census cell allowance exhausted",
                    ));
                }
                cells += 1;
                if n == 1 && !start.root && !end.root {
                    roots.push(clock(d, w.used));
                    continue;
                }
                let sum = w.keep(&d[0] + &d[1])?;
                let mid = w.keep(sum / Q::from_integer(2.into()))?;
                let cut = Cut::at(&chain, &mid, &mut w)?;
                let a = start.until(cut)?;
                let b = cut.until(end)?;
                check(
                    a + b + usize::from(cut.root) == n,
                    "Complete clock census lost an exact root",
                )?;
                if cut.root {
                    roots.push(clock([mid.clone(), mid.clone()], w.used));
                }
                if a > 0 {
                    pending.push_back(([d[0].clone(), mid.clone()], a, start, cut));
                }
                if b > 0 {
                    pending.push_back(([mid, d[1].clone()], b, cut, end));
                }
            }
            check(
                roots.len() == total,
                "Complete clock census root count changed",
            )?;
            roots.sort_by(|a, b| a.interval[0].cmp(&b.interval[0]));
        }
        Ok(Self {
            polynomial,
            domain,
            limits,
            roots,
            work: w.used,
            cells,
        })
    }
    pub fn reverify(&self) -> Result<()> {
        let fresh = Self::isolate(self.polynomial.clone(), self.domain.clone(), self.limits)?;
        check(
            self.cells == fresh.cells
                && self.roots.len() == fresh.roots.len()
                && self
                    .roots
                    .iter()
                    .zip(&fresh.roots)
                    .all(|(a, b)| a.interval == b.interval),
            "Complete clock census changed",
        )
    }
}
