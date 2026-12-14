//! Closed conic sections wholly inside a panel. The graph decomposition
//! covers the outside. Every loop creates one new panel, plus a clockwise
//! hole on its immediate parent. A shared arc always has two owners.
use super::*;
mod arcs;
pub(super) use arcs::compose;
mod conic;
use conic::Ellipse;
use std::collections::BTreeSet;

pub(super) struct Oval {
    conic: Ellipse,
    pairs: BTreeSet<(usize, usize)>,
    masks: BTreeSet<usize>,
}

pub(super) enum Source {
    Pair(usize, usize),
    Mask(usize),
}

pub(super) fn register(ovals: &mut Vec<Oval>, f: &Grid, r: &Rect, source: Source) -> bool {
    let Some(c) = Ellipse::extract(f) else {
        return false;
    };
    if !(0..2).all(|d| c.fits(d, &r[d])) {
        return c.outside(r);
    }
    let id = ovals.iter().position(|o| o.conic == c).unwrap_or_else(|| {
        ovals.push(Oval {
            conic: c,
            pairs: BTreeSet::new(),
            masks: BTreeSet::new(),
        });
        ovals.len() - 1
    });
    match source {
        Source::Pair(i, j) => {
            ovals[id].pairs.insert((i, j));
        }
        Source::Mask(i) => {
            ovals[id].masks.insert(i);
        }
    }
    true
}

/// Choose a point in the graph panel but exterior to every closed loop.
/// Placement and clearance against the entire lower curve are checked
/// independently before publishing the partition.
pub(super) fn witness(ovals: &[Oval], axis: usize, x: &Q, lo: &Q, hi: &Q) -> Option<Q> {
    let mut y = (lo + hi) / int(2);
    for _ in 0..64 {
        let point = if axis == 1 { [x, &y] } else { [&y, x] };
        if ovals.iter().all(|o| o.conic.eval(point).is_positive()) {
            return Some(y);
        }
        y = (&y + lo) / int(2);
    }
    None
}

impl Oval {
    fn owner(
        &self,
        a: &columns::Arrangement,
        cell: usize,
        axis: usize,
        work: &mut Work,
    ) -> Option<usize> {
        let mut first = 0;
        let x = &self.conic.center[1 - axis];
        let y = &self.conic.center[axis];
        for column in &a.columns {
            let inner = [column.ends[0].hi.clone(), column.ends[1].lo.clone()];
            let outer = [column.ends[0].lo.clone(), column.ends[1].hi.clone()];
            if self.conic.fits(1 - axis, &inner) {
                for (i, &id) in column.cells.iter().enumerate() {
                    if id != cell {
                        continue;
                    }
                    let (lo, hi) = (&column.edges[i], &column.edges[i + 1]);
                    if &lo.eval(x)? < y && y < &hi.eval(x)? {
                        self.conic.clears(axis, lo, &outer, work)?;
                        self.conic.clears(axis, hi, &outer, work)?;
                        return Some(first + i);
                    }
                }
                return None;
            }
            first += column.cells.len();
        }
        None
    }

    // Along the whole loop each nontrivial tie must be a consecutive
    // block of levels. Every pair in such a block crosses, so reverse it.
    fn orders(&self, levels: &[Vec<usize>]) -> Option<(Vec<Vec<usize>>, Vec<usize>)> {
        let mut next = levels.to_vec();
        let mut ranks = vec![0; levels.iter().map(Vec::len).sum()];
        let mut ties = self.pairs.clone();
        let mut start = 0;
        let mut rank = 0;
        while start < levels.len() {
            let mut end = start + 1;
            while end < levels.len() {
                let (a, b) = (levels[start][0], levels[end][0]);
                if !ties.contains(&(a.max(b), a.min(b))) {
                    break;
                }
                end += 1;
            }
            for i in start..end {
                for &a in &levels[i] {
                    ranks[a] = rank;
                    for &b in levels[start..i].iter().flatten() {
                        if !ties.remove(&(a.max(b), a.min(b))) {
                            return None;
                        }
                    }
                }
            }
            next[start..end].reverse();
            rank += 1;
            start = end;
        }
        ties.is_empty().then_some((next, ranks))
    }
}

pub(super) fn insert(
    p: &mut RuledPartition,
    a: &columns::Arrangement,
    sheets: &[Vec<Piece>],
    clocks: &Clocks,
    work: &mut Work,
) -> Option<()> {
    for (cell, ovals) in a.ovals.iter().enumerate() {
        let mut previous = vec![];
        let mut sorted = ovals.iter().collect::<Vec<_>>();
        // Area is pi / sqrt(det M). Enclosing loops come first.
        sorted.sort_by_cached_key(|o| o.conic.measure());
        for oval in sorted {
            let base = oval.owner(a, cell, p.axis, work)?;
            let mut parent = base;
            for &(outer, panel, where_) in &previous {
                if where_ != base {
                    continue;
                }
                let outer: &Ellipse = outer;
                let nested = outer.eval(oval.conic.center.each_ref()).is_negative();
                if !oval.conic.certificate(outer, nested, work)? {
                    return None;
                }
                if nested {
                    parent = panel;
                }
            }
            let (levels, ranks) = oval.orders(&p.levels[parent])?;
            let id = p.panels.len();
            if id >= 128 {
                return None;
            }
            let mut ring = arcs::lift(&oval.conic, cell, sheets, clocks, &ranks, work)?;
            for rim in &mut ring {
                rim.adjacent_panel = Some(parent);
                rim.seam = !oval.pairs.is_empty();
            }
            let hole = ring
                .iter()
                .cloned()
                .rev()
                .map(|mut rim| {
                    rim.reverse();
                    rim.adjacent_panel = Some(id);
                    rim
                })
                .collect();
            if !oval.pairs.is_empty() {
                p.seam_count += ring.len();
            }
            let mut coverage = p.footprints[parent].clone();
            coverage.extend(&oval.masks);
            coverage.sort_unstable();
            p.footprints.push(coverage);
            p.holes[parent].push(hole);
            p.panels.push(ring);
            p.levels.push(levels);
            p.holes.push(vec![]);
            previous.push((&oval.conic, id, base));
        }
    }
    Some(())
}
