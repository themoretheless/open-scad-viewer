//! Vertical decomposition in the global normalized UV clock. Every
//! where-order-can-change parameter was isolated before taking a witness.
//! The two neighbours of a column share the union of their rim events.
use super::*;
use radical::Height;
use std::collections::BTreeMap;

pub(super) struct Column {
    pub range: [Q; 2],
    pub ends: [Height; 2],
    pub edges: Vec<Branch>,
    pub cells: Vec<usize>,
    pub footprints: Vec<Vec<usize>>,
    pub levels: Vec<Vec<Vec<usize>>>,
}
pub(super) struct Arrangement {
    pub columns: Vec<Column>,
    pub vertical: Vec<BTreeMap<Q, Height>>,
    pub count: usize,
    pub ovals: Vec<Vec<ovals::Oval>>,
}
fn mid(pair: &[Q; 2]) -> Q {
    (&pair[0] + &pair[1]) / int(2)
}

fn order(
    pieces: &[Vec<Piece>],
    cell: usize,
    k: usize,
    axis: usize,
    x: &Q,
    y: &Q,
) -> Option<Vec<Vec<usize>>> {
    let (u, v) = if axis == 1 { (x, y) } else { (y, x) };
    let h = |i: usize| &pieces[i][cell].h[k];
    let mut heights = pieces
        .iter()
        .enumerate()
        .map(|(i, _)| (h(i).eval(u, v), i))
        .collect::<Vec<_>>();
    heights.sort_unstable();
    let mut levels = vec![];
    for group in heights.chunk_by(|a, b| a.0 == b.0) {
        // A tie inside an open cell is legal only on coincident carriers.
        if !group.iter().all(|(_, i)| h(*i) == h(group[0].1)) {
            return None;
        }
        levels.push(group.iter().map(|v| v.1).collect());
    }
    Some(levels)
}

#[allow(clippy::too_many_arguments)]
fn build(
    pieces: &[Vec<Piece>],
    axis: usize,
    k: usize,
    ends: [Height; 2],
    rows: &[(usize, Vec<Branch>)],
    ovals: &[Vec<ovals::Oval>],
    windows: &footprints::Windows,
    spans: &[footprints::Span],
    work: &mut Work,
) -> Option<Column> {
    let range = ends.each_ref().map(Height::value);
    let x = mid(&range);
    if x <= ends[0].hi || x >= ends[1].lo {
        return None;
    }
    let mut out = Column {
        range,
        ends,
        edges: vec![Branch::constant(Q::zero())],
        cells: vec![],
        footprints: vec![],
        levels: vec![],
    };
    let active = spans
        .iter()
        .filter(|s| s.active(&x))
        .map(|s| &s.law)
        .collect::<std::collections::BTreeSet<_>>();
    for (cell, laws) in rows {
        let [lo, hi] = &pieces[0][*cell].rect[axis];
        let mut list = vec![];
        let (mut floor, roof) = (Height::fixed(lo.clone()), Height::fixed(hi.clone()));
        for g in laws
            .iter()
            .chain(active.iter().copied().filter(|g| !laws.contains(g)))
        {
            if g.radical
                .as_ref()
                .is_some_and(|r| value(&r.square, &x).is_negative())
            {
                continue;
            }
            let y = g.height(&x)?;
            if floor.cmp(&y)?.is_lt() && y.cmp(&roof)?.is_lt() {
                list.push((y, g.clone()));
            }
        }
        list.sort_by(|a, b| a.0.lo.cmp(&b.0.lo));
        list.push((roof, Branch::constant(hi.clone())));
        for (y, g) in list {
            if !floor.cmp(&y)?.is_lt() {
                return None;
            }
            let witness = ovals::witness(&ovals[*cell], axis, &x, &floor.hi, &y.lo)?;
            out.levels
                .push(order(pieces, *cell, k, axis, &x, &witness)?);
            out.footprints.push(windows.at(axis, &x, &witness, work)?);
            out.edges.push(g);
            out.cells.push(*cell);
            floor = y;
        }
    }
    Some(out)
}

pub(super) fn arrange(
    pieces: &[Vec<Piece>],
    axis: usize,
    k: usize,
    holes: bool,
    windows: &footprints::Windows,
    work: &mut Work,
) -> Option<Arrangement> {
    let mut columns = vec![];
    let mut count = 0;
    let mut ovals = (0..pieces[0].len()).map(|_| vec![]).collect::<Vec<_>>();
    let mut vertical = vec![BTreeMap::new()];
    for strip in profiles::strips(&pieces[0], axis) {
        let mut cuts = events::Cuts::new(pieces[0][strip[0]].rect[1 - axis].clone());
        let mut rows = vec![];
        for i in strip {
            rows.push((
                i,
                profiles::sections(
                    pieces,
                    i,
                    axis,
                    k,
                    &mut cuts,
                    &mut ovals[i],
                    holes,
                    windows,
                    work,
                )?,
            ));
        }
        let spans = windows.overlay(axis, &rows, &pieces[0], &mut cuts, work)?;
        let grid = cuts.points.into_values().collect::<Vec<_>>();
        for ab in grid.windows(2) {
            let col = build(
                pieces,
                axis,
                k,
                [ab[0].clone(), ab[1].clone()],
                &rows,
                &ovals,
                windows,
                &spans,
                work,
            )?;
            count += col.cells.len();
            if count > 128 {
                return None;
            }
            vertical.push(BTreeMap::new());
            for (i, x) in col.ends.iter().enumerate() {
                let mut prev = Height::fixed(Q::zero());
                for law in &col.edges {
                    let y = x.ordinate(law)?;
                    if y.cmp(&prev)?.is_lt() || y.hi > Q::one() {
                        return None;
                    }
                    let marks = &mut vertical[columns.len() + i];
                    if let Some(old) = marks.insert(y.value(), y.clone())
                        && old != y
                    {
                        return None;
                    }
                    prev = y;
                }
            }
            columns.push(col);
        }
    }
    for line in &vertical {
        let mut ordered = line.values().peekable();
        while let Some(y) = ordered.next() {
            if let Some(z) = ordered.peek()
                && !y.cmp(z)?.is_lt()
            {
                return None;
            }
        }
    }
    if ovals.iter().any(|v| !v.is_empty())
        && columns
            .iter()
            .any(|c| c.edges.iter().any(|g| g.radical.is_some()))
    {
        return None;
    }
    Some(Arrangement {
        columns,
        vertical,
        count,
        ovals,
    })
}
